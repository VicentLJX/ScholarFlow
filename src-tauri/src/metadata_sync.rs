use crate::{
    attachments::MAX_PDF_BYTES,
    library::{
        metadata_from_row, normalize_metadata, require_change, write_metadata, Library,
        LibraryError, Result,
    },
    local_files::ReadDirectory,
    Metadata,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::Path,
};

/// Version 1 packets carry only metadata edits and remain readable.
const EDIT_ONLY_VERSION: u32 = 1;
const PROTOCOL_VERSION: u32 = 2;
const MAX_FILENAME_CHARS: usize = 255;
const MAX_CHANGES: usize = 64;
const REPLICA_FILE: &str = "metadata-replica-id";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetadataChange {
    pub sequence: u64,
    pub operation_id: String,
    pub item_uuid: String,
    pub base_sha256: String,
    pub value: Metadata,
}

/// Creates an item with a stable UUID on replicas that do not have it yet.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemCreation {
    pub sequence: u64,
    pub operation_id: String,
    pub item_uuid: String,
    pub created: Metadata,
}

/// Links a content object, identified by SHA-256, to an item.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentLink {
    pub sequence: u64,
    pub operation_id: String,
    pub item_uuid: String,
    pub attachment: AttachmentRef,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentRef {
    pub uuid: String,
    pub sha256: String,
    pub byte_size: u64,
    pub filename: String,
}

/// Deletes an item whose metadata still equals the state the deleting replica saw.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemDeletion {
    pub sequence: u64,
    pub operation_id: String,
    pub item_uuid: String,
    pub deleted: Metadata,
}

/// Removes an item-to-content relationship; the content object is kept.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentUnlink {
    pub sequence: u64,
    pub operation_id: String,
    pub item_uuid: String,
    pub unlinked: AttachmentRef,
}

/// A collection or tag as synced: kind is "collection" or "tag".
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupValue {
    pub kind: String,
    pub name: String,
}

/// Creates a group, or renames it when its current name equals `previous`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupChange {
    pub sequence: u64,
    pub operation_id: String,
    pub group_uuid: String,
    pub group: GroupValue,
    pub previous: Option<String>,
}

/// Removes a group; its items stay in the library.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupDeletion {
    pub sequence: u64,
    pub operation_id: String,
    pub group_uuid: String,
    pub removed: GroupValue,
}

/// Adds an item to, or removes it from, a group.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MembershipChange {
    pub sequence: u64,
    pub operation_id: String,
    pub item_uuid: String,
    pub group_uuid: String,
    pub member: bool,
}

/// A highlight on a content object, addressed by the PDF's SHA-256.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationValue {
    pub sha256: String,
    pub page: u32,
    pub text: String,
    pub note: String,
    pub quads: Vec<[f64; 8]>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationCreation {
    pub sequence: u64,
    pub operation_id: String,
    pub annotation_id: String,
    pub annotation: AnnotationValue,
}

