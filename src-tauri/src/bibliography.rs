use crate::{
    library::{Library, LibraryError, Result},
    model::Metadata,
};
use biblatex::{Bibliography, ChunksExt, Entry, EntryType, Field, RawBibliography, RawChunk};
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const MAX_INPUT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
const MAX_EXPANDED_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BibliographyFormat {
    Bibtex,
    Ris,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BibliographyImport {
    pub imported: usize,
    pub duplicates: usize,
    pub first_item_id: Option<i64>,
}

impl Library {
    pub fn import_bibliography(
        &mut self,
        path: &Path,
        format: BibliographyFormat,
    ) -> Result<BibliographyImport> {
        let records = parse(&read_text(path)?, format)?;
        let transaction = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut dois, mut identities) = {
            let mut statement =
                transaction.prepare("SELECT doi, title, authors, year, publication FROM items")?;
            let mut rows = statement.query([])?;
            let mut dois = HashSet::new();
            let mut identities = HashMap::new();
            while let Some(row) = rows.next()? {
                let doi: String = row.get(0)?;
                let doi = normalized_doi(&doi).to_ascii_lowercase();
                let fields = Metadata {
                    title: row.get(1)?,
                    authors: row.get(2)?,
                    year: row.get(3)?,
                    publication: row.get(4)?,
                    ..Metadata::default()
                };
                if let Some(key) = identity(&fields) {
                    identities
                        .entry(key)
                        .and_modify(|without_doi| *without_doi |= doi.is_empty())
                        .or_insert(doi.is_empty());
                }
                if !doi.is_empty() {
                    dois.insert(doi);
                }
            }
            (dois, identities)
        };
        let mut report = BibliographyImport {
            imported: 0,
            duplicates: 0,
            first_item_id: None,
        };
        let mut insert = transaction.prepare(
            "INSERT INTO items(title, authors, year, publication, doi, abstract_text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
        )?;
        for record in records {
            let doi = record.doi.to_ascii_lowercase();
            let key = identity(&record);
            let same_metadata = key
                .as_ref()
                .and_then(|key| identities.get(key))
                .is_some_and(|without_doi| doi.is_empty() || *without_doi);
            if dois.contains(&doi) || same_metadata {
                report.duplicates += 1;
                continue;
            }
            let id = insert.query_row(
                params![
                    record.title,
                    record.authors,
                    record.year,
                    record.publication,
                    record.doi,
                    record.abstract_text
                ],
                |row| row.get(0),
            )?;
            crate::metadata_sync::record_item_created(&transaction, &self.replica_id, id)?;
            report.first_item_id.get_or_insert(id);
            report.imported += 1;
            if let Some(key) = key {
                identities.insert(key, doi.is_empty());
            }
            if !doi.is_empty() {
                dois.insert(doi);
            }
        }
        drop(insert);
        transaction.commit()?;
        Ok(report)
    }

    pub fn export_bibliography(
        &self,
        ids: &[i64],
        path: &Path,
        format: BibliographyFormat,
    ) -> Result<()> {
        if ids.is_empty() || ids.len() > MAX_ENTRIES {
            return Err(LibraryError::new("请选择 1 至 20,000 条文献。"));
        }
        let directory = path
            .parent()
            .filter(|value| !value.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut draft = NamedTempFile::new_in(directory)?;
        let mut exported = HashSet::new();
        for id in ids.iter().copied().filter(|id| exported.insert(*id)) {
            let record = self.detail(id)?.metadata;
            match format {
                BibliographyFormat::Bibtex => write_bibtex(&mut draft, id, &record)?,
                BibliographyFormat::Ris => write_ris(&mut draft, id, &record)?,
            }
        }
        draft.as_file().sync_all()?;
        draft.persist_noclobber(path).map_err(|error| {
            if error.error.kind() == io::ErrorKind::AlreadyExists {
                LibraryError::new("目标文件已存在，请选择新的文件名。")
            } else {
                error.error.into()
            }
        })?;
        Ok(())
    }

    pub fn formatted_citation(&self, id: i64) -> Result<String> {
        let record = self.detail(id)?.metadata;
        let mut sections = Vec::new();
        if !record.authors.is_empty() {
            sections.push(as_sentence(&one_line(&record.authors)));
        }
        if let Some(year) = record.year {
            sections.push(format!("({year})."));
        }
        for part in [&record.title, &record.publication] {
            if !part.is_empty() {
                sections.push(as_sentence(&one_line(part)));
            }
        }
        let doi = normalized_doi(&record.doi);
        if doi.starts_with("10.") && doi.contains('/') && !doi.chars().any(char::is_whitespace) {
            sections.push(format!("https://doi.org/{doi}"));
        }
        Ok(sections.join(" "))
    }
}

fn read_text(path: &Path) -> Result<String> {
    let error = || LibraryError::new("书目需为不超过 8 MiB 的普通文件。");
    let metadata = path.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_INPUT_BYTES {
        return Err(error());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(error());
    }
    let mut bytes = Vec::new();
    file.take(MAX_INPUT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err(error());
    }
    String::from_utf8(bytes).map_err(|_| LibraryError::new("请将书目文件保存为 UTF-8 后重新导入。"))
}

fn parse(input: &str, format: BibliographyFormat) -> Result<Vec<Metadata>> {
    let input = input.trim_start_matches('\u{feff}');
    let mut records = match format {
        BibliographyFormat::Bibtex => parse_bibtex(input)?,
        BibliographyFormat::Ris => parse_ris(input)?,
    };
    if records.is_empty() {
        return Err(LibraryError::new("文件中没有找到书目条目。"));
    }
    for (index, record) in records.iter_mut().enumerate() {
        record.doi = normalized_doi(&record.doi).to_owned();
        let fields = [
            (&record.title, 1024),
            (&record.authors, 4096),
            (&record.publication, 1024),
            (&record.doi, 512),
            (&record.abstract_text, 40_000),
        ];
        if record.title.is_empty()
            || fields
                .iter()
                .any(|(value, max)| value.contains('\0') || value.chars().count() > *max)
        {
            return Err(LibraryError::new(format!(
                "第 {} 条书目缺少题名，或字段内容超出允许范围。",
                index + 1
            )));
        }
    }
    Ok(records)
}

fn parse_bibtex(input: &str) -> Result<Vec<Metadata>> {
    let syntax_error = |error: biblatex::ParseError| {
        let offset = error.span.start.min(input.len());
        let line = input.as_bytes()[..offset]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
            + 1;
        LibraryError::new(format!("BibTeX 格式错误（第 {line} 行附近）。"))
    };
    let mut raw = RawBibliography::parse(input).map_err(syntax_error)?;
    if raw.entries.len() > MAX_ENTRIES {
        return Err(too_many_entries());
    }
    // Limit parsing to fields the local data model stores. Inheritance fields can
    // recurse through cross-references in biblatex 0.11 and are outside this mapping.
    raw.entries
        .retain(|entry| !entry.v.kind.v.eq_ignore_ascii_case("xdata"));
    for entry in &mut raw.entries {
        entry.v.fields.retain(|field| {
            matches!(
                field.key.v.to_ascii_lowercase().as_str(),
                "title"
                    | "author"
                    | "year"
                    | "date"
                    | "journal"
                    | "journaltitle"
                    | "booktitle"
                    | "publisher"
                    | "institution"
                    | "school"
                    | "doi"
                    | "abstract"
            )
        });
    }
    let macros = raw
        .abbreviations
        .iter()
        .rev()
        .map(|pair| (pair.key.v, &pair.value.v))
        .collect::<HashMap<_, _>>();
    validate_macros(&raw, &macros)?;
    let dois = raw
        .entries
        .iter()
        .filter_map(|entry| {
            let field = entry
                .v
                .fields
                .iter()
                .rev()
                .find(|field| field.key.v.eq_ignore_ascii_case("doi"))?;
            let mut doi = String::new();
            append_bibtex_identifier(&field.value.v, &macros, &mut doi)?;
            Some((entry.v.key.v, doi))
        })
        .collect::<HashMap<_, _>>();
    let bibliography = Bibliography::from_raw(raw).map_err(syntax_error)?;
    Ok(bibliography
        .iter()
        .map(|entry| Metadata {
            title: bib_field(entry, &["title"]),
            authors: entry
                .author()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|author| {
                    let family = [author.prefix.as_str(), author.name.as_str()]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let name = [family, author.suffix, author.given_name]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                    (!name.is_empty()).then_some(name)
                })
                .collect::<Vec<_>>()
                .join("; "),
            year: publication_year(&bib_field(entry, &["year"]))
                .or_else(|| publication_year(&bib_field(entry, &["date"]))),
            publication: bib_field(
                entry,
                &[
                    "journaltitle",
                    "journal",
                    "booktitle",
                    "publisher",
                    "institution",
                    "school",
                ],
            ),
            doi: dois
                .get(entry.key.as_str())
                .cloned()
                .unwrap_or_else(|| bib_field(entry, &["doi"])),
            abstract_text: bib_field(entry, &["abstract"]),
        })
        .collect())
}

