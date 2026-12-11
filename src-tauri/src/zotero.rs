use crate::{
    attachments::{publish_pdf, stage_pdf_file, MAX_PDF_BYTES},
    library::{LibraryError, Result},
    local_files::ReadDirectory as SourceDirectory,
    Library, Metadata,
};
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    time::SystemTime,
};
use tempfile::TempDir;

const MAX_DATABASE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RECORDS: usize = 20_000;
const MAX_ISSUES_DISPLAYED: usize = 100;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroPreview {
    pub item_count: usize,
    pub pdf_count: usize,
    pub skipped_count: usize,
    pub titles: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroReport {
    pub run_id: i64,
    pub imported_items: usize,
    pub existing_items: usize,
    pub imported_attachments: usize,
    pub existing_attachments: usize,
    pub skipped: usize,
    pub failed: usize,
    pub issues: Vec<ZoteroIssue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroIssue {
    pub source_item_id: i64,
    pub status: String,
    pub message: String,
}

pub struct ZoteroPlan {
    source: SourceDirectory,
    snapshot: TempDir,
    fingerprint: SourceFingerprint,
    source_id: String,
    rows: Vec<SourceItem>,
    preview: ZoteroPreview,
}

#[derive(PartialEq)]
struct SourceFingerprint {
    size: u64,
    modified: SystemTime,
    header: [u8; 100],
}

struct SourceItem {
    id: i64,
    key: String,
    personal: bool,
    deleted: bool,
    kind: String,
    attachment: Option<SourceAttachment>,
}

struct SourceAttachment {
    parent: Option<i64>,
    link_mode: i32,
    mime: String,
    path: String,
}

impl SourceItem {
    fn available(&self) -> bool {
        self.personal && !self.deleted
    }

    fn paper(&self) -> bool {
        self.available()
            && match self.kind.as_str() {
                "note" | "annotation" | "" => false,
                "attachment" => self.attachment.as_ref().is_some_and(|attachment| {
                    attachment.parent.is_none() && attachment.pdf_name(&self.key).is_some()
                }),
                _ => true,
            }
    }

    fn pdf_target<'a>(&'a self, papers: &HashSet<i64>) -> Option<(i64, &'a str)> {
        if !self.available() || self.kind != "attachment" {
            return None;
        }
        let attachment = self.attachment.as_ref()?;
        let target = attachment.parent.unwrap_or(self.id);
        let name = attachment.pdf_name(&self.key)?;
        papers.contains(&target).then_some((target, name))
    }
}

impl SourceAttachment {
    fn pdf_name(&self, key: &str) -> Option<&str> {
        if !matches!(self.link_mode, 0 | 1)
            || self.mime != "application/pdf"
            || key.len() != 8
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            return None;
        }
        let name = self.path.strip_prefix("storage:")?;
        (name.len() <= 255
            && !matches!(name, "" | "." | "..")
            && !name.starts_with(".zotero")
            && !name.contains(['/', '\\', ':', '\0']))
        .then_some(name)
    }
}

