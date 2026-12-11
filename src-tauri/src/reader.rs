use crate::library::{require_change, Library, LibraryError, Result};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

const MAX_RANGE: u32 = 512 * 1024;
pub(crate) const MAX_PAGE: u32 = 100_000;
pub(crate) const MAX_NOTE_CHARS: usize = 8192;
pub(crate) const MAX_QUADS: usize = 256;

#[derive(Debug, Serialize)]
pub struct Annotation {
    pub id: String,
    pub page: u32,
    pub text: String,
    pub note: String,
    pub quads: Vec<[f64; 8]>,
}

#[derive(Debug, Serialize)]
pub struct ReaderState {
    pub page: u32,
    pub zoom: Option<f64>,
    pub position: Option<ReadingOffset>,
    pub annotations: Vec<Annotation>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadingOffset {
    pub x: f64,
    pub y: f64,
}

impl ReadingOffset {
    fn is_valid(self) -> bool {
        (0.0..=1.0).contains(&self.x) && (0.0..=1.0).contains(&self.y)
    }
}

impl Library {
    pub fn read_pdf_range(&self, id: i64, offset: u64, length: u32) -> Result<Vec<u8>> {
        if length == 0 || length > MAX_RANGE {
            return Err(LibraryError::new("PDF 读取区间超出大小限制。"));
        }
        let mut source = File::open(self.pdf_path(id)?)?;
        let end = offset
            .checked_add(u64::from(length))
            .ok_or_else(|| LibraryError::new("PDF 读取偏移无效。"))?;
        if end > source.metadata()?.len() {
            return Err(LibraryError::new("PDF 读取区间超出文件。"));
        }
        source.seek(SeekFrom::Start(offset))?;
        let mut data = vec![0; length as usize];
        source.read_exact(&mut data)?;
        Ok(data)
    }

    fn content_hash(&self, id: i64) -> Result<String> {
        self.db
            .query_row("SELECT sha256 FROM attachments WHERE id = ?", [id], |row| {
                row.get(0)
            })
            .optional()?
            .ok_or_else(|| LibraryError::new("该附件已被移除。"))
    }

    pub fn reader_state(&self, id: i64) -> Result<ReaderState> {
        let hash = self.content_hash(id)?;
        let (page, zoom, encoded): (_, _, Option<String>) = self
            .db
            .query_row(
                "SELECT page, zoom, position_json FROM reading_progress WHERE sha256 = ?",
                [&hash],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .unwrap_or((1, None, None));
        let position = encoded
            .as_deref()
            .and_then(|value| serde_json::from_str::<ReadingOffset>(value).ok())
            .filter(|position| position.is_valid());
        let mut entries = self.db.prepare(
            "SELECT id, page, text, note FROM annotations
             WHERE sha256 = ? ORDER BY page, created_at, id",
        )?;
        let mut quads = self.db.prepare(
            "SELECT x1,y1,x2,y2,x3,y3,x4,y4 FROM annotation_quads
             WHERE annotation_id = ? ORDER BY ordinal",
        )?;
        let rows = entries.query_map([hash], |row| {
            Ok(Annotation {
                id: row.get(0)?,
                page: row.get(1)?,
                text: row.get(2)?,
                note: row.get(3)?,
                quads: Vec::new(),
            })
        })?;
        let mut annotations = Vec::new();
        for entry in rows {
            let mut entry = entry?;
            entry.quads = quads
                .query_map([&entry.id], |row| {
                    Ok([
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ])
                })?
                .collect::<rusqlite::Result<_>>()?;
            annotations.push(entry);
        }
        Ok(ReaderState {
            page,
            zoom,
            position,
            annotations,
        })
    }

    pub fn save_reading_progress(&self, id: i64, page: u32, zoom: Option<f64>) -> Result<()> {
        self.save_reading_position(id, page, zoom, None)
    }

    pub fn save_reading_position(
        &self,
        id: i64,
        page: u32,
        zoom: Option<f64>,
        position: Option<ReadingOffset>,
    ) -> Result<()> {
        validate_page(page)?;
        if zoom.is_some_and(|zoom| !(0.25..=4.0).contains(&zoom)) {
            return Err(LibraryError::new("PDF 缩放比例无效。"));
        }
        if position.is_some_and(|position| !position.is_valid()) {
            return Err(LibraryError::new("PDF 页内位置无效。"));
        }
        let encoded = position
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| LibraryError::new(format!("PDF 页内位置无法保存：{error}")))?;
        let hash = self.content_hash(id)?;
        self.db.execute(
            "INSERT INTO reading_progress(sha256, page, zoom, position_json) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(sha256) DO UPDATE SET page = excluded.page, zoom = excluded.zoom,
             position_json = excluded.position_json, updated_at = unixepoch()",
            params![hash, page, zoom, encoded],
        )?;
        Ok(())
    }