fn bib_field(entry: &Entry, keys: &[&str]) -> String {
    keys.iter()
        .filter_map(|key| entry.get(key))
        .map(|chunks| chunks.format_verbatim().trim().to_owned())
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

fn validate_macros<'a>(
    raw: &RawBibliography<'a>,
    macros: &HashMap<&'a str, &Field<'a>>,
) -> Result<()> {
    // Check the span of expansions before invoking the dependency's recursive resolver.
    let too_large = || LibraryError::new("BibTeX 字符串宏嵌套过深、包含循环，或展开的数据过多。");
    let mut total = 0_usize;
    let mut budget = 200_000_usize;
    for field in raw.entries.iter().flat_map(|entry| &entry.v.fields) {
        let size = macro_size(&field.value.v, macros, 0, &mut budget).ok_or_else(too_large)?;
        total = total
            .checked_add(size)
            .filter(|size| *size <= MAX_EXPANDED_BYTES)
            .ok_or_else(too_large)?;
    }
    Ok(())
}

fn append_bibtex_identifier<'a>(
    field: &Field<'a>,
    macros: &HashMap<&'a str, &Field<'a>>,
    output: &mut String,
) -> Option<()> {
    // The parser typesets consecutive hyphens even in identifiers. DOI text must
    // retain its exact punctuation. Expansion depth is bounded by validate_macros.
    for chunk in field {
        match chunk.v {
            RawChunk::Normal(value) => {
                let mut chars = value.chars().peekable();
                while let Some(character) = chars.next() {
                    match character {
                        '\\' => output.push(
                            chars
                                .next_if(|next| matches!(next, '\\' | '{' | '}'))
                                .unwrap_or('\\'),
                        ),
                        '{' | '}' => {}
                        _ => output.push(character),
                    }
                }
            }
            RawChunk::Abbreviation(key) => {
                append_bibtex_identifier(macros.get(key)?, macros, output)?
            }
        }
    }
    Some(())
}