/// Changes a note whose current text still equals `previous_note`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoteEdit {
    pub sequence: u64,
    pub operation_id: String,
    pub annotation_id: String,
    pub previous_note: String,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationDeletion {
    pub sequence: u64,
    pub operation_id: String,
    pub annotation_id: String,
    pub content_sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NotePayload {
    previous_note: String,
    note: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GroupPayload {
    group: GroupValue,
    previous: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MembershipPayload {
    group_uuid: String,
    member: bool,
}

/// Each variant has distinct required fields, so a version 1 edit keeps its
/// exact JSON shape and checksum.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SyncChange {
    Edit(MetadataChange),
    CreateItem(ItemCreation),
    LinkAttachment(AttachmentLink),
    DeleteItem(ItemDeletion),
    UnlinkAttachment(AttachmentUnlink),
    SetGroup(GroupChange),
    DeleteGroup(GroupDeletion),
    SetMembership(MembershipChange),
    CreateAnnotation(AnnotationCreation),
    EditNote(NoteEdit),
    DeleteAnnotation(AnnotationDeletion),
}

impl SyncChange {
    pub fn sequence(&self) -> u64 {
        match self {
            Self::Edit(change) => change.sequence,
            Self::CreateItem(change) => change.sequence,
            Self::LinkAttachment(change) => change.sequence,
            Self::DeleteItem(change) => change.sequence,
            Self::UnlinkAttachment(change) => change.sequence,
            Self::SetGroup(change) => change.sequence,
            Self::DeleteGroup(change) => change.sequence,
            Self::SetMembership(change) => change.sequence,
            Self::CreateAnnotation(change) => change.sequence,
            Self::EditNote(change) => change.sequence,
            Self::DeleteAnnotation(change) => change.sequence,
        }
    }

    pub fn operation_id(&self) -> &str {
        match self {
            Self::Edit(change) => &change.operation_id,
            Self::CreateItem(change) => &change.operation_id,
            Self::LinkAttachment(change) => &change.operation_id,
            Self::DeleteItem(change) => &change.operation_id,
            Self::UnlinkAttachment(change) => &change.operation_id,
            Self::SetGroup(change) => &change.operation_id,
            Self::DeleteGroup(change) => &change.operation_id,
            Self::SetMembership(change) => &change.operation_id,
            Self::CreateAnnotation(change) => &change.operation_id,
            Self::EditNote(change) => &change.operation_id,
            Self::DeleteAnnotation(change) => &change.operation_id,
        }
    }

    /// The item, or for group operations the group, that the change addresses.
    pub fn subject(&self) -> &str {
        match self {
            Self::Edit(change) => &change.item_uuid,
            Self::CreateItem(change) => &change.item_uuid,
            Self::LinkAttachment(change) => &change.item_uuid,
            Self::DeleteItem(change) => &change.item_uuid,
            Self::UnlinkAttachment(change) => &change.item_uuid,
            Self::SetGroup(change) => &change.group_uuid,
            Self::DeleteGroup(change) => &change.group_uuid,
            Self::SetMembership(change) => &change.item_uuid,
            Self::CreateAnnotation(change) => &change.annotation_id,
            Self::EditNote(change) => &change.annotation_id,
            Self::DeleteAnnotation(change) => &change.annotation_id,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Edit(_) => "edit",
            Self::CreateItem(_) => "createItem",
            Self::LinkAttachment(_) => "linkAttachment",
            Self::DeleteItem(_) => "deleteItem",
            Self::UnlinkAttachment(_) => "unlinkAttachment",
            Self::SetGroup(_) => "setGroup",
            Self::DeleteGroup(_) => "deleteGroup",
            Self::SetMembership(_) => "setMembership",
            Self::CreateAnnotation(_) => "createAnnotation",
            Self::EditNote(_) => "editNote",
            Self::DeleteAnnotation(_) => "deleteAnnotation",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetadataDelta {
    pub version: u32,
    pub library_id: String,
    pub device_id: String,
    pub after: u64,
    pub through: u64,
    pub changes: Vec<SyncChange>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataPacket {
    pub payload: MetadataDelta,
    pub sha256: String,
}

#[derive(Debug, Default, Serialize)]
pub struct ApplyMetadataReport {
    pub paused: bool,
    pub applied: usize,
    pub conflicts: usize,
    /// Earlier conflicts settled by a later change from the same replica.
    pub cleared: usize,
    pub duplicates: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataConflict {
    pub operation_id: String,
    pub item_uuid: String,
    pub kind: String,
    pub local: Option<Metadata>,
    pub incoming: Option<Metadata>,
    pub attachment: Option<AttachmentRef>,
    pub group: Option<GroupValue>,
    pub local_group: Option<GroupValue>,
    pub note: Option<String>,
    pub local_note: Option<String>,
}

impl Library {
    pub fn export_metadata_changes(&self, after: u64) -> Result<MetadataPacket> {
        let cursor = sql_sequence(after)?;
        let mut stmt = self.db.prepare(
            "SELECT seq, operation_id, item_uuid, kind, base_sha256, value_json FROM metadata_outbox
             WHERE device_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let records = stmt.query_map(
            params![self.replica_id, cursor, MAX_CHANGES as i64],
            outbox_row,
        )?;
        let mut changes = Vec::new();
        for record in records {
            changes.push(outbox_change(record?)?);
        }
        let version = if changes
            .iter()
            .all(|change| matches!(change, SyncChange::Edit(_)))
        {
            EDIT_ONLY_VERSION
        } else {
            PROTOCOL_VERSION
        };
        let payload = MetadataDelta {
            version,
            library_id: library_id(&self.db)?,
            device_id: self.replica_id.clone(),
            after,
            through: changes.last().map_or(after, SyncChange::sequence),
            changes,
        };
        Ok(MetadataPacket {
            sha256: checksum(&payload)?,
            payload,
        })
    }

    pub fn apply_metadata_changes(
        &mut self,
        packet: &MetadataPacket,
    ) -> Result<ApplyMetadataReport> {
        validate(packet)?;
        let delta = &packet.payload;
        if self.replica_id == delta.device_id || library_id(&self.db)? != delta.library_id {
            return Err(LibraryError::new("同步包来自不同文献库或本机副本。"));
        }
        let blobs = self.blobs.clone();

        let transaction = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if crate::sync_devices::is_peer_paused(&transaction, &self.replica_id, &delta.device_id)? {
            return Ok(ApplyMetadataReport {
                paused: true,
                ..Default::default()
            });
        }
        // A seed backup may already contain outgoing operations from the source replica.
        let cursor: i64 = transaction.query_row(
            "SELECT max(
                coalesce((SELECT through_seq FROM metadata_inbound_cursors WHERE device_id = ?1), 0),
                coalesce((SELECT max(seq) FROM metadata_outbox WHERE device_id = ?1), 0)
             )",
            [&delta.device_id], |row| row.get(0),
        )?;
        if delta.after > cursor as u64 {
            return Err(LibraryError::new("缺少此副本的较早同步包，请按顺序重试。"));
        }
        let mut report = ApplyMetadataReport::default();
        for change in &delta.changes {
            apply_change(
                &transaction,
                &blobs,
                &delta.device_id,
                cursor,
                change,
                &mut report,
            )?;
        }
        transaction.execute(
            "INSERT INTO metadata_inbound_cursors(device_id, through_seq) VALUES (?1, ?2)
             ON CONFLICT(device_id) DO UPDATE SET through_seq = max(through_seq, excluded.through_seq)",
            params![delta.device_id, cursor.max(sql_sequence(delta.through)?)],
        )?;
        transaction.commit()?;
        Ok(report)
    }

    /// Settles a conflict. Keeping the local version, or adopting the incoming
    /// one, is published as an ordinary change whose precondition is the other
    /// version, so the peer that holds it converges on the chosen one.
    /// `use_incoming` is only offered for edits, group renames and notes, plus
    /// accepting a peer's deletion; other conflicts can only be dismissed.
    pub fn resolve_conflict(&self, operation_id: &str, use_incoming: bool) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let (subject, kind, incoming): (String, String, String) = tx
            .query_row(
                "SELECT item_uuid, kind, incoming_json FROM metadata_conflicts WHERE operation_id = ?",
                [operation_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| LibraryError::new("该冲突已处理。"))?;
        let device = &self.replica_id;
        let missing = || LibraryError::new("本机已没有这条记录，只能忽略此冲突。");
        match kind.as_str() {
            "edit" | "createItem" => {
                let incoming: Metadata = parse(&incoming)?;
                match local_item(&tx, &subject)? {
                    Some((id, current)) if current != incoming => {
                        let (from, to) = if use_incoming {
                            write_metadata(&tx, id, &incoming)?;
                            (current, incoming)
                        } else {
                            (incoming, current)
                        };
                        record_edit(&tx, device, &subject, &from, &to)?;
                    }
                    Some(_) => {}
                    None if use_incoming => return Err(missing()),
                    None => {}
                }
            }
            "deleteItem" if use_incoming => {
                if let Some((id, _)) = local_item(&tx, &subject)? {
                    crate::library::delete_item_recorded(&tx, device, id)?;
                }
            }
            "setGroup" => {
                let incoming: GroupValue = parse(&incoming)?;
                match local_group(&tx, &subject)? {
                    Some((id, current)) if current.name != incoming.name => {
                        let previous = if use_incoming {
                            let renamed = tx.execute(
                                "UPDATE OR IGNORE groups SET name = ?1 WHERE id = ?2",
                                params![incoming.name, id],
                            )?;
                            require_change(renamed, "已有同名分类，无法采用收到的名称。")?;
                            current.name
                        } else {
                            incoming.name
                        };
                        record_group_set(&tx, device, id, Some(previous))?;
                    }
                    Some(_) => {}
                    None if use_incoming => return Err(missing()),
                    None => {}
                }
            }
            "editNote" | "createAnnotation" => {
                let incoming: String = parse(&incoming)?;
                match local_note(&tx, &subject)? {
                    Some(current) if current != incoming => {
                        let (from, to) = if use_incoming {
                            tx.execute(
                                "UPDATE annotations SET note = ?1, updated_at = unixepoch() WHERE id = ?2",
                                params![incoming, subject],
                            )?;
                            (current, incoming)
                        } else {
                            (incoming, current)
                        };
                        record_note_edit(&tx, device, &subject, &from, &to)?;
                    }
                    Some(_) => {}
                    None if use_incoming => return Err(missing()),
                    None => {}
                }
            }
            _ if use_incoming => {
                return Err(LibraryError::new("这类冲突只能忽略。"));
            }
            _ => {}
        }
        tx.execute(
            "DELETE FROM metadata_conflicts WHERE operation_id = ?",
            [operation_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The UUID every replica of this library shares.
    pub fn library_uuid(&self) -> Result<String> {
        library_id(&self.db)
    }

    /// This copy's own replica ID: the device part of every packet it publishes.
    /// An account server binds its login session to this ID.
    pub fn replica_id(&self) -> &str {
        &self.replica_id
    }

    pub fn metadata_conflicts(&self) -> Result<Vec<MetadataConflict>> {
        let mut query = self.db.prepare(
            "SELECT operation_id, item_uuid, kind, local_json, incoming_json FROM metadata_conflicts
             ORDER BY created_at, operation_id",
        )?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (operation_id, item_uuid, kind, local, incoming) = row?;
            let mut conflict = MetadataConflict {
                operation_id,
                item_uuid,
                kind,
                local: None,
                incoming: None,
                attachment: None,
                group: None,
                local_group: None,
                note: None,
                local_note: None,
            };
            match conflict.kind.as_str() {
                "linkAttachment" | "unlinkAttachment" => {
                    conflict.attachment = Some(parse(&incoming)?)
                }
                "setGroup" | "deleteGroup" => {
                    conflict.group = Some(parse(&incoming)?);
                    conflict.local_group = local.as_deref().map(parse).transpose()?;
                }
                "setMembership" | "deleteAnnotation" => {}
                "createAnnotation" | "editNote" => {
                    conflict.note = Some(parse(&incoming)?);
                    conflict.local_note = local.as_deref().map(parse).transpose()?;
                }
                _ => {
                    conflict.incoming = Some(parse(&incoming)?);
                    conflict.local = local.as_deref().map(parse).transpose()?;
                }
            }
            Ok(conflict)
        })
        .collect()
    }
}

type OutboxRow = (i64, String, String, String, String, String);

fn outbox_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutboxRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

fn outbox_change(
    (sequence, operation_id, item_uuid, kind, base_sha256, value): OutboxRow,
) -> Result<SyncChange> {
    let sequence = sequence as u64;
    Ok(match kind.as_str() {
        "edit" => SyncChange::Edit(MetadataChange {
            sequence,
            operation_id,
            item_uuid,
            base_sha256,
            value: parse(&value)?,
        }),
        "createItem" => SyncChange::CreateItem(ItemCreation {
            sequence,
            operation_id,
            item_uuid,
            created: parse(&value)?,
        }),
        "linkAttachment" => SyncChange::LinkAttachment(AttachmentLink {
            sequence,
            operation_id,
            item_uuid,
            attachment: parse(&value)?,
        }),
        "deleteItem" => SyncChange::DeleteItem(ItemDeletion {
            sequence,
            operation_id,
            item_uuid,
            deleted: parse(&value)?,
        }),
        "unlinkAttachment" => SyncChange::UnlinkAttachment(AttachmentUnlink {
            sequence,
            operation_id,
            item_uuid,
            unlinked: parse(&value)?,
        }),
        "setGroup" => {
            let payload: GroupPayload = parse(&value)?;
            SyncChange::SetGroup(GroupChange {
                sequence,
                operation_id,
                group_uuid: item_uuid,
                group: payload.group,
                previous: payload.previous,
            })
        }
        "deleteGroup" => SyncChange::DeleteGroup(GroupDeletion {
            sequence,
            operation_id,
            group_uuid: item_uuid,
            removed: parse(&value)?,
        }),
        "setMembership" => {
            let payload: MembershipPayload = parse(&value)?;
            SyncChange::SetMembership(MembershipChange {
                sequence,
                operation_id,
                item_uuid,
                group_uuid: payload.group_uuid,
                member: payload.member,
            })
        }
        "createAnnotation" => SyncChange::CreateAnnotation(AnnotationCreation {
            sequence,
            operation_id,
            annotation_id: item_uuid,
            annotation: parse(&value)?,
        }),
        "editNote" => {
            let payload: NotePayload = parse(&value)?;
            SyncChange::EditNote(NoteEdit {
                sequence,
                operation_id,
                annotation_id: item_uuid,
                previous_note: payload.previous_note,
                note: payload.note,
            })
        }
        "deleteAnnotation" => SyncChange::DeleteAnnotation(AnnotationDeletion {
            sequence,
            operation_id,
            annotation_id: item_uuid,
            content_sha256: parse(&value)?,
        }),
        _ => return Err(LibraryError::new("本地发件记录类型未知。")),
    })
}

pub(crate) fn record_edit(
    db: &Connection,
    device_id: &str,
    item_uuid: &str,
    previous: &Metadata,
    next: &Metadata,
) -> Result<()> {
    db.execute(
        "INSERT INTO metadata_outbox(operation_id, device_id, item_uuid, base_sha256, value_json)
         VALUES ((SELECT value FROM new_uuid), ?1, ?2, ?3, ?4)",
        params![device_id, item_uuid, checksum(previous)?, json(next)?],
    )?;
    Ok(())
}

/// Records an item created on this replica, such as by PDF or bibliography import.
pub(crate) fn record_item_created(db: &Connection, device_id: &str, item_id: i64) -> Result<()> {
    let (item_uuid, metadata) = db.query_row(
        "SELECT uuid, title, authors, year, publication, doi, abstract_text FROM items WHERE id = ?",
        [item_id],
        |row| Ok((row.get::<_, String>(0)?, metadata_from_row(row, 1)?)),
    )?;
    if normalize_metadata(metadata.clone())? != metadata {
        return Err(LibraryError::new(
            "新文献的书目字段无法同步，请检查首尾空白。",
        ));
    }
    insert_outbox(
        db,
        device_id,
        &item_uuid,
        "createItem",
        "",
        &json(&metadata)?,
    )
}

/// Records and tombstones a local item deletion. Call before deleting the row.
pub(crate) fn record_item_deleted(db: &Connection, device_id: &str, item_id: i64) -> Result<()> {
    let (item_uuid, metadata) = db.query_row(
        "SELECT uuid, title, authors, year, publication, doi, abstract_text FROM items WHERE id = ?",
        [item_id],
        |row| Ok((row.get::<_, String>(0)?, metadata_from_row(row, 1)?)),
    )?;
    tombstone(db, &item_uuid, "item")?;
    // Metadata that never passed normalization cannot appear in a valid packet.
    let metadata = normalize_metadata(metadata)?;
    insert_outbox(
        db,
        device_id,
        &item_uuid,
        "deleteItem",
        "",
        &json(&metadata)?,
    )
}

/// Records and tombstones a local unlink. Call before deleting the row.
pub(crate) fn record_attachment_unlinked(
    db: &Connection,
    device_id: &str,
    attachment_id: i64,
) -> Result<()> {
    let (item_uuid, attachment) = attachment_ref(db, attachment_id)?;
    tombstone(db, &attachment.uuid, "attachment")?;
    insert_outbox(
        db,
        device_id,
        &item_uuid,
        "unlinkAttachment",
        "",
        &json(&attachment)?,
    )
}

/// Records a group creation (`previous` is None) or rename after the row is written.
pub(crate) fn record_group_set(
    db: &Connection,
    device_id: &str,
    group_id: i64,
    previous: Option<String>,
) -> Result<()> {
    let (uuid, group) = group_row(db, group_id)?;
    insert_outbox(
        db,
        device_id,
        &uuid,
        "setGroup",
        "",
        &json(&GroupPayload { group, previous })?,
    )
}

/// Records and tombstones a group removal. Call before deleting the row.
pub(crate) fn record_group_deleted(db: &Connection, device_id: &str, group_id: i64) -> Result<()> {
    let (uuid, group) = group_row(db, group_id)?;
    tombstone(db, &uuid, "group")?;
    insert_outbox(db, device_id, &uuid, "deleteGroup", "", &json(&group)?)
}

pub(crate) fn record_membership(
    db: &Connection,
    device_id: &str,
    item_id: i64,
    group_id: i64,
    member: bool,
) -> Result<()> {
    let item_uuid: String =
        db.query_row("SELECT uuid FROM items WHERE id = ?", [item_id], |row| {
            row.get(0)
        })?;
    let (group_uuid, _) = group_row(db, group_id)?;
    insert_outbox(
        db,
        device_id,
        &item_uuid,
        "setMembership",
        "",
        &json(&MembershipPayload { group_uuid, member })?,
    )
}

pub(crate) fn record_annotation_created(
    db: &Connection,
    device_id: &str,
    annotation_id: &str,
    value: &AnnotationValue,
) -> Result<()> {
    insert_outbox(
        db,
        device_id,
        annotation_id,
        "createAnnotation",
        "",
        &json(value)?,
    )
}

pub(crate) fn record_note_edit(
    db: &Connection,
    device_id: &str,
    annotation_id: &str,
    previous_note: &str,
    note: &str,
) -> Result<()> {
    let payload = NotePayload {
        previous_note: previous_note.to_owned(),
        note: note.to_owned(),
    };
    insert_outbox(
        db,
        device_id,
        annotation_id,
        "editNote",
        "",
        &json(&payload)?,
    )
}

pub(crate) fn record_annotation_deleted(
    db: &Connection,
    device_id: &str,
    annotation_id: &str,
    sha256: &str,
) -> Result<()> {
    tombstone(db, annotation_id, "annotation")?;
    insert_outbox(
        db,
        device_id,
        annotation_id,
        "deleteAnnotation",
        "",
        &json(&sha256)?,
    )
}

fn group_row(db: &Connection, group_id: i64) -> Result<(String, GroupValue)> {
    Ok(db.query_row(
        "SELECT uuid, kind, name FROM groups WHERE id = ?",
        [group_id],
        |row| {
            Ok((
                row.get(0)?,
                GroupValue {
                    kind: row.get(1)?,
                    name: row.get(2)?,
                },
            ))
        },
    )?)
}

fn tombstone(db: &Connection, uuid: &str, kind: &str) -> Result<()> {
    db.execute(
        "INSERT INTO sync_tombstones(uuid, kind) VALUES (?1, ?2) ON CONFLICT(uuid) DO NOTHING",
        params![uuid, kind],
    )?;
    Ok(())
}

fn tombstoned(db: &Connection, uuid: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sync_tombstones WHERE uuid = ?)",
        [uuid],
        |row| row.get(0),
    )?)
}

/// Records a new item-to-content relationship created on this replica.
pub(crate) fn record_attachment_linked(
    db: &Connection,
    device_id: &str,
    attachment_id: i64,
) -> Result<()> {
    let (item_uuid, attachment) = attachment_ref(db, attachment_id)?;
    insert_outbox(
        db,
        device_id,
        &item_uuid,
        "linkAttachment",
        "",
        &json(&attachment)?,
    )
}

fn attachment_ref(db: &Connection, attachment_id: i64) -> Result<(String, AttachmentRef)> {
    Ok(db.query_row(
        "SELECT i.uuid, a.uuid, a.sha256, a.byte_size, a.filename
         FROM attachments a JOIN items i ON i.id = a.item_id WHERE a.id = ?",
        [attachment_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                AttachmentRef {
                    uuid: row.get(1)?,
                    sha256: row.get(2)?,
                    byte_size: row.get::<_, i64>(3)? as u64,
                    filename: sync_filename(&row.get::<_, String>(4)?),
                },
            ))
        },
    )?)
}

fn insert_outbox(
    db: &Connection,
    device_id: &str,
    item_uuid: &str,
    kind: &str,
    base_sha256: &str,
    value: &str,
) -> Result<()> {
    db.execute(
        "INSERT INTO metadata_outbox(operation_id, device_id, item_uuid, kind, base_sha256, value_json)
         VALUES ((SELECT value FROM new_uuid), ?1, ?2, ?3, ?4, ?5)",
        params![device_id, item_uuid, kind, base_sha256, value],
    )?;
    Ok(())
}

fn apply_change(
    db: &Connection,
    blobs: &Path,
    device_id: &str,
    cursor: i64,
    change: &SyncChange,
    report: &mut ApplyMetadataReport,
) -> Result<()> {
    let sequence = sql_sequence(change.sequence())?;
    let digest = checksum(change)?;
    let seen: Option<(String, String)> = db
        .query_row(
            "SELECT device_id, change_sha256 FROM metadata_received WHERE operation_id = ?",
            [change.operation_id()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((previous_device, previous_digest)) = seen {
        if previous_device != device_id || previous_digest != digest {
            return Err(LibraryError::new("已接收操作标识被重复用于其他内容。"));
        }
        report.duplicates += 1;
        return Ok(());
    }
    if sequence <= cursor {
        // A seed backup already holds the source replica's earlier outbox.
        let seeded = db
            .query_row(
                "SELECT seq, operation_id, item_uuid, kind, base_sha256, value_json
                 FROM metadata_outbox WHERE device_id = ?1 AND seq = ?2 AND operation_id = ?3",
                params![device_id, sequence, change.operation_id()],
                outbox_row,
            )
            .optional()?;
        if let Some(row) = seeded {
            if outbox_change(row)? == *change {
                report.duplicates += 1;
                return Ok(());
            }
        }
        return Err(LibraryError::new("同步游标和历史操作记录不一致。"));
    }

    db.execute(
        "INSERT INTO metadata_received(operation_id, device_id, seq, change_sha256) VALUES (?1, ?2, ?3, ?4)",
        params![change.operation_id(), device_id, sequence, digest],
    )?;
    let conflict = match change {
        SyncChange::Edit(change) => apply_edit(db, change)?,
        SyncChange::CreateItem(change) => apply_creation(db, change)?,
        SyncChange::LinkAttachment(change) => apply_link(db, blobs, change)?,
        SyncChange::DeleteItem(change) => apply_deletion(db, change)?,
        SyncChange::UnlinkAttachment(change) => apply_unlink(db, change)?,
        SyncChange::SetGroup(change) => apply_group(db, change)?,
        SyncChange::DeleteGroup(change) => apply_group_deletion(db, change)?,
        SyncChange::SetMembership(change) => apply_membership(db, change)?,
        SyncChange::CreateAnnotation(change) => apply_annotation(db, change)?,
        SyncChange::EditNote(change) => apply_note(db, change)?,
        SyncChange::DeleteAnnotation(change) => {
            tombstone(db, &change.annotation_id, "annotation")?;
            db.execute(
                "DELETE FROM annotations WHERE id = ?1 AND sha256 = ?2",
                params![change.annotation_id, change.content_sha256],
            )?;
            None
        }
    };
    let Some((local, incoming)) = conflict else {
        // A later change from the same replica applied cleanly against this
        // replica's state, so that replica's earlier conflicting version of
        // the same object is settled (for example by its conflict decision).
        let family: &[&str] = match change.kind() {
            "edit" => &["edit", "createItem"],
            "setGroup" => &["setGroup"],
            "editNote" => &["editNote", "createAnnotation"],
            _ => &[],
        };
        for kind in family {
            let cleared = db.execute(
                "DELETE FROM metadata_conflicts WHERE item_uuid = ?1 AND kind = ?2
                 AND operation_id IN (SELECT operation_id FROM metadata_received WHERE device_id = ?3)",
                params![change.subject(), kind, device_id],
            )?;
            report.cleared += cleared;
        }
        report.applied += 1;
        return Ok(());
    };
    db.execute(
        "INSERT INTO metadata_conflicts(operation_id, item_uuid, kind, local_json, incoming_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            change.operation_id(),
            change.subject(),
            change.kind(),
            local,
            incoming
        ],
    )?;
    report.conflicts += 1;
    Ok(())
}

/// The local and incoming JSON values of an operation that was not applied.
type Conflict = Option<(Option<String>, String)>;

fn local_item(db: &Connection, item_uuid: &str) -> Result<Option<(i64, Metadata)>> {
    Ok(db
        .query_row(
            "SELECT id, title, authors, year, publication, doi, abstract_text FROM items WHERE uuid = ?",
            [item_uuid],
            |row| Ok((row.get::<_, i64>(0)?, metadata_from_row(row, 1)?)),
        )
        .optional()?)
}

fn apply_edit(db: &Connection, change: &MetadataChange) -> Result<Conflict> {
    let local = match local_item(db, &change.item_uuid)? {
        Some((id, state)) if checksum(&state)? == change.base_sha256 => {
            write_metadata(db, id, &change.value)?;
            return Ok(None);
        }
        Some((_, state)) if state == change.value => return Ok(None),
        Some((_, state)) => Some(json(&state)?),
        None => None,
    };
    Ok(Some((local, json(&change.value)?)))
}

fn apply_creation(db: &Connection, change: &ItemCreation) -> Result<Conflict> {
    if tombstoned(db, &change.item_uuid)? {
        return Ok(None);
    }
    let value = &change.created;
    match local_item(db, &change.item_uuid)? {
        Some((_, state)) if state == *value => Ok(None),
        Some((_, state)) => Ok(Some((Some(json(&state)?), json(value)?))),
        None => {
            db.execute(
                "INSERT INTO items(uuid, title, authors, year, publication, doi, abstract_text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    change.item_uuid,
                    value.title,
                    value.authors,
                    value.year,
                    value.publication,
                    value.doi,
                    value.abstract_text
                ],
            )?;
            Ok(None)
        }
    }
}

fn apply_link(db: &Connection, blobs: &Path, change: &AttachmentLink) -> Result<Conflict> {
    let incoming = &change.attachment;
    if tombstoned(db, &change.item_uuid)? || tombstoned(db, &incoming.uuid)? {
        return Ok(None);
    }
    let conflict = || Ok(Some((None, json(incoming)?)));
    let Some((item_id, _)) = local_item(db, &change.item_uuid)? else {
        return conflict();
    };
    let by_uuid: Option<(i64, String)> = db
        .query_row(
            "SELECT item_id, sha256 FROM attachments WHERE uuid = ?",
            [&incoming.uuid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((linked_item, sha256)) = by_uuid {
        return if linked_item == item_id && sha256 == incoming.sha256 {
            Ok(None)
        } else {
            conflict()
        };
    }
    // Both replicas may have attached identical bytes to the same synced item.
    let by_content: Option<i64> = db
        .query_row(
            "SELECT item_id FROM attachments WHERE sha256 = ?",
            [&incoming.sha256],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(linked_item) = by_content {
        return if linked_item == item_id {
            Ok(None)
        } else {
            conflict()
        };
    }
    let present = local_blob_ready(blobs, &incoming.sha256, incoming.byte_size)?;
    db.execute(
        "INSERT INTO attachments(uuid, item_id, sha256, filename, byte_size, present)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            incoming.uuid,
            item_id,
            incoming.sha256,
            incoming.filename,
            incoming.byte_size as i64,
            present
        ],
    )?;
    Ok(None)
}

fn apply_deletion(db: &Connection, change: &ItemDeletion) -> Result<Conflict> {
    tombstone(db, &change.item_uuid, "item")?;
    match local_item(db, &change.item_uuid)? {
        None => Ok(None),
        Some((id, state))
            if normalize_metadata(state.clone()).ok().as_ref() == Some(&change.deleted) =>
        {
            for (uuid,) in attachment_uuids(db, id)? {
                tombstone(db, &uuid, "attachment")?;
            }
            db.execute("DELETE FROM items WHERE id = ?", [id])?;
            Ok(None)
        }
        // A concurrent local edit keeps the item; the deletion is shown as a conflict.
        Some((_, state)) => Ok(Some((Some(json(&state)?), json(&change.deleted)?))),
    }
}

fn attachment_uuids(db: &Connection, item_id: i64) -> Result<Vec<(String,)>> {
    let mut query = db.prepare("SELECT uuid FROM attachments WHERE item_id = ?")?;
    let rows = query.query_map([item_id], |row| Ok((row.get(0)?,)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn apply_unlink(db: &Connection, change: &AttachmentUnlink) -> Result<Conflict> {
    let unlinked = &change.unlinked;
    tombstone(db, &unlinked.uuid, "attachment")?;
    // A replica may hold the same bytes under its own link to the same item.
    db.execute(
        "DELETE FROM attachments WHERE uuid = ?1 OR (sha256 = ?2 AND item_id =
           (SELECT id FROM items WHERE uuid = ?3))",
        params![unlinked.uuid, unlinked.sha256, change.item_uuid],
    )?;
    Ok(None)
}

/// Resolves a group UUID, including UUIDs merged into a same-named local group.
fn local_group(db: &Connection, uuid: &str) -> Result<Option<(i64, GroupValue)>> {
    Ok(db
        .query_row(
            "SELECT id, kind, name FROM groups WHERE uuid = ?1
             UNION ALL SELECT g.id, g.kind, g.name FROM sync_group_aliases a
               JOIN groups g ON g.id = a.group_id WHERE a.uuid = ?1
             LIMIT 1",
            [uuid],
            |row| {
                Ok((
                    row.get(0)?,
                    GroupValue {
                        kind: row.get(1)?,
                        name: row.get(2)?,
                    },
                ))
            },
        )
        .optional()?)
}

fn apply_group(db: &Connection, change: &GroupChange) -> Result<Conflict> {
    if tombstoned(db, &change.group_uuid)? {
        return Ok(None);
    }
    let incoming = &change.group;
    match local_group(db, &change.group_uuid)? {
        None => {
            let same_name: Option<i64> = db
                .query_row(
                    "SELECT id FROM groups WHERE kind = ?1 AND name = ?2",
                    params![incoming.kind, incoming.name],
                    |row| row.get(0),
                )
                .optional()?;
            match same_name {
                Some(id) => db.execute(
                    "INSERT INTO sync_group_aliases(uuid, group_id) VALUES (?1, ?2)",
                    params![change.group_uuid, id],
                )?,
                None => db.execute(
                    "INSERT INTO groups(uuid, kind, name) VALUES (?1, ?2, ?3)",
                    params![change.group_uuid, incoming.kind, incoming.name],
                )?,
            };
            Ok(None)
        }
        Some((_, local)) if local.name == incoming.name => Ok(None),
        Some((id, local)) if change.previous.as_deref() == Some(local.name.as_str()) => {
            let renamed = db.execute(
                "UPDATE OR IGNORE groups SET name = ?1 WHERE id = ?2",
                params![incoming.name, id],
            )?;
            if renamed == 1 {
                Ok(None)
            } else {
                Ok(Some((Some(json(&local)?), json(incoming)?)))
            }
        }
        Some((_, local)) => Ok(Some((Some(json(&local)?), json(incoming)?))),
    }
}

fn apply_group_deletion(db: &Connection, change: &GroupDeletion) -> Result<Conflict> {
    tombstone(db, &change.group_uuid, "group")?;
    if let Some((id, _)) = local_group(db, &change.group_uuid)? {
        db.execute("DELETE FROM groups WHERE id = ?", [id])?;
    }
    Ok(None)
}

fn apply_membership(db: &Connection, change: &MembershipChange) -> Result<Conflict> {
    if tombstoned(db, &change.item_uuid)? || tombstoned(db, &change.group_uuid)? {
        return Ok(None);
    }
    let item = local_item(db, &change.item_uuid)?;
    let group = local_group(db, &change.group_uuid)?;
    let (Some((item_id, _)), Some((group_id, _))) = (item, group) else {
        let payload = MembershipPayload {
            group_uuid: change.group_uuid.clone(),
            member: change.member,
        };
        return Ok(Some((None, json(&payload)?)));
    };
    if change.member {
        db.execute(
            "INSERT INTO item_groups(item_id, group_id) VALUES (?1, ?2)
             ON CONFLICT(item_id, group_id) DO NOTHING",
            params![item_id, group_id],
        )?;
    } else {
        db.execute(
            "DELETE FROM item_groups WHERE item_id = ?1 AND group_id = ?2",
            params![item_id, group_id],
        )?;
    }
    Ok(None)
}

fn local_note(db: &Connection, annotation_id: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT note FROM annotations WHERE id = ?",
            [annotation_id],
            |row| row.get(0),
        )
        .optional()?)
}

fn apply_annotation(db: &Connection, change: &AnnotationCreation) -> Result<Conflict> {
    if tombstoned(db, &change.annotation_id)? {
        return Ok(None);
    }
    let value = &change.annotation;
    if let Some(note) = local_note(db, &change.annotation_id)? {
        return if note == value.note {
            Ok(None)
        } else {
            Ok(Some((Some(json(&note)?), json(&value.note)?)))
        };
    }
    db.execute(
        "INSERT INTO annotations(id, sha256, page, text, note) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            change.annotation_id,
            value.sha256,
            value.page,
            value.text,
            value.note
        ],
    )?;
    let mut quad = db.prepare(
        "INSERT INTO annotation_quads(annotation_id,ordinal,x1,y1,x2,y2,x3,y3,x4,y4)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
    )?;
    for (index, [x1, y1, x2, y2, x3, y3, x4, y4]) in value.quads.iter().enumerate() {
        quad.execute(params![
            change.annotation_id,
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
    Ok(None)
}

fn apply_note(db: &Connection, change: &NoteEdit) -> Result<Conflict> {
    if tombstoned(db, &change.annotation_id)? {
        return Ok(None);
    }
    match local_note(db, &change.annotation_id)? {
        Some(note) if note == change.note => Ok(None),
        Some(note) if note == change.previous_note => {
            db.execute(
                "UPDATE annotations SET note = ?1, updated_at = unixepoch() WHERE id = ?2",
                params![change.note, change.annotation_id],
            )?;
            Ok(None)
        }
        local => Ok(Some((
            local.map(|note| json(&note)).transpose()?,
            json(&change.note)?,
        ))),
    }
}

/// A content object published by this library was hashed before it was stored.
pub(crate) fn local_blob_ready(blobs: &Path, sha256: &str, size: u64) -> Result<bool> {
    match fs::symlink_metadata(blobs.join(format!("{sha256}.pdf"))) {
        Ok(stored) if stored.is_file() && stored.len() == size => Ok(true),
        Ok(_) => Err(LibraryError::new(
            "库中的同名附件可能已损坏，请先备份并检查。",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn validate(packet: &MetadataPacket) -> Result<()> {
    let delta = &packet.payload;
    let edit_only = match delta.version {
        EDIT_ONLY_VERSION => true,
        PROTOCOL_VERSION => false,
        _ => {
            return Err(LibraryError::new(
                "同步包版本不受支持，请升级 ScholarFlow。",
            ))
        }
    };
    if delta.changes.len() > MAX_CHANGES
        || !valid_id(&delta.library_id)
        || !valid_id(&delta.device_id)
        || delta.through
            != delta
                .changes
                .last()
                .map_or(delta.after, SyncChange::sequence)
    {
        return Err(LibraryError::new("同步包格式、标识或游标无效。"));
    }
    sql_sequence(delta.through)?;
    let mut previous = delta.after;
    let mut ids = HashSet::new();
    for change in &delta.changes {
        let valid_body = match change {
            SyncChange::Edit(change) => {
                valid_digest(&change.base_sha256) && normalized(&change.value)?
            }
            SyncChange::CreateItem(change) => !edit_only && normalized(&change.created)?,
            SyncChange::LinkAttachment(change) => {
                !edit_only && valid_attachment(&change.attachment)
            }
            SyncChange::DeleteItem(change) => !edit_only && normalized(&change.deleted)?,
            SyncChange::UnlinkAttachment(change) => {
                !edit_only && valid_attachment(&change.unlinked)
            }
            SyncChange::SetGroup(change) => {
                !edit_only
                    && valid_group(&change.group)
                    && change.previous.as_deref().is_none_or(valid_group_name)
            }
            SyncChange::DeleteGroup(change) => !edit_only && valid_group(&change.removed),
            SyncChange::SetMembership(change) => !edit_only && valid_id(&change.group_uuid),
            SyncChange::CreateAnnotation(change) => {
                !edit_only && valid_annotation(&change.annotation)
            }
            SyncChange::EditNote(change) => {
                !edit_only && valid_note(&change.note) && valid_note(&change.previous_note)
            }
            SyncChange::DeleteAnnotation(change) => {
                !edit_only && valid_digest(&change.content_sha256)
            }
        };
        if change.sequence() <= previous
            || !ids.insert(change.operation_id())
            || !valid_id(change.operation_id())
            || !valid_id(change.subject())
            || !valid_body
        {
            return Err(LibraryError::new("同步包含无效、重复或顺序错误的操作。"));
        }
        previous = change.sequence();
    }
    if checksum(delta)? != packet.sha256 {
        return Err(LibraryError::new("同步包完整性校验失败。"));
    }
    Ok(())
}

fn valid_note(note: &str) -> bool {
    note.trim() == note && note.chars().count() <= crate::reader::MAX_NOTE_CHARS
}

fn valid_annotation(value: &AnnotationValue) -> bool {
    valid_digest(&value.sha256)
        && (1..=crate::reader::MAX_PAGE).contains(&value.page)
        && !value.text.is_empty()
        && valid_note(&value.text)
        && valid_note(&value.note)
        && (1..=crate::reader::MAX_QUADS).contains(&value.quads.len())
        && value.quads.iter().all(crate::reader::valid_quad)
}

fn valid_group(group: &GroupValue) -> bool {
    matches!(group.kind.as_str(), "collection" | "tag") && valid_group_name(&group.name)
}

fn valid_group_name(name: &str) -> bool {
    name.trim() == name && (1..=80).contains(&name.chars().count())
}

fn normalized(value: &Metadata) -> Result<bool> {
    Ok(normalize_metadata(value.clone())? == *value)
}

fn valid_attachment(attachment: &AttachmentRef) -> bool {
    valid_id(&attachment.uuid)
        && valid_digest(&attachment.sha256)
        && (5..=MAX_PDF_BYTES).contains(&attachment.byte_size)
        && sync_filename(&attachment.filename) == attachment.filename
}

/// Filenames are display labels only; content is always addressed by hash.
fn sync_filename(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .filter(|character| !character.is_control() && !matches!(character, '/' | '\\'))
        .take(MAX_FILENAME_CHARS)
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        "附件.pdf".to_owned()
    } else {
        clean.to_owned()
    }
}

pub(crate) fn open_replica_id(root: &Path, db: &Connection) -> Result<String> {
    let directory = ReadDirectory::open(&root.canonicalize()?)?;
    match directory.file(REPLICA_FILE) {
        Ok(file) => return read_id(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    let id: String = db.query_row("SELECT value FROM new_uuid", [], |row| row.get(0))?;
    let mut draft = tempfile::NamedTempFile::new_in(root)?;
    writeln!(draft, "{id}")?;
    draft.as_file().sync_all()?;
    match draft.persist_noclobber(root.join(REPLICA_FILE)) {
        Ok(_) => {
            crate::backup::sync_directory(root)?;
            Ok(id)
        }
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            read_id(directory.file(REPLICA_FILE)?)
        }
        Err(error) => Err(error.error.into()),
    }
}

fn read_id(file: std::fs::File) -> Result<String> {
    let mut value = String::new();
    file.take(64).read_to_string(&mut value)?;
    let id = value.trim();
    if !valid_id(id) {
        return Err(LibraryError::new("本地同步副本标识无法读取。"));
    }
    Ok(id.to_owned())
}

pub(crate) fn library_id(db: &Connection) -> Result<String> {
    Ok(db.query_row(
        "SELECT library_id FROM metadata_sync_identity WHERE singleton = 1",
        [],
        |row| row.get(0),
    )?)
}

fn checksum(data: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(json(data)?.as_bytes())))
}

fn json(data: &impl Serialize) -> Result<String> {
    serde_json::to_string(data)
        .map_err(|error| LibraryError::new(format!("无法序列化同步内容：{error}")))
}

fn parse<T: DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value)
        .map_err(|error| LibraryError::new(format!("无法读取同步内容：{error}")))
}

fn sql_sequence(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| LibraryError::new("同步游标超出支持范围。"))
}

pub(crate) fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(is_lower_hex)
}

pub(crate) fn valid_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                is_lower_hex(byte)
            }
        })
}

fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}
