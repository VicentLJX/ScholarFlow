use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) type Result<T> = std::result::Result<T, LibraryError>;

#[derive(Debug)]
pub struct LibraryError(String);

impl LibraryError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for LibraryError {}

impl From<rusqlite::Error> for LibraryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new(format!("SQLite 操作失败：{error}"))
    }
}

impl From<std::io::Error> for LibraryError {
    fn from(error: std::io::Error) -> Self {
        Self::new(format!("文件操作失败：{error}"))
    }
}

pub struct Library {
    pub(crate) db: Connection,
    pub(crate) blobs: PathBuf,
    pub(crate) replica_id: String,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self> {
        let blobs = root.join("attachments");
        fs::create_dir_all(&blobs)?;
        let mut db = Connection::open(root.join("library.sqlite3"))?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;",
        )?;
        migrate_database(&mut db)?;
        let replica_id = crate::metadata_sync::open_replica_id(root, &db)?;
        Ok(Self {
            db,
            blobs,
            replica_id,
        })
    }

    pub fn snapshot(&self, query: &str, area: Area) -> Result<Snapshot> {
        let (area, group_id) = match area {
            Area::All => ("all", 0),
            Area::Favorites => ("favorites", 0),
            Area::Collection { id } => ("collection", id),
            Area::Tag { id } => ("tag", id),
        };
        let counts = self.db.query_row(
            "SELECT count(*), coalesce(sum(favorite), 0) FROM items",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let query = query.trim().replace('\0', "");
        let phrase = format!("\"{}\"", query.replace('"', "\"\""));
        let mut stmt = self.db.prepare(
            "SELECT i.id, title, authors, year, publication, favorite, added_at,
                    (SELECT count(*) FROM attachments a WHERE a.item_id = i.id)
             FROM items i
             WHERE (?1 = 'all' OR (?1 = 'favorites' AND favorite = 1)
               OR EXISTS (
                 SELECT 1 FROM item_groups m JOIN groups g ON g.id = m.group_id
                 WHERE m.item_id = i.id AND m.group_id = ?2 AND g.kind = ?1
               ))
               AND (?3 = '' OR (length(?3) < 3 AND (
                    instr(lower(title), ?3) > 0 OR instr(lower(authors), ?3) > 0
                    OR instr(lower(publication), ?3) > 0 OR instr(lower(doi), ?3) > 0
                    OR instr(lower(abstract_text), ?3) > 0 OR instr(CAST(year AS TEXT), ?3) > 0
                 )) OR i.id IN (SELECT rowid FROM item_search WHERE item_search MATCH ?4)
                 OR EXISTS (
                   SELECT 1 FROM item_groups m JOIN groups g ON g.id = m.group_id
                   WHERE m.item_id = i.id AND instr(lower(g.name), ?3) > 0
                 ))
             ORDER BY added_at DESC, i.id DESC",
        )?;
        let items = stmt
            .query_map(
                params![area, group_id, query.to_ascii_lowercase(), phrase],
                |row| {
                    Ok(Item {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        authors: row.get(2)?,
                        year: row.get(3)?,
                        publication: row.get(4)?,
                        favorite: row.get(5)?,
                        added_at: row.get(6)?,
                        attachment_count: row.get(7)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;

        Ok(Snapshot {
            items,
            collections: self.groups(GroupKind::Collection, None)?,
            tags: self.groups(GroupKind::Tag, None)?,
            total: counts.0,
            favorites: counts.1,
        })
    }

    pub fn detail(&self, id: i64) -> Result<Detail> {
        let (metadata, favorite, added_at) = self
            .db
            .query_row(
                "SELECT title, authors, year, publication, doi, abstract_text, favorite, added_at
             FROM items WHERE id = ?",
                [id],
                |row| {
                    Ok((
                        Metadata {
                            title: row.get(0)?,
                            authors: row.get(1)?,
                            year: row.get(2)?,
                            publication: row.get(3)?,
                            doi: row.get(4)?,
                            abstract_text: row.get(5)?,
                        },
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| LibraryError::new("此文献已不存在。"))?;

        let mut stmt = self.db.prepare(
            "SELECT id, filename, sha256, byte_size, present FROM attachments
             WHERE item_id = ? ORDER BY id",
        )?;
        let attachments = stmt
            .query_map([id], |row| {
                Ok(Attachment {
                    id: row.get(0)?,
                    filename: row.get(1)?,
                    sha256: row.get(2)?,
                    byte_size: row.get(3)?,
                    available: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Detail {
            id,
            metadata,
            favorite,
            added_at,
            attachments,
            collections: self.groups(GroupKind::Collection, Some(id))?,
            tags: self.groups(GroupKind::Tag, Some(id))?,
        })
    }

    pub fn update_metadata(&self, id: i64, metadata: Metadata) -> Result<()> {
        let metadata = normalize_metadata(metadata)?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let (item_uuid, previous) = transaction.query_row(
            "SELECT uuid, title, authors, year, publication, doi, abstract_text FROM items WHERE id = ?",
            [id], |row| Ok((row.get::<_, String>(0)?, metadata_from_row(row, 1)?)),
        ).optional()?.ok_or_else(|| LibraryError::new("此文献已不存在。"))?;
        if previous != metadata {
            write_metadata(&transaction, id, &metadata)?;
            crate::metadata_sync::record_edit(
                &transaction,
                &self.replica_id,
                &item_uuid,
                &previous,
                &metadata,
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Deletes an item and its attachment links. Content objects stay in the
    /// library, so reading records and backups keep their PDFs.
    pub fn delete_item(&self, id: i64) -> Result<()> {
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        delete_item_recorded(&transaction, &self.replica_id, id)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn set_favorite(&self, id: i64, value: bool) -> Result<()> {
        require_change(
            self.db.execute(
                "UPDATE items SET favorite = ?1 WHERE id = ?2",
                params![value, id],
            )?,
            "此文献已不存在。",
        )
    }

    fn groups(&self, kind: GroupKind, item_id: Option<i64>) -> Result<Vec<Group>> {
        let mut stmt = self.db.prepare(
            "SELECT g.id, g.name, (SELECT count(*) FROM item_groups m WHERE m.group_id = g.id)
             FROM groups g WHERE g.kind = ?1 AND (?2 IS NULL OR EXISTS (
               SELECT 1 FROM item_groups m WHERE m.group_id = g.id AND m.item_id = ?2
             )) ORDER BY g.name, g.id",
        )?;
        let rows = stmt.query_map(params![kind.database_key(), item_id], |row| {
            Ok(Group {
                id: row.get(0)?,
                name: row.get(1)?,
                count: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_group(&self, kind: GroupKind, name: &str) -> Result<i64> {
        let name = group_name(name)?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let id = transaction
            .query_row(
                "INSERT INTO groups (kind, name) VALUES (?1, ?2)
             ON CONFLICT(kind, name) DO NOTHING RETURNING id",
                params![kind.database_key(), name],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| LibraryError::new("该名称已存在。"))?;
        crate::metadata_sync::record_group_set(&transaction, &self.replica_id, id, None)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn rename_group(&self, kind: GroupKind, id: i64, name: &str) -> Result<()> {
        let name = group_name(name)?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let previous: Option<String> = transaction
            .query_row(
                "SELECT name FROM groups WHERE id = ?1 AND kind = ?2",
                params![id, kind.database_key()],
                |row| row.get(0),
            )
            .optional()?;
        let updated = transaction.execute(
            "UPDATE OR IGNORE groups SET name = ?1 WHERE id = ?2 AND kind = ?3",
            params![name, id, kind.database_key()],
        )?;
        require_change(updated, "此名称已存在，或该分类已移除。")?;
        if previous.as_deref() != Some(name) {
            crate::metadata_sync::record_group_set(&transaction, &self.replica_id, id, previous)?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn remove_group(&self, kind: GroupKind, id: i64) -> Result<()> {
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let exists = transaction
            .query_row(
                "SELECT 1 FROM groups WHERE id = ?1 AND kind = ?2",
                params![id, kind.database_key()],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !exists {
            return Err(LibraryError::new("该分类已移除。"));
        }
        crate::metadata_sync::record_group_deleted(&transaction, &self.replica_id, id)?;
        transaction.execute("DELETE FROM groups WHERE id = ?", [id])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn set_group(
        &self,
        item_id: i64,
        kind: GroupKind,
        group_id: i64,
        assigned: bool,
    ) -> Result<()> {
        let args = params![item_id, group_id, kind.database_key()];
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let changed = if assigned {
            transaction.execute(
                "INSERT INTO item_groups(item_id, group_id) VALUES (
                  ?1, (SELECT id FROM groups WHERE id = ?2 AND kind = ?3)
                 ) ON CONFLICT(item_id, group_id) DO NOTHING",
                args,
            )?
        } else {
            transaction.execute(
                "DELETE FROM item_groups WHERE item_id = ?1 AND group_id = (
                  SELECT id FROM groups WHERE id = ?2 AND kind = ?3
                 )",
                args,
            )?
        };
        if changed == 1 {
            crate::metadata_sync::record_membership(
                &transaction,
                &self.replica_id,
                item_id,
                group_id,
                assigned,
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}

/// Deletes an item inside the caller's transaction and records the deletion.
pub(crate) fn delete_item_recorded(db: &Connection, device_id: &str, id: i64) -> Result<()> {
    if db
        .query_row("SELECT 1 FROM items WHERE id = ?", [id], |_| Ok(()))
        .optional()?
        .is_none()
    {
        return Err(LibraryError::new("此文献已不存在。"));
    }
    let links = db
        .prepare("SELECT id FROM attachments WHERE item_id = ?")?
        .query_map([id], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for link in links {
        crate::metadata_sync::record_attachment_unlinked(db, device_id, link)?;
    }
    crate::metadata_sync::record_item_deleted(db, device_id, id)?;
    db.execute("DELETE FROM items WHERE id = ?", [id])?;
    Ok(())
}

fn group_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(LibraryError::new("请输入 1 到 80 个字符作为名称。"));
    }
    Ok(name)
}

pub(crate) fn require_change(rows: usize, missing: &str) -> Result<()> {
    if rows == 0 {
        return Err(LibraryError::new(missing));
    }
    Ok(())
}

pub(crate) const SCHEMA_VERSION: i32 = 9;

pub(crate) fn migrate_database(db: &mut Connection) -> Result<()> {
    migrate_database_to(db, SCHEMA_VERSION)
}

pub(crate) fn migrate_database_to(db: &mut Connection, target: i32) -> Result<()> {
    let migration = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i32 = migration.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if !(1..=SCHEMA_VERSION).contains(&target) || !(0..=target).contains(&version) {
        return Err(LibraryError::new(
            "此文献库由更新版本创建，请升级 ScholarFlow。",
        ));
    }
    if version == 0 {
        migration.execute_batch(include_str!("schema.sql"))?;
    }
    if version < 2 && target >= 2 {
        migration.execute_batch(include_str!("schema_v2.sql"))?;
    }
    if version < 3 && target >= 3 {
        migration.execute_batch(include_str!("zotero_schema.sql"))?;
        migration.pragma_update(None, "user_version", 3)?;
    }
    if version < 4 && target >= 4 {
        migration.execute_batch(include_str!("schema_v4.sql"))?;
    }
    if version < 5 && target >= 5 {
        migration.execute_batch(include_str!("schema_v5.sql"))?;
    }
    if version < 6 && target >= 6 {
        migration.execute_batch(include_str!("schema_v6.sql"))?;
    }
    if version < 7 && target >= 7 {
        migration.execute_batch(include_str!("schema_v7.sql"))?;
    }
    if version < 8 && target >= 8 {
        migration.execute_batch(include_str!("schema_v8.sql"))?;
    }
    if version < 9 && target >= 9 {
        migration.execute_batch(include_str!("schema_v9.sql"))?;
    }
    migration.commit()?;
    Ok(())
}

pub(crate) fn metadata_from_row(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> rusqlite::Result<Metadata> {
    Ok(Metadata {
        title: row.get(offset)?,
        authors: row.get(offset + 1)?,
        year: row.get(offset + 2)?,
        publication: row.get(offset + 3)?,
        doi: row.get(offset + 4)?,
        abstract_text: row.get(offset + 5)?,
    })
}

pub(crate) fn normalize_metadata(mut metadata: Metadata) -> Result<Metadata> {
    for (field, maximum) in [
        (&mut metadata.title, 1024),
        (&mut metadata.authors, 4096),
        (&mut metadata.publication, 1024),
        (&mut metadata.doi, 512),
        (&mut metadata.abstract_text, 40_000),
    ] {
        let value = field.trim();
        if value.chars().count() > maximum {
            return Err(LibraryError::new("一个或多个字段超出长度限制。"));
        }
        if value.len() != field.len() {
            *field = value.to_owned();
        }
    }
    if metadata.title.is_empty() {
        return Err(LibraryError::new("请输入文献标题。"));
    }
    if metadata
        .year
        .is_some_and(|year| !(1..=9999).contains(&year))
    {
        return Err(LibraryError::new("年份应介于 1 和 9999 之间。"));
    }
    Ok(metadata)
}

pub(crate) fn write_metadata(db: &Connection, id: i64, metadata: &Metadata) -> Result<()> {
    require_change(
        db.execute(
            "UPDATE items SET title = ?1, authors = ?2, year = ?3, publication = ?4,
                doi = ?5, abstract_text = ?6 WHERE id = ?7",
            params![
                metadata.title,
                metadata.authors,
                metadata.year,
                metadata.publication,
                metadata.doi,
                metadata.abstract_text,
                id
            ],
        )?,
        "此文献已不存在。",
    )
}