fn macro_size<'a>(
    field: &Field<'a>,
    macros: &HashMap<&'a str, &Field<'a>>,
    depth: usize,
    budget: &mut usize,
) -> Option<usize> {
    if depth > 16 {
        return None;
    }
    field.iter().try_fold(0_usize, |total, chunk| {
        *budget = budget.checked_sub(1)?;
        let size = match chunk.v {
            RawChunk::Normal(value) => value.len(),
            RawChunk::Abbreviation(key) => match macros.get(key) {
                Some(field) => macro_size(field, macros, depth + 1, budget)?,
                None => 12, // Built-in month abbreviations have bounded length.
            },
        };
        total
            .checked_add(size)
            .filter(|total| *total <= MAX_EXPANDED_BYTES)
    })
}

fn parse_ris(input: &str) -> Result<Vec<Metadata>> {
    let mut records = Vec::new();
    let mut fields: Option<Vec<(&str, String)>> = None;
    let input = input.replace("\r\n", "\n").replace('\r', "\n");
    for (index, line) in input.lines().enumerate() {
        let syntax = |message| LibraryError::new(format!("RIS 第 {} 行：{message}", index + 1));
        match ris_tag(line) {
            Some(("TY", value)) if fields.is_none() && !value.is_empty() => {
                fields = Some(Vec::new())
            }
            Some(("TY", _)) => return Err(syntax("条目类型为空，或上一条书目尚未结束。")),
            Some(("ER", _)) => {
                let entry = fields
                    .take()
                    .ok_or_else(|| syntax("未找到对应的条目开头。"))?;
                records.push(ris_record(&entry));
                if records.len() > MAX_ENTRIES {
                    return Err(too_many_entries());
                }
            }
            Some((tag, value)) => fields
                .as_mut()
                .ok_or_else(|| syntax("字段应位于 TY 和 ER 之间。"))?
                .push((tag, value.to_owned())),
            None if !line.trim().is_empty() => {
                let (_, previous) = fields
                    .as_mut()
                    .and_then(|fields| fields.last_mut())
                    .ok_or_else(|| syntax("未找到可续写的 RIS 字段。"))?;
                previous.push('\n');
                previous.push_str(line.trim());
            }
            None => {}
        }
    }
    if fields.is_some() {
        return Err(LibraryError::new("RIS 文件缺少条目结束标记 ER。"));
    }
    Ok(records)
}

