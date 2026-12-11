use crate::{
    attachments::{PendingAttachment, MAX_PDF_BYTES},
    library::{Library, LibraryError, Result},
    local_files::ReadDirectory,
    metadata_sync::{
        library_id, valid_id, validate, ApplyMetadataReport, AttachmentRef, MetadataDelta,
        MetadataPacket, SyncChange,
    },
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[cfg(feature = "remote-sync")]
mod remote;
#[cfg(feature = "remote-sync")]
pub use remote::RemoteMetadataTransport;

/// Client for the self-hosted account server (docs/api/account-sync-v1.md).
#[cfg(feature = "account-sync")]
pub mod account;

const MAX_PACKET_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PUBLISH_BATCHES: usize = 8;
const MAX_DOWNLOADS_PER_EXCHANGE: usize = 16;

pub trait MetadataTransport {
    fn list(&self, prefix: &str) -> io::Result<Vec<String>>;
    fn read(&self, key: &str) -> io::Result<Vec<u8>>;
    /// Returns false if an object with this key already exists.
    fn create(&mut self, key: &str, data: &[u8]) -> io::Result<bool>;
    /// Stores a content object of exactly `length` bytes without replacing an
    /// existing one. Returns false if the key already exists.
    fn create_blob(&mut self, key: &str, source: &mut dyn Read, length: u64) -> io::Result<bool>;
    /// Streams at most `limit` bytes of a content object into `sink`. An object
    /// longer than `limit` is an error. Returns the number of bytes written.
    fn read_blob(&self, key: &str, sink: &mut dyn Write, limit: u64) -> io::Result<u64>;
}

pub struct DirectoryTransport {
    path: PathBuf,
    reader: ReadDirectory,
}

impl DirectoryTransport {
    pub fn open(path: &Path) -> io::Result<Self> {
        let path = path.canonicalize()?;
        let reader = ReadDirectory::open(&path)?;
        Ok(Self { path, reader })
    }
}

impl MetadataTransport for DirectoryTransport {
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        validate_key(prefix)?;
        let mut keys = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            let name = entry?.file_name();
            if let Some(key) = name
                .to_str()
                .filter(|key| key.starts_with(prefix) && key.ends_with(".json"))
            {
                keys.push(key.to_owned());
            }
        }
        Ok(keys)
    }

    fn read(&self, key: &str) -> io::Result<Vec<u8>> {
        validate_key(key)?;
        let mut data = Vec::new();
        self.reader
            .file(key)?
            .take(MAX_PACKET_BYTES + 1)
            .read_to_end(&mut data)?;
        validate_size(data.len())?;
        Ok(data)
    }

    fn create(&mut self, key: &str, data: &[u8]) -> io::Result<bool> {
        validate_key(key)?;
        validate_size(data.len())?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.path)?;
        temporary.write_all(data)?;
        temporary.as_file().sync_all()?;
        match temporary.persist_noclobber(self.path.join(key)) {
            Ok(_) => {
                #[cfg(unix)]
                fs::File::open(&self.path)?.sync_all()?;
                Ok(true)
            }
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                #[cfg(unix)]
                fs::File::open(&self.path)?.sync_all()?;
                Ok(false)
            }
            Err(error) => Err(error.error),
        }
    }

    fn create_blob(&mut self, key: &str, source: &mut dyn Read, length: u64) -> io::Result<bool> {
        validate_key(key)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.path)?;
        let copied = io::copy(&mut source.take(length + 1), &mut temporary)?;
        if copied != length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "附件长度与记录不一致",
            ));
        }
        temporary.as_file().sync_all()?;
        let created = match temporary.persist_noclobber(self.path.join(key)) {
            Ok(_) => true,
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => false,
            Err(error) => return Err(error.error),
        };
        #[cfg(unix)]
        fs::File::open(&self.path)?.sync_all()?;
        Ok(created)
    }

    fn read_blob(&self, key: &str, sink: &mut dyn Write, limit: u64) -> io::Result<u64> {
        validate_key(key)?;
        copy_limited(&mut self.reader.file(key)?, sink, limit)
    }
}

