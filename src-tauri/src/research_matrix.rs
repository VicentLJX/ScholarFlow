use crate::{library::Result, Library, LibraryError};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Write},
    path::Path,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixDraft {
    pub attachment_id: i64,
    pub page: u32,
    pub excerpt: String,
    pub quote: String,
    pub fields: BTreeMap<String, String>,
    /// Whole-document extraction: where each field's value was verified.
    #[serde(default)]
    pub evidence: Vec<EvidenceDraft>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceDraft {
    pub field: String,
    pub page: u32,
    pub excerpt: String,
    pub quote: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldEvidence {
    pub field: String,
    pub page: u32,
    pub quote: String,
}

/// Whether a save added a row or merged into the document's existing whole-document row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveOutcome {
    Created,
    Updated,
}

const MAX_MERGED_FIELDS: usize = 64;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatrixEntry {
    pub id: i64,
    pub item_id: i64,
    pub title: String,
    pub attachment_id: i64,
    pub filename: String,
    pub page: u32,
    pub quote: String,
    pub fields: BTreeMap<String, String>,
    pub evidence: Vec<FieldEvidence>,
}

impl Library {
    /// Saves a verified extraction. Selection extractions always add a row; whole-document
    /// extractions (with per-field evidence) update the PDF's existing whole-document row,
    /// replacing re-extracted fields and keeping the others, and fold any older duplicates in.
    pub fn save_matrix_entry(&self, draft: &MatrixDraft) -> Result<SaveOutcome> {
        let quote = verified_quote(draft.page, &draft.excerpt, &draft.quote)?;
        if !(1..=12).contains(&draft.fields.len())
            || draft.fields.iter().any(|(field, value)| {
                !valid_field(field)
                    || value.trim().is_empty()
                    || value.chars().count() > 1600
                    || value.contains('\0')
            })
        {
            return Err(LibraryError::new("提取字段为空或超出长度限制。"));
        }
        if draft.evidence.len() > draft.fields.len() {
            return Err(LibraryError::new("字段证据与提取字段不一致。"));
        }
        let mut evidence = Vec::with_capacity(draft.evidence.len());
        for item in &draft.evidence {
            if !draft.fields.contains_key(&item.field)
                || evidence
                    .iter()
                    .any(|seen: &FieldEvidence| seen.field == item.field)
            {
                return Err(LibraryError::new("字段证据与提取字段不一致。"));
            }
            evidence.push(FieldEvidence {
                field: item.field.clone(),
                page: item.page,
                quote: verified_quote(item.page, &item.excerpt, &item.quote)?,
            });
        }
        let transaction = self.db.unchecked_transaction()?;
        let present: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM attachments WHERE id = ?1 AND present = 1)",
            [draft.attachment_id],
            |row| row.get(0),
        )?;
        if !present {
            return Err(LibraryError::new("找不到对应的本机 PDF。"));
        }
        let mut fields = draft.fields.clone();
        let mut previous = Vec::new();
        if !evidence.is_empty() {
            let mut query = transaction.prepare(
                "SELECT id, fields_json, evidence_json FROM ai_matrix_entries
                 WHERE attachment_id = ?1 AND evidence_json IS NOT NULL ORDER BY id",
            )?;
            let rows = query.query_map([draft.attachment_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            let mut merged_fields = BTreeMap::new();
            let mut merged_evidence: BTreeMap<String, FieldEvidence> = BTreeMap::new();
            for row in rows {
                let (id, old_fields, old_evidence) = row?;
                let old_fields: BTreeMap<String, String> = serde_json::from_str(&old_fields)
                    .map_err(|_| LibraryError::new("无法读取提取字段。"))?;
                let old_evidence: Vec<FieldEvidence> = serde_json::from_str(&old_evidence)
                    .map_err(|_| LibraryError::new("无法读取字段证据。"))?;
                merged_fields.extend(old_fields);
                merged_evidence.extend(
                    old_evidence
                        .into_iter()
                        .map(|item| (item.field.clone(), item)),
                );
                previous.push(id);
            }
            merged_fields.extend(fields);
            merged_evidence.extend(evidence.drain(..).map(|item| (item.field.clone(), item)));
            if merged_fields.len() > MAX_MERGED_FIELDS {
                return Err(LibraryError::new("此文献的提取字段过多，请减少字段。"));
            }
            fields = merged_fields;
            // New evidence first so the row's page and quote point at this run's first field.
            let first = draft.evidence.first().map(|item| item.field.as_str());
            evidence = merged_evidence.into_values().collect();
            evidence.sort_by_key(|item| Some(item.field.as_str()) != first);
        }
        let fields_json =
            serde_json::to_string(&fields).map_err(|_| LibraryError::new("无法保存提取字段。"))?;
        let evidence_json = (!evidence.is_empty())
            .then(|| serde_json::to_string(&evidence))
            .transpose()
            .map_err(|_| LibraryError::new("无法保存字段证据。"))?;
        let outcome = if let Some((&keep, older)) = previous.split_first() {
            transaction.execute(
                "UPDATE ai_matrix_entries SET page = ?2, quote = ?3, fields_json = ?4, evidence_json = ?5
                 WHERE id = ?1",
                params![keep, draft.page, quote, fields_json, evidence_json],
            )?;
            for id in older {
                transaction.execute("DELETE FROM ai_matrix_entries WHERE id = ?1", [id])?;
            }
            SaveOutcome::Updated
        } else {
            transaction.execute(
                "INSERT INTO ai_matrix_entries(attachment_id, page, quote, fields_json, evidence_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![draft.attachment_id, draft.page, quote, fields_json, evidence_json],
            )?;
            SaveOutcome::Created
        };
        transaction.commit()?;
        Ok(outcome)
    }

    pub fn matrix_entries(&self) -> Result<Vec<MatrixEntry>> {
        let mut query = self.db.prepare(
            "SELECT e.id, i.id, i.title, a.id, a.filename, e.page, e.quote, e.fields_json,
                    e.evidence_json
             FROM ai_matrix_entries e JOIN attachments a ON a.id = e.attachment_id
             JOIN items i ON i.id = a.item_id ORDER BY e.id DESC",
        )?;
        let entries = query.query_map([], |row| {
            Ok((
                MatrixEntry {
                    id: row.get(0)?,
                    item_id: row.get(1)?,
                    title: row.get(2)?,
                    attachment_id: row.get(3)?,
                    filename: row.get(4)?,
                    page: row.get(5)?,
                    quote: row.get(6)?,
                    fields: BTreeMap::new(),
                    evidence: Vec::new(),
                },
                row.get::<_, String>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })?;
        entries
            .map(|entry| {
                let (mut entry, json, evidence) = entry?;
                entry.fields = serde_json::from_str(&json)
                    .map_err(|_| LibraryError::new("无法读取提取字段。"))?;
                if let Some(evidence) = evidence {
                    entry.evidence = serde_json::from_str(&evidence)
                        .map_err(|_| LibraryError::new("无法读取字段证据。"))?;
                }
                Ok(entry)
            })
            .collect()
    }

    pub fn export_matrix(&self, path: &Path, entries: &[i64], columns: &[String]) -> Result<()> {
        if entries.is_empty()
            || columns.len() > 64
            || columns.iter().any(|column| !valid_field(column))
        {
            return Err(LibraryError::new("请选择可导出的记录和字段。"));
        }
        let ids: HashSet<_> = entries.iter().copied().collect();
        let rows = self.matrix_entries()?;
        let rows: Vec<_> = rows.iter().filter(|row| ids.contains(&row.id)).collect();
        let with_evidence = rows.iter().any(|row| !row.evidence.is_empty());
        if rows.is_empty() {
            return Err(LibraryError::new("当前没有可导出的矩阵记录。"));
        }
        let folder = path
            .parent()
            .ok_or_else(|| LibraryError::new("请选择有效的保存位置。"))?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(b"\xef\xbb\xbf")?;
        write_cells(
            &mut file,
            ["文献", "附件", "页码", "原文引文"]
                .into_iter()
                .chain(columns.iter().map(String::as_str))
                .chain(with_evidence.then_some("字段证据")),
        )?;
        for row in rows {
            let evidence = row
                .evidence
                .iter()
                .filter(|item| columns.contains(&item.field))
                .map(|item| format!("{}（第 {} 页）：{}", item.field, item.page, item.quote))
                .collect::<Vec<_>>()
                .join("\n");
            let page = row.page.to_string();
            let base = [
                row.title.as_str(),
                row.filename.as_str(),
                &page,
                row.quote.as_str(),
            ];
            write_cells(
                &mut file,
                base.into_iter().chain(
                    columns
                        .iter()
                        .map(|name| row.fields.get(name).map_or("", String::as_str))
                        .chain(with_evidence.then_some(evidence.as_str())),
                ),
            )?;
        }
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|error| {
            if error.error.kind() == io::ErrorKind::AlreadyExists {
                LibraryError::new("目标文件已存在，请选择新文件名。")
            } else {
                error.error.into()
            }
        })?;
        Ok(())
    }
}

fn verified_quote(page: u32, excerpt: &str, quote: &str) -> Result<String> {
    let quote = normalize(quote);
    if page == 0
        || excerpt.len() > 12_000
        || !(4..=600).contains(&quote.chars().count())
        || !normalize(excerpt).contains(&quote)
    {
        return Err(LibraryError::new("无法在原文中核对引文。"));
    }
    Ok(quote)
}

fn valid_field(name: &str) -> bool {
    (1..=40).contains(&name.chars().count())
        && name.trim() == name
        && !name.chars().any(char::is_control)
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn write_cells<'a>(file: &mut impl Write, cells: impl Iterator<Item = &'a str>) -> io::Result<()> {
    for (index, cell) in cells.enumerate() {
        if index > 0 {
            file.write_all(b",")?;
        }
        file.write_all(b"\"")?;
        if cell.starts_with(['\t', '\r', '\n'])
            || cell.trim_start().starts_with(['=', '+', '-', '@'])
        {
            file.write_all(b"'")?;
        }
        write!(file, "{}\"", cell.replace('"', "\"\""))?;
    }
    file.write_all(b"\r\n")
}