fn ris_tag(line: &str) -> Option<(&str, &str)> {
    let tag = line.get(..2)?;
    let mut bytes = tag.bytes();
    if !bytes.next()?.is_ascii_uppercase() || !bytes.next()?.is_ascii_alphanumeric() {
        return None;
    }
    let value = line.get(2..)?.strip_prefix("  -")?;
    if !value.is_empty() && !value.starts_with([' ', '\t']) {
        return None;
    }
    Some((tag, value.trim()))
}

fn ris_record(fields: &[(&str, String)]) -> Metadata {
    let get = |tags: &[&str]| {
        tags.iter()
            .find_map(|tag| {
                fields.iter().find_map(|(key, value)| {
                    (key == tag && !value.trim().is_empty()).then_some(value.trim())
                })
            })
            .unwrap_or_default()
            .to_owned()
    };
    let mut people = HashSet::new();
    Metadata {
        title: one_line(&get(&["TI", "T1", "CT", "BT"])),
        authors: fields
            .iter()
            .filter(|(tag, _)| matches!(*tag, "AU" | "A1"))
            .map(|(_, value)| one_line(value))
            .filter(|author| !author.is_empty() && people.insert(author.clone()))
            .collect::<Vec<_>>()
            .join("; "),
        year: publication_year(&get(&["PY", "Y1", "DA"])),
        publication: one_line(&get(&["JO", "JF", "T2", "JA", "J2", "PB"])),
        doi: one_line(&get(&["DO"])),
        abstract_text: get(&["AB", "N2"]),
    }
}

fn publication_year(value: &str) -> Option<i32> {
    let year = value.split(['-', '/']).next()?.trim();
    if year.len() > 4 || !year.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    year.parse().ok().filter(|year| (1..=9999).contains(year))
}

fn too_many_entries() -> LibraryError {
    LibraryError::new("单个书目文件最多支持 20,000 条记录。")
}

fn normalized_doi(value: &str) -> &str {
    let value = value.trim();
    for prefix in [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "doi:",
    ] {
        if value
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        {
            return value[prefix.len()..].trim();
        }
    }
    value
}

fn identity(record: &Metadata) -> Option<(String, String, i32, String)> {
    let authors = one_line(&record.authors).to_lowercase();
    if authors.is_empty() {
        return None;
    }
    Some((
        one_line(&record.title).to_lowercase(),
        authors,
        record.year?,
        one_line(&record.publication).to_lowercase(),
    ))
}

fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn as_sentence(value: &str) -> String {
    if value.ends_with(['.', '?', '!', '。', '？', '！']) {
        value.to_owned()
    } else {
        format!("{value}.")
    }
}

fn authors(value: &str) -> impl Iterator<Item = &str> {
    value
        .split([';', '；'])
        .map(str::trim)
        .filter(|author| !author.is_empty())
}

fn write_bibtex(output: &mut impl Write, id: i64, record: &Metadata) -> io::Result<()> {
    let entry_type = if record.publication.is_empty() {
        EntryType::Misc
    } else {
        EntryType::Article
    };
    let key = entry_type.to_bibtex();
    writeln!(output, "@{key}{{scholarflow-{id},")?;
    let year = record.year.map(|year| year.to_string()).unwrap_or_default();
    for (field, value) in [
        ("title", escape_tex(&one_line(&record.title), false)),
        (
            "author",
            authors(&record.authors)
                .map(|author| escape_tex(&one_line(author), false))
                .collect::<Vec<_>>()
                .join(" and "),
        ),
        ("year", year),
        ("journal", escape_tex(&one_line(&record.publication), false)),
        ("doi", escape_tex(normalized_doi(&record.doi), true)),
        (
            "abstract",
            escape_tex(&one_line(&record.abstract_text), false),
        ),
    ] {
        if !value.is_empty() {
            writeln!(output, "  {field} = {{{value}}},")?;
        }
    }
    writeln!(output, "}}\n")
}