/// Copies a stream that must not exceed `limit` bytes.
pub(crate) fn copy_limited(
    source: &mut dyn Read,
    sink: &mut dyn Write,
    limit: u64,
) -> io::Result<u64> {
    let copied = io::copy(&mut source.take(limit + 1), sink)?;
    if copied > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "附件对象超过记录的大小",
        ));
    }
    Ok(copied)
}

#[derive(Debug)]
pub struct PublishedMetadata {
    pub through: u64,
    pub packets: usize,
    pub created: bool,
    pub uploaded: usize,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataExchangeReport {
    pub paused_devices: usize,
    pub published: usize,
    pub applied: usize,
    pub conflicts: usize,
    pub has_more: bool,
    pub uploaded: usize,
    pub downloaded: usize,
    pub pending_attachments: usize,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentDownloadReport {
    pub downloaded: usize,
    /// References whose content object is not in the transport yet.
    pub unavailable: usize,
    pub pending: usize,
}

pub fn exchange_metadata(
    library: &mut Library,
    transport: &mut impl MetadataTransport,
) -> Result<MetadataExchangeReport> {
    let library_id = library_id(&library.db)?;
    let library_prefix = format!("metadata-{library_id}-");
    let mut peers = BTreeSet::new();
    let mut own_keys = Vec::new();
    for name in transport.list(&library_prefix)? {
        let Some(suffix) = name.strip_prefix(&library_prefix) else {
            return Err(LibraryError::new("传输目录返回了其他文献库的同步对象。"));
        };
        let Some(device) = suffix.get(..36).filter(|id| valid_id(id)) else {
            continue;
        };
        if suffix.as_bytes().get(36) != Some(&b'-') {
            continue;
        }
        if device == library.replica_id {
            own_keys.push(name);
        } else {
            peers.insert(device.to_owned());
        }
    }

    let mut cursor = published_cursor(library, transport, &library_id, own_keys)?;
    let mut report = MetadataExchangeReport::default();
    for _ in 0..MAX_PUBLISH_BATCHES {
        let published = publish_metadata(library, transport, cursor)?;
        if published.packets == 0 {
            break;
        }
        report.published += usize::from(published.created);
        report.uploaded += published.uploaded;
        cursor = published.through;
    }
    report.has_more = !library
        .export_metadata_changes(cursor)?
        .payload
        .changes
        .is_empty();
    for peer in peers {
        let received = receive_metadata(library, transport, &peer)?;
        report.paused_devices += usize::from(received.paused);
        report.applied += received.applied;
        report.conflicts += received.conflicts;
    }
    let downloads = download_attachments(library, transport, MAX_DOWNLOADS_PER_EXCHANGE)?;
    report.downloaded = downloads.downloaded;
    report.pending_attachments = downloads.pending;
    Ok(report)
}

fn published_cursor(
    library: &Library,
    transport: &impl MetadataTransport,
    library_id: &str,
    mut keys: Vec<String>,
) -> Result<u64> {
    keys.sort_unstable();
    keys.dedup();
    let mut cursor = 0;
    for name in keys {
        let packet = read_packet(transport, &name, library_id, &library.replica_id)?;
        validate(&packet)?;
        let delta = packet.payload;
        if delta.after > cursor || delta.changes.is_empty() {
            return Err(LibraryError::new("传输目录中的本机发件记录不完整。"));
        }
        // A successful publish can predate later edits in the same page.
        let local = library.export_metadata_changes(delta.after)?.payload;
        if !local.changes.starts_with(&delta.changes) {
            return Err(LibraryError::new("传输目录中的本机发件与本地记录不一致。"));
        }
        cursor = cursor.max(delta.through);
    }
    Ok(cursor)
}

pub fn publish_metadata(
    library: &Library,
    transport: &mut impl MetadataTransport,
    after: u64,
) -> Result<PublishedMetadata> {
    let packet = library.export_metadata_changes(after)?;
    let through = packet.payload.through;
    if packet.payload.changes.is_empty() {
        return Ok(PublishedMetadata {
            through,
            packets: 0,
            created: false,
            uploaded: 0,
        });
    }
    let name = key(&packet.payload);
    let data = serde_json::to_vec(&packet)
        .map_err(|error| LibraryError::new(format!("无法编码同步包：{error}")))?;
    validate_size(data.len())?;

    // Content objects go first, so a published reference is always downloadable.
    let mut uploaded = 0;
    for change in &packet.payload.changes {
        if let SyncChange::LinkAttachment(link) = change {
            uploaded += usize::from(upload_attachment(
                library,
                transport,
                &packet.payload.library_id,
                &link.attachment,
            )?);
        }
    }

    let created = transport.create(&name, &data)?;
    if !created && transport.read(&name)? != data {
        return Err(LibraryError::new("传输目录中已有同名但内容不同的同步包。"));
    }
    Ok(PublishedMetadata {
        through,
        packets: 1,
        created,
        uploaded,
    })
}

fn upload_attachment(
    library: &Library,
    transport: &mut impl MetadataTransport,
    library_id: &str,
    attachment: &AttachmentRef,
) -> Result<bool> {
    let key = blob_key(library_id, &attachment.sha256);
    let mut file = library.open_blob(&attachment.sha256, attachment.byte_size)?;
    if transport.create_blob(&key, &mut file, attachment.byte_size)? {
        return Ok(true);
    }
    // Retried uploads and identical imports share one object; verify it anyway.
    let mut sink = HashingSink::new(io::sink());
    let length = transport.read_blob(&key, &mut sink, attachment.byte_size)?;
    if length != attachment.byte_size || sink.finish() != attachment.sha256 {
        return Err(LibraryError::new(
            "同步存储中已有同名附件对象，但内容校验失败。",
        ));
    }
    Ok(false)
}

/// Downloads up to `limit` pending content objects, verifying each against
/// its recorded SHA-256 and size before it becomes visible to the library.
pub fn download_attachments(
    library: &Library,
    transport: &impl MetadataTransport,
    limit: usize,
) -> Result<AttachmentDownloadReport> {
    let library_id = library_id(&library.db)?;
    let mut report = AttachmentDownloadReport::default();
    let mut seen = BTreeSet::new();
    for pending in library.pending_attachments()? {
        if report.downloaded + report.unavailable >= limit {
            break;
        }
        if !seen.insert(pending.sha256.clone()) {
            continue;
        }
        if download_one(library, transport, &library_id, &pending)? {
            report.downloaded += 1;
        } else {
            report.unavailable += 1;
        }
    }
    report.pending = library.pending_attachments()?.len();
    Ok(report)
}

/// Downloads one attachment on demand. Returns false if the transport does
/// not hold its content object yet.
pub fn download_attachment(
    library: &Library,
    transport: &impl MetadataTransport,
    attachment_id: i64,
) -> Result<bool> {
    let Some(pending) = library.pending_attachment(attachment_id)? else {
        return Ok(true);
    };
    download_one(library, transport, &library_id(&library.db)?, &pending)
}

fn download_one(
    library: &Library,
    transport: &impl MetadataTransport,
    library_id: &str,
    pending: &PendingAttachment,
) -> Result<bool> {
    if pending.byte_size > MAX_PDF_BYTES {
        return Err(LibraryError::new("附件超过 100 MiB 的同步上限。"));
    }
    let key = blob_key(library_id, &pending.sha256);
    let mut draft = library.blob_draft()?;
    let mut sink = HashingSink::new(draft.as_file_mut());
    match transport.read_blob(&key, &mut sink, pending.byte_size) {
        Ok(length) if length == pending.byte_size => {}
        Ok(_) => return Err(LibraryError::new("下载的附件长度与记录不一致，已丢弃。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            return Err(LibraryError::new("下载的附件超过记录的大小，已丢弃。"));
        }
        Err(error) => return Err(error.into()),
    }
    if sink.finish() != pending.sha256 {
        // Dropping the draft removes the unverified bytes.
        return Err(LibraryError::new("下载的附件 SHA-256 校验失败，已丢弃。"));
    }
    library.install_blob(draft, &pending.sha256, pending.byte_size)?;
    Ok(true)
}

struct HashingSink<W> {
    inner: W,
    digest: Sha256,
}

impl<W: Write> HashingSink<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            digest: Sha256::new(),
        }
    }

