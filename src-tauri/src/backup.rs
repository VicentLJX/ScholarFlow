mod shelf;

use crate::{
    attachments::MAX_PDF_BYTES,
    library::{migrate_database_to, Library, LibraryError, Result, SCHEMA_VERSION},
    local_files::ReadDirectory,
};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
pub use shelf::{list_copies, schedule_copy, selected_copy, CopyInfo};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::Builder;

const FORMAT_VERSION: u32 = 1;
const FIRST_BACKUP_SCHEMA: i32 = 3;
const MANIFEST_NAME: &str = "manifest.json";
pub(crate) const DATABASE_NAME: &str = "library.sqlite3";
const ATTACHMENTS: &str = "attachments";
const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;

type AttachmentInventory = BTreeMap<String, Option<u64>>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReceipt {
    pub path: PathBuf,
    pub item_count: u64,
    pub attachment_count: usize,
    pub bytes: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format_version: u32,
    schema_version: i32,
    item_count: u64,
    database: FileDigest,
    attachments: Vec<FileDigest>,
}

#[derive(Deserialize, Eq, PartialEq, Serialize)]
struct FileDigest {
    sha256: String,
    bytes: u64,
}

impl Library {
    pub fn create_backup(&self, parent: &Path) -> Result<BackupReceipt> {
        let stage = Builder::new()
            .prefix("ScholarFlow-Backup-")
            .tempdir_in(parent)?;
        let database_path = stage.path().join(DATABASE_NAME);
        let archived = stage.path().join(ATTACHMENTS);
        fs::create_dir(&archived)?;
        snapshot_sqlite(&self.db, &database_path)?;

        let (schema_version, item_count, inventory) = inspect_snapshot(&database_path)?;
        let database = digest(File::open(&database_path)?, None, u64::MAX)?;
        let source = ReadDirectory::open(&self.blobs.canonicalize()?)?;
        let mut attachments = Vec::with_capacity(inventory.len());

        for (hash, bytes) in inventory {
            let filename = blob_name(&hash)?;
            let file = source
                .file(&filename)
                .map_err(|error| LibraryError::new(format!("无法备份附件 {filename}：{error}")))?;
            let length = file.metadata()?.len();
            verify_pdf_size(bytes.unwrap_or(length), length)?;
            let output = copy_file(file, &archived.join(&filename), length)?;
            if output.sha256 != hash {
                return Err(LibraryError::new(format!("库中的附件校验失败：{filename}")));
            }
            attachments.push(output);
        }

        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            schema_version,
            item_count,
            database,
            attachments,
        };
        let total_bytes =
            manifest
                .attachments
                .iter()
                .try_fold(manifest.database.bytes, |sum, file| {
                    sum.checked_add(file.bytes)
                        .ok_or_else(|| LibraryError::new("备份大小超出可记录范围。"))
                })?;
        sync_directory(&archived)?;
        write_manifest(stage.path(), &manifest)?;
        sync_directory(parent)?;
        let path = stage.keep();
        Ok(BackupReceipt {
            path,
            item_count,
            attachment_count: manifest.attachments.len(),
            bytes: total_bytes,
        })
    }
}

pub fn restore_backup(source: &Path, base: &Path) -> Result<CopyInfo> {
    let source = ReadDirectory::open(&source.canonicalize()?)?;
    let manifest = read_manifest(&source)?;
    if manifest.format_version != FORMAT_VERSION
        || !(FIRST_BACKUP_SCHEMA..=SCHEMA_VERSION).contains(&manifest.schema_version)
    {
        return Err(LibraryError::new(
            "当前版本无法恢复该备份格式或数据库版本。",
        ));
    }

    let stage = shelf::new_copy(base)?;
    let database_path = stage.path().join(DATABASE_NAME);
    verify_copy(
        source.file(DATABASE_NAME)?,
        &database_path,
        &manifest.database,
    )?;
    let (schema_version, item_count, mut inventory) = inspect_snapshot(&database_path)?;
    if schema_version != manifest.schema_version
        || item_count != manifest.item_count
        || inventory.len() != manifest.attachments.len()
    {
        return Err(LibraryError::new(
            "备份清单与数据库中的文献或附件数量不一致。",
        ));
    }

    let source_blobs = source.folder(ATTACHMENTS)?;
    let destination = stage.path().join(ATTACHMENTS);
    fs::create_dir(&destination)?;
    for file in &manifest.attachments {
        let name = blob_name(&file.sha256)?;
        let expected = inventory
            .remove(&file.sha256)
            .ok_or_else(|| LibraryError::new(format!("备份清单包含未知或重复的附件：{name}")))?;
        verify_pdf_size(expected.unwrap_or(file.bytes), file.bytes)?;
        verify_copy(source_blobs.file(&name)?, &destination.join(name), file)?;
    }
    sync_directory(&destination)?;
    shelf::finish_copy(stage)
}

