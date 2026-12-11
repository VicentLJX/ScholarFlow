use crate::{
    library::{Library, LibraryError, Result},
    metadata_sync::{record_attachment_linked, record_item_created},
    model::{ImportOutcome, ImportStatus},
};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub(crate) const MAX_PDF_BYTES: u64 = 100 * 1024 * 1024;

impl Library {
    pub fn import_pdf(&mut self, source: &Path, attach_to: Option<i64>) -> Result<ImportOutcome> {
        let (staged, hash, size) = stage_pdf_file(File::open(source)?, &self.blobs)?;
        let filename = source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("附件.pdf");
        let title = source
            .file_stem()
            .and_then(|name| name.to_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("未命名文献");
        let transaction = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        if let Some(id) = attach_to {
            transaction
                .query_row("SELECT id FROM items WHERE id = ?", [id], |_| Ok(()))
                .optional()?
                .ok_or_else(|| LibraryError::new("目标文献已不存在。"))?;
        }

        let existing = transaction
            .query_row(
                "SELECT item_id, id FROM attachments WHERE sha256 = ?",
                [&hash],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        publish_pdf(staged, &self.blobs, &hash, size)?;

        if let Some((item_id, attachment_id)) = existing {
            // A synced reference may have been waiting for these bytes.
            transaction.execute(
                "UPDATE attachments SET present = 1 WHERE id = ? AND present = 0",
                [attachment_id],
            )?;
            transaction.commit()?;
            return Ok(ImportOutcome {
                item_id,
                attachment_id,
                status: ImportStatus::Duplicate,
            });
        }

        let item_id = match attach_to {
            Some(id) => id,
            None => {
                let id = transaction.query_row(
                    "INSERT INTO items(title) VALUES (?) RETURNING id",
                    [title],
                    |row| row.get(0),
                )?;
                record_item_created(&transaction, &self.replica_id, id)?;
                id
            }
        };
        let attachment_id = transaction.query_row(
            "INSERT INTO attachments(item_id, sha256, filename, byte_size)
             VALUES (?1, ?2, ?3, ?4) RETURNING id",
            params![item_id, hash, filename, size as i64],
            |row| row.get(0),
        )?;
        record_attachment_linked(&transaction, &self.replica_id, attachment_id)?;
        transaction.commit()?;
        Ok(ImportOutcome {
            item_id,
            attachment_id,
            status: ImportStatus::Imported,
        })
    }

    pub fn pdf_path(&self, id: i64) -> Result<PathBuf> {
        let (hash, size, present): (String, i64, bool) = self
            .db
            .query_row(
                "SELECT sha256, byte_size, present FROM attachments WHERE id = ?",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| LibraryError::new("该附件已被移除。"))?;
        if !present {
            return Err(LibraryError::new(
                "此附件的 PDF 尚未从同步存储下载，请先同步。",
            ));
        }
        let size = u64::try_from(size).map_err(|_| LibraryError::new("库中的附件大小异常。"))?;
        let path = self.blobs.join(format!("{hash}.pdf"));
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| LibraryError::new(format!("无法读取库中附件：{error}")))?;
        if !metadata.is_file() || metadata.len() != size || size > MAX_PDF_BYTES {
            return Err(LibraryError::new("库中的附件大小异常，或附件已损坏。"));
        }
        Ok(path)
    }

    pub fn read_pdf(&self, id: i64) -> Result<Vec<u8>> {
        Ok(fs::read(self.pdf_path(id)?)?)
    }

    pub fn export_pdf(&self, id: i64, destination: &Path) -> Result<()> {
        let directory = destination
            .parent()
            .ok_or_else(|| LibraryError::new("请选择有效的保存位置。"))?;
        let mut draft = NamedTempFile::new_in(directory)?;
        io::copy(&mut File::open(self.pdf_path(id)?)?, &mut draft)?;
        draft.as_file().sync_all()?;
        draft.persist_noclobber(destination).map_err(|error| {
            if error.error.kind() == io::ErrorKind::AlreadyExists {
                LibraryError::new("目标文件已存在，请选择新的文件名。")
            } else {
                error.error.into()
            }
        })?;
        Ok(())
    }

    pub fn remove_attachment(&self, id: i64) -> Result<()> {
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        if transaction
            .query_row("SELECT 1 FROM attachments WHERE id = ?", [id], |_| Ok(()))
            .optional()?
            .is_none()
        {
            return Err(LibraryError::new("该附件已被移除。"));
        }
        crate::metadata_sync::record_attachment_unlinked(&transaction, &self.replica_id, id)?;
        transaction.execute("DELETE FROM attachments WHERE id = ?", [id])?;
        transaction.commit()?;
        Ok(())
    }
}

pub(crate) fn publish_pdf(
    staged: NamedTempFile,
    blobs: &Path,
    hash: &str,
    size: u64,
) -> Result<()> {
    let path = blobs.join(format!("{hash}.pdf"));
    match staged.persist_noclobber(&path) {
        Ok(_) => {
            // The directory entry must be durable before SQLite commits its reference.
            #[cfg(unix)]
            File::open(blobs)?.sync_all()?;
        }
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            let stored = fs::symlink_metadata(&path)?;
            if !stored.is_file() || stored.len() != size {
                return Err(LibraryError::new(
                    "库中的同名附件可能已损坏，请先备份并检查。",
                ));
            }
        }
        Err(error) => return Err(error.error.into()),
    }
    Ok(())
}