    pub fn create_annotation(
        &mut self,
        id: i64,
        page: u32,
        text: &str,
        note: &str,
        quads: Vec<[f64; 8]>,
    ) -> Result<Annotation> {
        validate_page(page)?;
        let text = text.trim();
        let note = note.trim();
        if text.is_empty() || text.chars().count() > MAX_NOTE_CHARS {
            return Err(LibraryError::new("高亮文本为空或超出长度限制。"));
        }
        validate_note(note)?;
        if quads.is_empty() || quads.len() > MAX_QUADS || quads.iter().any(|quad| !valid_quad(quad))
        {
            return Err(LibraryError::new("高亮选区超出页面坐标或数量限制。"));
        }
        let hash = self.content_hash(id)?;
        let transaction = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let annotation_id: String = transaction.query_row(
            "INSERT INTO annotations(id, sha256, page, text, note)
             VALUES ((SELECT value FROM new_uuid), ?1, ?2, ?3, ?4) RETURNING id",
            params![hash, page, text, note],
            |row| row.get(0),
        )?;
        {
            let mut stmt = transaction.prepare(
                "INSERT INTO annotation_quads(annotation_id,ordinal,x1,y1,x2,y2,x3,y3,x4,y4)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            )?;
            for (index, [x1, y1, x2, y2, x3, y3, x4, y4]) in quads.iter().enumerate() {
                stmt.execute(params![
                    annotation_id,
                    index as i64,
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                    x4,
                    y4
                ])?;
            }
        }
        crate::metadata_sync::record_annotation_created(
            &transaction,
            &self.replica_id,
            &annotation_id,
            &crate::metadata_sync::AnnotationValue {
                sha256: hash,
                page,
                text: text.to_owned(),
                note: note.to_owned(),
                quads: quads.clone(),
            },
        )?;
        transaction.commit()?;
        Ok(Annotation {
            id: annotation_id,
            page,
            text: text.to_owned(),
            note: note.to_owned(),
            quads,
        })
    }

    pub fn update_annotation(&self, id: i64, annotation_id: &str, note: &str) -> Result<()> {
        let note = note.trim();
        validate_note(note)?;
        let hash = self.content_hash(id)?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let previous: String = transaction
            .query_row(
                "SELECT note FROM annotations WHERE id = ?1 AND sha256 = ?2",
                params![annotation_id, hash],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| LibraryError::new("找不到该 PDF 的批注。"))?;
        if previous != note {
            transaction.execute(
                "UPDATE annotations SET note = ?1, updated_at = unixepoch() WHERE id = ?2",
                params![note, annotation_id],
            )?;
            crate::metadata_sync::record_note_edit(
                &transaction,
                &self.replica_id,
                annotation_id,
                &previous,
                note,
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn delete_annotation(&self, id: i64, annotation_id: &str) -> Result<()> {
        let hash = self.content_hash(id)?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        require_change(
            transaction.execute(
                "DELETE FROM annotations WHERE id = ?1 AND sha256 = ?2",
                params![annotation_id, hash],
            )?,
            "找不到该 PDF 的批注。",
        )?;
        crate::metadata_sync::record_annotation_deleted(
            &transaction,
            &self.replica_id,
            annotation_id,
            &hash,
        )?;
        transaction.commit()?;
        Ok(())
    }
}

fn validate_page(page: u32) -> Result<()> {
    if (1..=MAX_PAGE).contains(&page) {
        return Ok(());
    }
    Err(LibraryError::new("PDF 页码无效。"))
}

fn validate_note(note: &str) -> Result<()> {
    if note.chars().count() <= MAX_NOTE_CHARS {
        return Ok(());
    }
    Err(LibraryError::new("批注内容超出长度限制。"))
}

pub(crate) fn valid_quad(quad: &[f64; 8]) -> bool {
    if !quad.iter().all(|value| (0.0..=1.0).contains(value)) {
        return false;
    }
    quad.chunks_exact(2).any(|point| point[0] != quad[0])
        && quad.chunks_exact(2).any(|point| point[1] != quad[1])
}