impl ZoteroPlan {
    pub fn read(path: &Path) -> Result<Self> {
        if path.file_name().and_then(|name| name.to_str()) != Some("zotero.sqlite") {
            return Err(LibraryError::new(
                "请选择 Zotero 数据目录中的 zotero.sqlite。",
            ));
        }
        let parent = path
            .parent()
            .ok_or_else(|| LibraryError::new("无法识别 Zotero 数据目录。"))?
            .canonicalize()?;
        let source = SourceDirectory::open(&parent)?;
        let snapshot = tempfile::Builder::new()
            .prefix("scholarflow-zotero-")
            .tempdir()?;
        let fingerprint = copy_database(&source, &snapshot.path().join("source.sqlite"))?;
        let db = open_snapshot(&snapshot)?;
        validate_schema(&db)?;
        let rows = read_items(&db)?;
        let papers: HashSet<_> = rows
            .iter()
            .filter(|row| row.paper())
            .map(|row| row.id)
            .collect();
        let mut preview = ZoteroPreview {
            item_count: papers.len(),
            pdf_count: 0,
            skipped_count: 0,
            titles: Vec::new(),
        };
        for row in &rows {
            if let Some((_, name)) = row.pdf_target(&papers) {
                let valid = open_pdf(&source, &row.key, name).and_then(|mut file| {
                    let mut header = [0; 5];
                    file.read_exact(&mut header)?;
                    Ok(&header == b"%PDF-")
                });
                if matches!(valid, Ok(true)) {
                    preview.pdf_count += 1;
                } else {
                    preview.skipped_count += 1;
                }
            } else if !papers.contains(&row.id) {
                preview.skipped_count += 1;
            }
            if papers.contains(&row.id) && preview.titles.len() < 5 {
                preview.titles.push(item_metadata(&db, row)?.title);
            }
        }
        let local_key: Option<String> = db
            .query_row(
                "SELECT substr(CAST(value AS TEXT), 1, 128) FROM settings
             WHERE setting = 'account' AND key = 'localUserKey'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let mut digest = Sha256::new();
        digest.update(parent.as_os_str().as_encoded_bytes());
        digest.update([0]);
        if let Some(key) = local_key {
            digest.update(key);
        }
        Ok(Self {
            source,
            snapshot,
            fingerprint,
            source_id: format!("{:x}", digest.finalize()),
            rows,
            preview,
        })
    }

    pub fn preview(&self) -> ZoteroPreview {
        self.preview.clone()
    }
}

fn open_snapshot(snapshot: &TempDir) -> Result<Connection> {
    let db = Connection::open_with_flags(
        snapshot.path().canonicalize()?.join("source.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA query_only = ON;")?;
    Ok(db)
}

fn ensure_closed(source: &SourceDirectory) -> Result<()> {
    for name in [
        "zotero.sqlite-wal",
        "zotero.sqlite-shm",
        "zotero.sqlite-journal",
    ] {
        require_absent(source, name)?;
    }
    Ok(())
}

fn fingerprint(file: &mut File) -> Result<SourceFingerprint> {
    let metadata = file.metadata()?;
    if !(100..=MAX_DATABASE_BYTES).contains(&metadata.len()) {
        return Err(LibraryError::new("Zotero 数据库需小于或等于 256 MiB。"));
    }
    let mut header = [0; 100];
    file.read_exact(&mut header)?;
    if &header[..16] != b"SQLite format 3\0" {
        return Err(LibraryError::new("该文件不是有效的 Zotero SQLite 数据库。"));
    }
    Ok(SourceFingerprint {
        size: metadata.len(),
        modified: metadata.modified()?,
        header,
    })
}

fn ensure_unchanged(source: &SourceDirectory, expected: &SourceFingerprint) -> Result<()> {
    ensure_closed(source)?;
    if fingerprint(&mut source.file("zotero.sqlite")?)? != *expected {
        return Err(source_changed());
    }
    ensure_closed(source)
}

fn source_changed() -> LibraryError {
    LibraryError::new("Zotero 数据库自读取后已变化。请退出 Zotero 后重新预览。")
}

fn copy_database(source: &SourceDirectory, destination: &Path) -> Result<SourceFingerprint> {
    ensure_closed(source)?;
    let mut input = source.file("zotero.sqlite")?;
    let before = fingerprint(&mut input)?;
    input.seek(SeekFrom::Start(0))?;
    let size = io::copy(
        &mut input.by_ref().take(MAX_DATABASE_BYTES + 1),
        &mut File::create(destination)?,
    )?;
    input.seek(SeekFrom::Start(0))?;
    if size != before.size || fingerprint(&mut input)? != before {
        return Err(source_changed());
    }
    ensure_unchanged(source, &before)?;
    Ok(before)
}

fn validate_schema(db: &Connection) -> Result<()> {
    let mut stmt =
        db.prepare("SELECT name FROM pragma_table_list WHERE type = 'table' AND schema = 'main'")?;
    let tables = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    if [
        "libraries",
        "items",
        "itemTypesCombined",
        "itemData",
        "itemDataValues",
        "fieldsCombined",
        "creators",
        "itemCreators",
        "tags",
        "itemTags",
        "collections",
        "collectionItems",
        "itemAttachments",
        "deletedItems",
        "settings",
    ]
    .into_iter()
    .any(|name| !tables.contains(name))
    {
        return Err(LibraryError::new("该数据库的 Zotero 结构不受支持。"));
    }
    Ok(())
}

fn read_items(db: &Connection) -> Result<Vec<SourceItem>> {
    let mut stmt = db.prepare(
        "SELECT i.itemID, substr(i.key, 1, 64), coalesce(l.type = 'user', 0),
                d.itemID IS NOT NULL, coalesce(substr(t.typeName, 1, 64), ''),
                a.itemID, a.parentItemID, coalesce(a.linkMode, -1),
                coalesce(substr(a.contentType, 1, 64), ''),
                coalesce(substr(a.path, 1, 512), '')
         FROM items i
         LEFT JOIN libraries l ON l.libraryID=i.libraryID
         LEFT JOIN itemTypesCombined t ON t.itemTypeID=i.itemTypeID
         LEFT JOIN deletedItems d ON d.itemID=i.itemID
         LEFT JOIN itemAttachments a ON a.itemID=i.itemID
         ORDER BY i.itemID LIMIT ?",
    )?;
    let rows = stmt
        .query_map([(MAX_RECORDS + 1) as i64], |row| {
            let attachment = if row.get::<_, Option<i64>>(5)?.is_some() {
                Some(SourceAttachment {
                    parent: row.get(6)?,
                    link_mode: row.get(7)?,
                    mime: row.get(8)?,
                    path: row.get(9)?,
                })
            } else {
                None
            };
            Ok(SourceItem {
                id: row.get(0)?,
                key: row.get(1)?,
                personal: row.get(2)?,
                deleted: row.get(3)?,
                kind: row.get(4)?,
                attachment,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_RECORDS {
        return Err(LibraryError::new(
            "Zotero 数据库超过 20,000 条记录的迁移上限。",
        ));
    }
    Ok(rows)
}

fn item_metadata(db: &Connection, item: &SourceItem) -> Result<Metadata> {
    let mut stmt = db.prepare_cached(
        "SELECT f.fieldName, substr(CAST(v.value AS TEXT), 1, 40000)
         FROM itemData d JOIN fieldsCombined f ON f.fieldID=d.fieldID
         JOIN itemDataValues v ON v.valueID=d.valueID
         WHERE d.itemID=? AND v.value IS NOT NULL AND f.fieldName IN
         ('title','date','DOI','abstractNote','publicationTitle','proceedingsTitle','bookTitle','publisher')
         LIMIT 32",
    )?;
    let fields = stmt
        .query_map([item.id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let value = |name| fields.get(name).map(|s| s.trim()).unwrap_or_default();
    let mut stmt = db.prepare_cached(
        "SELECT coalesce(substr(c.firstName, 1, 1024), ''), coalesce(substr(c.lastName, 1, 1024), '')
         FROM itemCreators r JOIN creators c ON c.creatorID=r.creatorID
         WHERE r.itemID=? ORDER BY r.orderIndex LIMIT 256",
    )?;
    let names = stmt
        .query_map([item.id], |row| {
            let first: String = row.get(0)?;
            let last: String = row.get(1)?;
            Ok([first.trim(), last.trim()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" "))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let authors = names
        .into_iter()
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    let publication = [
        "publicationTitle",
        "proceedingsTitle",
        "bookTitle",
        "publisher",
    ]
    .into_iter()
    .map(value)
    .find(|name| !name.is_empty())
    .unwrap_or_default();
    let title = match value("title") {
        "" => item
            .attachment
            .as_ref()
            .and_then(|a| a.pdf_name(&item.key))
            .unwrap_or("未命名文献"),
        title => title,
    };
    Ok(Metadata {
        title: clamp(title, 1024),
        authors: clamp(&authors, 4096),
        year: value("date")
            .get(..4)
            .filter(|year| year.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|year| year.parse::<i32>().ok())
            .filter(|year| *year > 0),
        publication: clamp(publication, 1024),
        doi: clamp(value("DOI"), 512),
        abstract_text: value("abstractNote").to_owned(),
    })
}

fn clamp(value: &str, size: usize) -> String {
    value.chars().take(size).collect()
}

fn require_absent(source: &SourceDirectory, name: &str) -> Result<()> {
    if source.contains(name)? {
        return Err(active_database());
    }
    Ok(())
}

fn active_database() -> LibraryError {
    LibraryError::new("检测到 Zotero 数据库日志。请退出 Zotero，再重新选择数据库。")
}

fn open_pdf(source: &SourceDirectory, key: &str, name: &str) -> io::Result<File> {
    #[cfg(unix)]
    {
        let file = source.folder("storage")?.folder(key)?.file(name)?;
        if file.metadata()?.len() > MAX_PDF_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "PDF 超过 100 MiB",
            ));
        }
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        let _ = (source, key, name);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "此平台暂未提供安全的 Zotero 附件读取",
        ))
    }
}

impl Library {
    pub fn execute_zotero(&mut self, plan: &ZoteroPlan) -> Result<ZoteroReport> {
        ensure_unchanged(&plan.source, &plan.fingerprint)?;
        let source = open_snapshot(&plan.snapshot)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let run_id: i64 = tx.query_row(
            "INSERT INTO zotero_runs(source_id) VALUES (?) RETURNING id",
            [&plan.source_id],
            |row| row.get(0),
        )?;
        let papers: HashSet<_> = plan
            .rows
            .iter()
            .filter(|row| row.paper())
            .map(|row| row.id)
            .collect();
        let mut items = HashMap::new();
        for row in plan.rows.iter().filter(|row| papers.contains(&row.id)) {
            let existing = tx.query_row(
                "SELECT item_id FROM zotero_item_map WHERE source_id=? AND source_item_id=? AND source_key=?",
                params![plan.source_id, row.id, row.key],
                |row| row.get(0),
            ).optional()?;
            if let Some(id) = existing {
                items.insert(row.id, id);
                record(&tx, run_id, row, "item", "existing", "")?;
                continue;
            }
            let (metadata, groups) = match item_metadata(&source, row)
                .and_then(crate::library::normalize_metadata)
                .and_then(|metadata| Ok((metadata, item_groups(&source, row.id)?)))
            {
                Ok(data) => data,
                Err(error) => {
                    record(&tx, run_id, row, "item", "failed", &error.to_string())?;
                    continue;
                }
            };
            let id: i64 = tx.query_row(
                "INSERT INTO items(title, authors, year, publication, doi, abstract_text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
                params![
                    metadata.title,
                    metadata.authors,
                    metadata.year,
                    metadata.publication,
                    metadata.doi,
                    metadata.abstract_text
                ],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO zotero_item_map(source_id, source_item_id, source_key, item_id, run_id)
                 VALUES (?, ?, ?, ?, ?)",
                params![plan.source_id, row.id, row.key, id, run_id],
            )?;
            assign_groups(&tx, run_id, id, groups)?;
            items.insert(row.id, id);
            record(&tx, run_id, row, "item", "imported", "")?;
        }
        for row in &plan.rows {
            if let Some((target, name)) = row.pdf_target(&papers) {
                if let Some(id) = items.get(&target) {
                    import_attachment(&tx, run_id, plan, &self.blobs, row, *id, name)?;
                } else {
                    record(
                        &tx,
                        run_id,
                        row,
                        "attachment",
                        "skipped",
                        "所属文献迁移失败。",
                    )?;
                }
            } else if !papers.contains(&row.id) {
                let (entity, reason) = if !row.available() {
                    ("item", "此条目位于共享库或 Zotero 回收站。")
                } else if row.kind == "attachment" {
                    ("attachment", "仅迁移个人库内关联到可迁移文献的本地存储 PDF。已跳过外部链接、不安全路径及其他附件。")
                } else {
                    ("item", "此条目类型暂未纳入迁移范围。")
                };
                record(&tx, run_id, row, entity, "skipped", reason)?;
            }
        }
        for (id, _) in rollback_items(&tx, run_id)? {
            tx.execute(
                "UPDATE zotero_item_map SET rollback_signature = ? WHERE item_id = ?",
                params![item_signature(&tx, id)?, id],
            )?;
        }
        record_run_for_sync(&tx, &self.replica_id, run_id)?;
        let report = read_report(&tx, run_id)?;
        ensure_unchanged(&plan.source, &plan.fingerprint)?;
        tx.commit()?;
        Ok(report)
    }

    pub fn zotero_report(&self, run_id: i64) -> Result<ZoteroReport> {
        if !self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM zotero_runs WHERE id = ?)",
            [run_id],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(LibraryError::new("找不到该 Zotero 迁移记录。"));
        }
        read_report(&self.db, run_id)
    }

    pub fn latest_zotero_report(&self) -> Result<Option<ZoteroReport>> {
        let run_id: Option<i64> = self
            .db
            .query_row(
                "SELECT id FROM zotero_runs WHERE rolled_back_at IS NULL ORDER BY id DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        run_id.map(|id| read_report(&self.db, id)).transpose()
    }

    pub fn rollback_zotero(&mut self, run_id: i64) -> Result<usize> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let source: String = tx
            .query_row(
                "SELECT source_id FROM zotero_runs WHERE id = ? AND rolled_back_at IS NULL",
                [run_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| LibraryError::new("这次迁移已撤销或不存在。"))?;
        let later = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM zotero_runs
             WHERE source_id = ? AND id > ? AND rolled_back_at IS NULL)",
            params![source, run_id],
            |row| row.get::<_, bool>(0),
        )?;
        if later {
            return Err(LibraryError::new("请先撤销该 Zotero 数据源较新的迁移。"));
        }
        for (id, expected) in rollback_items(&tx, run_id)? {
            if item_signature(&tx, id)? != expected {
                return Err(LibraryError::new(
                    "本次迁移的文献已编辑或整理。请在文献库中检查这些记录。",
                ));
            }
        }
        let read = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM zotero_attachment_map m JOIN attachments a ON a.id=m.attachment_id
             WHERE m.run_id = ? AND m.created = 1
               AND (EXISTS(SELECT 1 FROM reading_progress p WHERE p.sha256=a.sha256)
                 OR EXISTS(SELECT 1 FROM annotations n WHERE n.sha256=a.sha256)))",
            [run_id],
            |row| row.get::<_, bool>(0),
        )?;
        if read {
            return Err(LibraryError::new(
                "本次迁移的 PDF 已保存阅读位置或批注。请在文献库中检查附件。",
            ));
        }
        record_rollback_for_sync(&tx, &self.replica_id, run_id)?;
        tx.execute(
            "DELETE FROM attachments WHERE id IN
               (SELECT attachment_id FROM zotero_attachment_map WHERE run_id = ? AND created = 1)",
            [run_id],
        )?;
        tx.execute(
            "DELETE FROM zotero_attachment_map WHERE run_id = ?",
            [run_id],
        )?;
        let deleted = tx.execute(
            "DELETE FROM items WHERE id IN (SELECT item_id FROM zotero_item_map WHERE run_id = ?)",
            [run_id],
        )?;
        let emptied = tx
            .prepare(
                "SELECT id FROM groups
             WHERE EXISTS (SELECT 1 FROM zotero_groups_created r
                 WHERE r.group_id = groups.id AND r.run_id = ? AND r.original_name = groups.name COLLATE BINARY)
               AND NOT EXISTS (SELECT 1 FROM item_groups m WHERE m.group_id = groups.id)",
            )?
            .query_map([run_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        for id in emptied {
            crate::metadata_sync::record_group_deleted(&tx, &self.replica_id, id)?;
        }
        tx.execute(
            "DELETE FROM groups
             WHERE EXISTS (SELECT 1 FROM zotero_groups_created r
                 WHERE r.group_id = groups.id AND r.run_id = ? AND r.original_name = groups.name COLLATE BINARY)
               AND NOT EXISTS (SELECT 1 FROM item_groups m WHERE m.group_id = groups.id)",
            [run_id],
        )?;
        tx.execute(
            "UPDATE zotero_runs SET rolled_back_at = unixepoch() WHERE id = ?",
            [run_id],
        )?;
        tx.commit()?;
        Ok(deleted)
    }
}

fn rollback_items(db: &Connection, run_id: i64) -> Result<Vec<(i64, String)>> {
    let mut stmt =
        db.prepare("SELECT item_id, rollback_signature FROM zotero_item_map WHERE run_id = ?")?;
    let entries = stmt
        .query_map([run_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(entries)
}

fn item_signature(db: &Connection, id: i64) -> Result<String> {
    let state: String = db.query_row(
        "SELECT json_array(title, authors, year, publication, doi, abstract_text, favorite,
          (SELECT json_group_array(group_id ORDER BY group_id) FROM item_groups WHERE item_id=i.id),
          (SELECT json_group_array(id ORDER BY id) FROM attachments WHERE item_id=i.id))
         FROM items i WHERE id=?",
        [id],
        |row| row.get(0),
    )?;
    Ok(format!("{:x}", Sha256::digest(state.as_bytes())))
}

fn item_groups(db: &Connection, id: i64) -> Result<Vec<(&'static str, String)>> {
    let mut tags = db.prepare_cached(
        "SELECT substr(t.name, 1, 120) FROM itemTags m JOIN tags t ON t.tagID=m.tagID
         WHERE m.itemID=? ORDER BY t.tagID LIMIT 256",
    )?;
    let mut groups = tags
        .query_map([id], |row| Ok(("tag", row.get::<_, String>(0)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut collections = db.prepare_cached(
        "WITH RECURSIVE hierarchy(id, parent, lib, leaf, name, depth) AS (
           SELECT c.collectionID, c.parentCollectionID, c.libraryID, c.collectionID,
                  substr(c.collectionName, 1, 120), 1
           FROM collectionItems m JOIN collections c ON c.collectionID=m.collectionID
           JOIN items i ON i.itemID=m.itemID AND i.libraryID=c.libraryID WHERE m.itemID=?
           UNION ALL
           SELECT p.collectionID, p.parentCollectionID, p.libraryID, h.leaf,
                  substr(p.collectionName, 1, 120) || ' › ' || h.name, h.depth + 1
           FROM hierarchy h JOIN collections p ON p.collectionID=h.parent AND p.libraryID=h.lib
           WHERE h.depth < 16
           LIMIT 4096
         )
         SELECT leaf, name FROM hierarchy WHERE parent IS NULL OR depth = 16
         ORDER BY leaf LIMIT 256",
    )?;
    let collections = collections
        .query_map([id], |row| {
            let name: String = row.get(1)?;
            if name.chars().count() <= 120 {
                return Ok(("collection", name));
            }
            let leaf: i64 = row.get(0)?;
            let suffix = format!("… #{leaf}");
            Ok((
                "collection",
                format!("{}{suffix}", clamp(&name, 120 - suffix.chars().count())),
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    groups.extend(collections);
    Ok(groups)
}

fn assign_groups(
    tx: &Transaction<'_>,
    run_id: i64,
    id: i64,
    groups: Vec<(&str, String)>,
) -> Result<()> {
    for (kind, name) in groups {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let created = tx
            .query_row(
                "INSERT INTO groups(kind, name) VALUES (?, ?) ON CONFLICT DO NOTHING RETURNING id",
                params![kind, name],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let group_id = if let Some(group_id) = created {
            tx.execute(
                "INSERT INTO zotero_groups_created(run_id, group_id, original_name) VALUES (?, ?, ?)",
                params![run_id, group_id, name],
            )?;
            group_id
        } else {
            tx.query_row(
                "SELECT id FROM groups WHERE kind=? AND name=?",
                params![kind, name],
                |row| row.get(0),
            )?
        };
        tx.execute(
            "INSERT INTO item_groups(item_id, group_id) VALUES (?, ?) ON CONFLICT DO NOTHING",
            params![id, group_id],
        )?;
    }
    Ok(())
}

fn import_attachment(
    tx: &Transaction<'_>,
    run_id: i64,
    plan: &ZoteroPlan,
    blobs: &Path,
    row: &SourceItem,
    item_id: i64,
    name: &str,
) -> Result<()> {
    let mapped = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM zotero_attachment_map
         WHERE source_id = ? AND source_item_id = ? AND source_key = ?)",
        params![plan.source_id, row.id, row.key],
        |row| row.get::<_, bool>(0),
    )?;
    if mapped {
        return record(tx, run_id, row, "attachment", "existing", "");
    }
    let (staged, hash, size) = match open_pdf(&plan.source, &row.key, name)
        .map_err(LibraryError::from)
        .and_then(|file| stage_pdf_file(file, blobs))
    {
        Ok(pdf) => pdf,
        Err(error) => return record(tx, run_id, row, "attachment", "failed", &error.to_string()),
    };
    let existing: Option<(i64, i64)> = tx
        .query_row(
            "SELECT id, item_id FROM attachments WHERE sha256 = ?",
            [&hash],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if existing.is_some_and(|(_, existing_item)| existing_item != item_id) {
        return record(
            tx,
            run_id,
            row,
            "attachment",
            "skipped",
            "同一 PDF 已关联到另一篇文献。",
        );
    }
    if let Err(error) = publish_pdf(staged, blobs, &hash, size) {
        return record(tx, run_id, row, "attachment", "failed", &error.to_string());
    }
    // A synced reference may have been waiting for these bytes.
    tx.execute(
        "UPDATE attachments SET present = 1 WHERE sha256 = ? AND present = 0",
        [&hash],
    )?;
    let (attachment_id, created) = if let Some((id, _)) = existing {
        (id, 0)
    } else {
        (
            tx.query_row(
                "INSERT INTO attachments(item_id, sha256, filename, byte_size)
             VALUES (?, ?, ?, ?) RETURNING id",
                params![item_id, hash, name, size as i64],
                |row| row.get(0),
            )?,
            1,
        )
    };
    tx.execute(
        "INSERT INTO zotero_attachment_map(source_id, source_item_id, source_key, attachment_id, run_id, created)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![plan.source_id, row.id, row.key, attachment_id, run_id, created],
    )?;
    record(
        tx,
        run_id,
        row,
        "attachment",
        if created == 1 { "imported" } else { "existing" },
        "",
    )
}

fn record(
    tx: &Transaction<'_>,
    run_id: i64,
    row: &SourceItem,
    entity: &str,
    status: &str,
    message: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO zotero_run_entries(run_id, source_item_id, source_key, entity, status, message)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![run_id, row.id, row.key, entity, status, message],
    )?;
    Ok(())
}

fn read_report(db: &Connection, run_id: i64) -> Result<ZoteroReport> {
    let mut stats = db.query_row(
        "SELECT
            count(CASE WHEN entity='item' AND status='imported' THEN 1 END),
            count(CASE WHEN entity='item' AND status='existing' THEN 1 END),
            count(CASE WHEN entity='attachment' AND status='imported' THEN 1 END),
            count(CASE WHEN entity='attachment' AND status='existing' THEN 1 END),
            count(CASE WHEN status='skipped' THEN 1 END),
            count(CASE WHEN status='failed' THEN 1 END)
         FROM zotero_run_entries WHERE run_id=?",
        [run_id],
        |row| {
            Ok(ZoteroReport {
                run_id,
                imported_items: row.get::<_, u32>(0)? as usize,
                existing_items: row.get::<_, u32>(1)? as usize,
                imported_attachments: row.get::<_, u32>(2)? as usize,
                existing_attachments: row.get::<_, u32>(3)? as usize,
                skipped: row.get::<_, u32>(4)? as usize,
                failed: row.get::<_, u32>(5)? as usize,
                issues: Vec::new(),
            })
        },
    )?;
    let mut stmt = db.prepare(
        "SELECT source_item_id, status, message FROM zotero_run_entries
         WHERE run_id=? AND status IN ('skipped', 'failed')
         ORDER BY CASE status WHEN 'failed' THEN 0 ELSE 1 END, id LIMIT ?",
    )?;
    stats.issues = stmt
        .query_map(params![run_id, MAX_ISSUES_DISPLAYED as i64], |row| {
            Ok(ZoteroIssue {
                source_item_id: row.get(0)?,
                status: row.get(1)?,
                message: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(stats)
}

/// Items precede their attachment links in the outbox.
fn record_run_for_sync(tx: &Connection, device_id: &str, run_id: i64) -> Result<()> {
    let ids = |sql: &str| -> Result<Vec<i64>> {
        let mut query = tx.prepare(sql)?;
        let rows = query.query_map([run_id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    };
    for id in ids("SELECT item_id FROM zotero_item_map WHERE run_id = ? ORDER BY item_id")? {
        crate::metadata_sync::record_item_created(tx, device_id, id)?;
    }
    for id in ids("SELECT attachment_id FROM zotero_attachment_map
         WHERE run_id = ? AND created = 1 ORDER BY attachment_id")?
    {
        crate::metadata_sync::record_attachment_linked(tx, device_id, id)?;
    }
    for id in ids("SELECT group_id FROM zotero_groups_created WHERE run_id = ? ORDER BY group_id")?
    {
        crate::metadata_sync::record_group_set(tx, device_id, id, None)?;
    }
    let members = tx
        .prepare(
            "SELECT m.item_id, m.group_id FROM item_groups m
             JOIN zotero_item_map z ON z.item_id = m.item_id WHERE z.run_id = ?
             ORDER BY m.item_id, m.group_id",
        )?
        .query_map([run_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    for (item, group) in members {
        crate::metadata_sync::record_membership(tx, device_id, item, group, true)?;
    }
    Ok(())
}

/// Peers that received this run delete the same links and unedited items.
fn record_rollback_for_sync(tx: &Connection, device_id: &str, run_id: i64) -> Result<()> {
    let ids = |sql: &str| -> Result<Vec<i64>> {
        let mut query = tx.prepare(sql)?;
        let rows = query.query_map([run_id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    };
    for id in ids("SELECT attachment_id FROM zotero_attachment_map
         WHERE run_id = ? AND created = 1 ORDER BY attachment_id")?
    {
        crate::metadata_sync::record_attachment_unlinked(tx, device_id, id)?;
    }
    for id in ids("SELECT item_id FROM zotero_item_map WHERE run_id = ? ORDER BY item_id")? {
        crate::metadata_sync::record_item_deleted(tx, device_id, id)?;
    }
    Ok(())
}