pub(crate) fn stage_pdf_file(
    mut input: File,
    blobs: &Path,
) -> Result<(NamedTempFile, String, u64)> {
    let metadata = input.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_PDF_BYTES {
        return Err(LibraryError::new("请选择不超过 100 MiB 的本地 PDF 文件。"));
    }
    let mut header = [0; 5];
    match input.read_exact(&mut header) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            return Err(LibraryError::new("该文件没有有效的 PDF 文件头。"));
        }
        result => result?,
    }
    if &header != b"%PDF-" {
        return Err(LibraryError::new("该文件没有有效的 PDF 文件头。"));
    }

    let mut staged = NamedTempFile::new_in(blobs)?;
    let mut digest = Sha256::new();
    staged.write_all(&header)?;
    digest.update(header);
    let mut size = header.len() as u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size += count as u64;
        if size > MAX_PDF_BYTES {
            return Err(LibraryError::new("PDF 超过 100 MiB 的导入上限。"));
        }
        staged.write_all(&buffer[..count])?;
        digest.update(&buffer[..count]);
    }
    staged.as_file().sync_all()?;
    Ok((staged, format!("{:x}", digest.finalize()), size))
}

/// An attachment whose reference is synced but whose content object is not local yet.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingAttachment {
    pub id: i64,
    pub sha256: String,
    pub byte_size: u64,
}

impl Library {
    pub fn pending_attachments(&self) -> Result<Vec<PendingAttachment>> {
        let mut query = self.db.prepare(
            "SELECT id, sha256, byte_size FROM attachments WHERE present = 0 ORDER BY id",
        )?;
        let rows = query.query_map([], |row| {
            Ok(PendingAttachment {
                id: row.get(0)?,
                sha256: row.get(1)?,
                byte_size: row.get::<_, i64>(2)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn pending_attachment(&self, id: i64) -> Result<Option<PendingAttachment>> {
        Ok(self
            .pending_attachments()?
            .into_iter()
            .find(|pending| pending.id == id))
    }

    /// Opens a stored content object for upload after checking its recorded size.
    pub(crate) fn open_blob(&self, sha256: &str, size: u64) -> Result<File> {
        let path = self.blobs.join(format!("{sha256}.pdf"));
        let file = File::open(&path)
            .map_err(|error| LibraryError::new(format!("本机附件内容缺失，无法上传：{error}")))?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() != size || size > MAX_PDF_BYTES {
            return Err(LibraryError::new("库中的附件大小异常，或附件已损坏。"));
        }
        Ok(file)
    }

    /// Creates a private draft beside the content objects for a verified download.
    pub(crate) fn blob_draft(&self) -> Result<NamedTempFile> {
        Ok(NamedTempFile::new_in(&self.blobs)?)
    }

    /// Publishes downloaded bytes that already match the expected hash and size.
    pub(crate) fn install_blob(
        &self,
        staged: NamedTempFile,
        sha256: &str,
        size: u64,
    ) -> Result<()> {
        staged.as_file().sync_all()?;
        publish_pdf(staged, &self.blobs, sha256, size)?;
        self.db.execute(
            "UPDATE attachments SET present = 1 WHERE sha256 = ?1 AND byte_size = ?2",
            params![sha256, size as i64],
        )?;
        Ok(())
    }
}