    fn finish(self) -> String {
        format!("{:x}", self.digest.finalize())
    }
}

impl<W: Write> Write for HashingSink<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(data)?;
        self.digest.update(&data[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn blob_key(library_id: &str, sha256: &str) -> String {
    format!("attachment-{library_id}-{sha256}.pdf")
}

pub fn receive_metadata(
    library: &mut Library,
    transport: &impl MetadataTransport,
    device: &str,
) -> Result<ApplyMetadataReport> {
    if !valid_id(device) || device == library.replica_id {
        return Err(LibraryError::new("发送副本标识无效。"));
    }
    if crate::sync_devices::is_peer_paused(&library.db, &library.replica_id, device)? {
        return Ok(ApplyMetadataReport {
            paused: true,
            ..Default::default()
        });
    }
    let library_id = library_id(&library.db)?;
    let prefix = prefix(&library_id, device);
    let mut keys = transport.list(&prefix)?;
    keys.sort_unstable();
    keys.dedup();

    let mut total = ApplyMetadataReport::default();
    for name in keys {
        if !name.starts_with(&prefix) {
            return Err(LibraryError::new("传输目录返回了其他副本的同步对象。"));
        }
        let packet = read_packet(transport, &name, &library_id, device)?;
        let report = library.apply_metadata_changes(&packet)?;
        if report.paused {
            total.paused = true;
            break;
        }
        total.applied += report.applied;
        total.conflicts += report.conflicts;
        total.duplicates += report.duplicates;
        total.cleared += report.cleared;
    }
    // Report what is left to decide, not conflicts settled within this peer's packets.
    total.conflicts = total.conflicts.saturating_sub(total.cleared);
    Ok(total)
}

fn read_packet(
    transport: &impl MetadataTransport,
    name: &str,
    library_id: &str,
    device: &str,
) -> Result<MetadataPacket> {
    let data = transport.read(name)?;
    validate_size(data.len())?;
    let packet: MetadataPacket = serde_json::from_slice(&data)
        .map_err(|error| LibraryError::new(format!("无法读取同步包：{error}")))?;
    if packet.payload.library_id != library_id
        || packet.payload.device_id != device
        || key(&packet.payload) != name
    {
        return Err(LibraryError::new("同步包名称与标识不一致。"));
    }
    Ok(packet)
}

fn prefix(library: &str, device: &str) -> String {
    format!("metadata-{library}-{device}-")
}

fn key(delta: &MetadataDelta) -> String {
    format!(
        "{}{:020}-{:020}.json",
        prefix(&delta.library_id, &delta.device_id),
        delta.after,
        delta.through
    )
}

fn validate_key(key: &str) -> io::Result<()> {
    if key.len() <= 160
        && (key.starts_with("metadata-") || key.starts_with("attachment-"))
        && key.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'.'
        })
        && !key.contains("..")
    {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "同步对象名称无效",
    ))
}

fn validate_size(length: usize) -> io::Result<()> {
    if length as u64 <= MAX_PACKET_BYTES {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "同步包超过大小限制",
    ))
}