fn snapshot_sqlite(source: &Connection, path: &Path) -> Result<()> {
    let mut target = Connection::open(path)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    {
        let backup = Backup::new(source, &mut target)?;
        loop {
            match backup.step(256)? {
                StepResult::Done => break,
                StepResult::More => {}
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
            if Instant::now() >= deadline {
                return Err(LibraryError::new(
                    "SQLite 备份未能在时限内完成，请稍后重试。",
                ));
            }
        }
    }
    target.pragma_update(None, "journal_mode", "DELETE")?;
    drop(target);
    File::open(path)?.sync_all()?;
    Ok(())
}

fn inspect_snapshot(path: &Path) -> Result<(i32, u64, AttachmentInventory)> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA query_only = ON;")?;
    let version: i32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(FIRST_BACKUP_SCHEMA..=SCHEMA_VERSION).contains(&version) {
        return Err(LibraryError::new("数据库的 schema 版本与当前应用不兼容。"));
    }
    let mut expected = Connection::open_in_memory()?;
    migrate_database_to(&mut expected, version)?;
    if schema(&connection)? != schema(&expected)? {
        return Err(LibraryError::new("备份数据库的表或触发器结构与预期不符。"));
    }

    let integrity: String =
        connection.pragma_query_value(None, "integrity_check", |row| row.get(0))?;
    let has_violations: bool = connection.prepare("PRAGMA foreign_key_check")?.exists([])?;
    if integrity != "ok" || has_violations {
        return Err(LibraryError::new("备份数据库完整性或外键校验失败。"));
    }
    let item_count: i64 =
        connection.query_row("SELECT count(*) FROM items", [], |row| row.get(0))?;
    // From v5, a synced reference can wait for its content object to be downloaded.
    let pending = if version >= 5 {
        "SELECT sha256 FROM attachments WHERE present = 0"
    } else {
        "SELECT NULL WHERE 0"
    };
    let mut stmt = connection.prepare(&format!(
        "SELECT sha256, max(byte_size) FROM (
           SELECT sha256, byte_size FROM attachments
           UNION ALL SELECT sha256, NULL FROM reading_progress
           UNION ALL SELECT sha256, NULL FROM annotations
         ) WHERE sha256 NOT IN ({pending}) GROUP BY sha256"
    ))?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get::<_, Option<i64>>(1)?.map(|size| size as u64),
        ))
    })?;
    let inventory = rows.collect::<rusqlite::Result<_>>()?;
    Ok((version, item_count as u64, inventory))
}

fn schema(connection: &Connection) -> Result<Vec<(String, String, String)>> {
    let mut stmt = connection.prepare(
        "SELECT type, name, sql FROM sqlite_schema WHERE sql IS NOT NULL
         AND name NOT GLOB 'sqlite_*' ORDER BY type, name",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn blob_name(hash: &str) -> Result<String> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
    {
        return Err(LibraryError::new("备份包含不合法的附件哈希。"));
    }
    Ok(format!("{hash}.pdf"))
}

fn verify_pdf_size(expected: u64, actual: u64) -> Result<()> {
    if expected != actual || !(5..=MAX_PDF_BYTES).contains(&actual) {
        return Err(LibraryError::new("附件大小与清单不符或超出 PDF 限制。"));
    }
    Ok(())
}

fn verify_copy(source: File, path: &Path, expected: &FileDigest) -> Result<()> {
    if source.metadata()?.len() != expected.bytes {
        return Err(LibraryError::new("备份文件的大小与清单不符。"));
    }
    if copy_file(source, path, expected.bytes)? != *expected {
        return Err(LibraryError::new("备份文件的 SHA-256 与清单不符。"));
    }
    Ok(())
}

fn copy_file(source: File, path: &Path, length: u64) -> Result<FileDigest> {
    let mut output = OpenOptions::new().write(true).create_new(true).open(path)?;
    let result = digest(source, Some(&mut output), length)?;
    if result.bytes != length {
        return Err(LibraryError::new("读取时文件大小发生变化。"));
    }
    output.sync_all()?;
    Ok(result)
}

fn digest(mut source: File, mut target: Option<&mut File>, limit: u64) -> Result<FileDigest> {
    let mut hash = Sha256::new();
    let mut bytes = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes = bytes
            .checked_add(n as u64)
            .ok_or_else(|| LibraryError::new("文件大小超出限制。"))?;
        if bytes > limit {
            return Err(LibraryError::new("读取时文件大小超出清单。"));
        }
        hash.update(&buffer[..n]);
        if let Some(output) = target.as_mut() {
            output.write_all(&buffer[..n])?;
        }
    }
    Ok(FileDigest {
        sha256: format!("{:x}", hash.finalize()),
        bytes,
    })
}

fn read_manifest(source: &ReadDirectory) -> Result<Manifest> {
    let file = source
        .file(MANIFEST_NAME)
        .map_err(|error| LibraryError::new(format!("无法读取备份清单：{error}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(LibraryError::new("备份清单过大。"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| LibraryError::new(format!("备份清单格式无效：{error}")))
}

fn write_manifest(dir: &Path, manifest: &Manifest) -> Result<()> {
    let bytes = serde_json::to_vec(manifest)
        .map_err(|error| LibraryError::new(format!("无法写入备份清单：{error}")))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(LibraryError::new("备份清单过大。"));
    }
    let mut draft = tempfile::NamedTempFile::new_in(dir)?;
    draft.write_all(&bytes)?;
    draft.as_file().sync_all()?;
    draft
        .persist_noclobber(dir.join(MANIFEST_NAME))
        .map_err(|error| error.error)?;
    sync_directory(dir)
}

pub(crate) fn sync_directory(directory: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(directory)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = directory;
    Ok(())
}