fn escape_tex(value: &str, verbatim: bool) -> String {
    let mut escaped = String::new();
    let mut previous_hyphen = false;
    for character in value.chars() {
        match character {
            '\\' if !verbatim => escaped.push_str("\\textbackslash{}"),
            '~' if !verbatim => escaped.push_str("\\textasciitilde{}"),
            '^' if !verbatim => escaped.push_str("\\textasciicircum{}"),
            '-' if !verbatim && previous_hyphen => escaped.push_str("{}-"),
            '{' | '}' | '\\' => {
                escaped.push('\\');
                escaped.push(character);
            }
            '&' | '%' | '$' | '#' | '_' if !verbatim => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
        previous_hyphen = character == '-';
    }
    escaped
}

fn write_ris(output: &mut impl Write, id: i64, record: &Metadata) -> io::Result<()> {
    let kind = if record.publication.is_empty() {
        "GEN"
    } else {
        "JOUR"
    };
    write!(
        output,
        "TY  - {kind}\r\nID  - scholarflow-{id}\r\nTI  - {}\r\n",
        one_line(&record.title)
    )?;
    for author in authors(&record.authors) {
        write!(output, "AU  - {}\r\n", one_line(author))?;
    }
    if let Some(year) = record.year {
        write!(output, "PY  - {year}\r\n")?;
    }
    for (tag, value) in [
        ("JO", record.publication.as_str()),
        ("DO", normalized_doi(&record.doi)),
    ] {
        if !value.is_empty() {
            write!(output, "{tag}  - {}\r\n", one_line(value))?;
        }
    }
    if !record.abstract_text.is_empty() {
        let mut lines = record.abstract_text.lines();
        write!(output, "AB  - {}\r\n", lines.next().unwrap_or_default())?;
        for line in lines {
            write!(output, "     {line}\r\n")?;
        }
    }
    write!(output, "ER  -\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Area;
    use std::fs;
    use tempfile::tempdir;

    const BIBTEX: &str = r#"
@string{venue = "Fictional Ocean Studies"}
@article{foam,
  author = {Garc{\'i}a, Ada and Lin, Bo},
  title = {An {AIS} trial in 海湾},
  year = {2023},
  journal = venue,
  doi = {https://doi.org/10.0000/Foam-A},
  abstract = {Original fictional example.}
}
"#;

    const RIS: &str = "\u{feff}TY  - JOUR\r\nT1  - Harbor observations\r\nA1  - Li, Hua\r\nAU  - Martin, Ana\r\nY1  - 2025/05/21/\r\nJF  - Fictional Ocean Studies\r\nAB  - Lead sentence.\r\nContinuation.\r\nER  -\r\n";

    #[test]
    fn bibtex_parses_string_macros_accents_and_nested_braces() {
        let records = parse(BIBTEX, BibliographyFormat::Bibtex).unwrap();
        assert_eq!(
            records,
            [Metadata {
                title: "An AIS trial in 海湾".into(),
                authors: "García, Ada; Lin, Bo".into(),
                year: Some(2023),
                publication: "Fictional Ocean Studies".into(),
                doi: "10.0000/Foam-A".into(),
                abstract_text: "Original fictional example.".into(),
            }]
        );
    }

    #[test]
    fn ris_parses_windows_lines_aliases_and_multiline_abstract() {
        let records = parse(RIS, BibliographyFormat::Ris).unwrap();
        assert_eq!(records[0].title, "Harbor observations");
        assert_eq!(records[0].authors, "Li, Hua; Martin, Ana");
        assert_eq!(records[0].year, Some(2025));
        assert_eq!(records[0].publication, "Fictional Ocean Studies");
        assert_eq!(records[0].abstract_text, "Lead sentence.\nContinuation.");
    }

    #[test]
    fn import_persists_skips_duplicate_and_uses_edited_metadata_for_citation() {
        let directory = tempdir().unwrap();
        let source = directory.path().join("trial.bib");
        fs::write(&source, BIBTEX).unwrap();
        let mut library = Library::open(directory.path()).unwrap();
        let added = library
            .import_bibliography(&source, BibliographyFormat::Bibtex)
            .unwrap();
        assert_eq!((added.imported, added.duplicates), (1, 0));
        let id = added.first_item_id.unwrap();
        drop(library);
        let mut library = Library::open(directory.path()).unwrap();
        fs::write(&source, BIBTEX.replace("Foam-A", "foam-a")).unwrap();
        let retry = library
            .import_bibliography(&source, BibliographyFormat::Bibtex)
            .unwrap();
        assert_eq!(
            (retry.imported, retry.duplicates, retry.first_item_id),
            (0, 1, None)
        );
        let mut updated = library.detail(id).unwrap().metadata;
        updated.title = "海湾试验".into();
        library.update_metadata(id, updated).unwrap();
        assert_eq!(library.formatted_citation(id).unwrap(), "García, Ada; Lin, Bo. (2023). 海湾试验. Fictional Ocean Studies. https://doi.org/10.0000/Foam-A");
        assert_eq!(
            fs::read_to_string(&source).unwrap(),
            BIBTEX.replace("Foam-A", "foam-a")
        );
    }

    #[test]
    fn malformed_or_invalid_batch_never_partially_imports() {
        let directory = tempdir().unwrap();
        let source = directory.path().join("trial.ris");
        let mut library = Library::open(directory.path()).unwrap();
        fs::write(
            &source,
            format!("{RIS}\nTY  - JOUR\nAU  - Unnamed\nER  -\n"),
        )
        .unwrap();
        assert!(library
            .import_bibliography(&source, BibliographyFormat::Ris)
            .is_err());
        fs::write(&source, format!("{RIS}\nTY  - JOUR\nTI  - Unclosed\n")).unwrap();
        assert!(library
            .import_bibliography(&source, BibliographyFormat::Ris)
            .is_err());
        assert_eq!(library.snapshot("", Area::All).unwrap().total, 0);
    }

    #[test]
    fn cyclic_bibtex_macros_are_rejected_before_expansion() {
        let input = "@string{a = b}\n@string{b = a}\n@misc{example, title = a}";
        assert!(parse(input, BibliographyFormat::Bibtex).is_err());
    }

    #[test]
    fn bibtex_doi_punctuation_is_not_typeset_as_text() {
        let records = parse(
            "@string{stem = {10.0000/}}\n@misc{example, title = {Example}, doi = stem # {case--A-1}}",
            BibliographyFormat::Bibtex,
        ).unwrap();
        assert_eq!(records[0].doi, "10.0000/case--A-1");
    }

    #[test]
    fn export_round_trips_edited_metadata_and_never_overwrites() {
        let source_dir = tempdir().unwrap();
        let destination_dir = tempdir().unwrap();
        let mut library = Library::open(source_dir.path()).unwrap();
        let source = source_dir.path().join("trial.ris");
        fs::write(&source, RIS).unwrap();
        let id = library
            .import_bibliography(&source, BibliographyFormat::Ris)
            .unwrap()
            .first_item_id
            .unwrap();
        let mut updated = library.detail(id).unwrap().metadata;
        updated.title = r#"海湾 & 75%: {AIS} | A_B #1 costs $5; \test ~ ^"#.into();
        library.update_metadata(id, updated.clone()).unwrap();
        for (name, format) in [
            ("result.bib", BibliographyFormat::Bibtex),
            ("result.ris", BibliographyFormat::Ris),
        ] {
            let destination = destination_dir.path().join(name);
            library
                .export_bibliography(&[id], &destination, format)
                .unwrap();
            let contents = fs::read_to_string(&destination).unwrap();
            let mut expected = updated.clone();
            if matches!(format, BibliographyFormat::Bibtex) {
                expected.abstract_text = "Lead sentence. Continuation.".into();
            }
            assert_eq!(parse(&contents, format).unwrap(), [expected]);
            assert!(library
                .export_bibliography(&[id], &destination, format)
                .is_err());
            assert_eq!(fs::read_to_string(&destination).unwrap(), contents);
        }
    }

    #[test]
    fn same_metadata_with_different_dois_is_retained() {
        let directory = tempdir().unwrap();
        let source = directory.path().join("trial.bib");
        fs::write(
            &source,
            format!(
                "{BIBTEX}\n{}",
                BIBTEX
                    .replace("article{foam,", "article{foam2,")
                    .replace("Foam-A", "Foam-B")
                    .replace("@string{venue = \"Fictional Ocean Studies\"}", "")
            ),
        )
        .unwrap();
        let mut library = Library::open(directory.path()).unwrap();
        let report = library
            .import_bibliography(&source, BibliographyFormat::Bibtex)
            .unwrap();
        assert_eq!((report.imported, report.duplicates), (2, 0));
    }
}
