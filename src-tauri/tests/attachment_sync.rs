use scholarflow::{
    backup::restore_backup,
    metadata_sync::SyncChange,
    metadata_transport::{
        download_attachment, download_attachments, exchange_metadata, receive_metadata,
        DirectoryTransport, MetadataTransport,
    },
    Library, Metadata,
};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{tempdir, TempDir};

const PDF: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");

struct Replicas {
    _temp: TempDir,
    root: PathBuf,
    a: Library,
    b: Library,
    b_root: PathBuf,
    relay: PathBuf,
}

/// Two replicas of one empty library, seeded from the same v5 backup.
fn replicas() -> Replicas {
    let temp = tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let a = Library::open(&root.join("a")).unwrap();
    let seed = a.create_backup(&root).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    let b = restore_backup(&seed.path, &root.join("b")).unwrap();
    let relay = root.join("relay");
    fs::create_dir(&relay).unwrap();
    fs::write(root.join("North Star.pdf"), PDF).unwrap();
    Replicas {
        _temp: temp,
        a,
        b: Library::open(&b.path).unwrap(),
        b_root: b.path,
        relay,
        root,
    }
}

fn relay_objects(relay: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(relay)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(prefix)
        })
        .collect();
    paths.sort_unstable();
    paths
}

fn only_attachment(library: &Library) -> (i64, scholarflow::Attachment) {
    let items = library.snapshot("", scholarflow::Area::All).unwrap().items;
    assert_eq!(items.len(), 1);
    let mut detail = library.detail(items[0].id).unwrap();
    assert_eq!(detail.attachments.len(), 1);
    (items[0].id, detail.attachments.remove(0))
}

fn files_in(directory: &Path) -> usize {
    fs::read_dir(directory).unwrap().count()
}

fn sample_sha256() -> String {
    format!("{:x}", Sha256::digest(PDF))
}

#[test]
fn a_new_item_and_its_pdf_reach_another_replica_by_uuid_and_hash() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();

    let sent = exchange_metadata(&mut r.a, &mut relay).unwrap();
    assert_eq!((sent.published, sent.uploaded), (1, 1));
    let objects = relay_objects(&r.relay, "attachment-");
    assert_eq!(objects.len(), 1);
    assert!(objects[0]
        .to_str()
        .unwrap()
        .ends_with(&format!("{}.pdf", sample_sha256())));

    let received = exchange_metadata(&mut r.b, &mut relay).unwrap();
    assert_eq!(received.applied, 2);
    assert_eq!(received.downloaded, 1);
    assert_eq!(received.pending_attachments, 0);
    assert_eq!(received.published, 0, "received operations are not re-sent");
    let (item, attachment) = only_attachment(&r.b);
    assert_eq!(r.b.detail(item).unwrap().metadata.title, "North Star");
    assert_eq!(attachment.sha256, sample_sha256());
    assert_eq!(attachment.filename, "North Star.pdf");
    assert!(attachment.available);
    assert_eq!(r.b.read_pdf(attachment.id).unwrap(), PDF);

    // An edit on B addresses the same item on A through the synced UUID.
    let mut metadata = r.b.detail(item).unwrap().metadata;
    metadata.title = "North Star, edited on B".into();
    r.b.update_metadata(item, metadata).unwrap();
    assert_eq!(
        exchange_metadata(&mut r.b, &mut relay).unwrap().published,
        1
    );
    assert_eq!(exchange_metadata(&mut r.a, &mut relay).unwrap().applied, 1);
    let (a_item, _) = only_attachment(&r.a);
    assert_eq!(
        r.a.detail(a_item).unwrap().metadata.title,
        "North Star, edited on B"
    );
    assert!(r.a.metadata_conflicts().unwrap().is_empty());
    assert!(r.b.metadata_conflicts().unwrap().is_empty());
}

#[test]
fn identical_pdfs_share_one_uploaded_object_and_report_a_link_conflict() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();
    r.b.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();

    assert_eq!(exchange_metadata(&mut r.a, &mut relay).unwrap().uploaded, 1);
    assert_eq!(
        exchange_metadata(&mut r.a, &mut relay).unwrap().published,
        0
    );
    let from_b = exchange_metadata(&mut r.b, &mut relay).unwrap();
    assert_eq!(
        from_b.uploaded, 0,
        "existing object is verified, not replaced"
    );
    assert_eq!(from_b.published, 1);
    assert_eq!((from_b.applied, from_b.conflicts), (1, 1));
    assert_eq!(relay_objects(&r.relay, "attachment-").len(), 1);

    let conflicts = r.b.metadata_conflicts().unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, "linkAttachment");
    let link = conflicts[0].attachment.as_ref().unwrap();
    assert_eq!(link.sha256, sample_sha256());
    // B keeps its own link and gains A's item without a second copy of the PDF.
    let items = r.b.snapshot("", scholarflow::Area::All).unwrap();
    assert_eq!(items.total, 2);
    assert_eq!(
        items
            .items
            .iter()
            .map(|item| item.attachment_count)
            .sum::<i64>(),
        1
    );
    assert_eq!(
        exchange_metadata(&mut r.a, &mut relay).unwrap().conflicts,
        1
    );
}

/// Simulates a lost upload acknowledgement and a connection that drops mid-download.
struct Flaky {
    disk: DirectoryTransport,
    lose_blob_receipt: bool,
    break_download: Cell<bool>,
}

impl MetadataTransport for Flaky {
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.disk.list(prefix)
    }

    fn read(&self, key: &str) -> io::Result<Vec<u8>> {
        self.disk.read(key)
    }

    fn create(&mut self, key: &str, data: &[u8]) -> io::Result<bool> {
        self.disk.create(key, data)
    }

    fn create_blob(&mut self, key: &str, source: &mut dyn Read, length: u64) -> io::Result<bool> {
        let created = self.disk.create_blob(key, source, length)?;
        if std::mem::take(&mut self.lose_blob_receipt) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "synthetic lost receipt",
            ));
        }
        Ok(created)
    }

    fn read_blob(&self, key: &str, sink: &mut dyn Write, limit: u64) -> io::Result<u64> {
        if self.break_download.take() {
            let mut whole = Vec::new();
            self.disk.read_blob(key, &mut whole, limit)?;
            sink.write_all(&whole[..whole.len() / 2])?;
            return Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "synthetic dropped connection",
            ));
        }
        self.disk.read_blob(key, sink, limit)
    }
}

#[test]
fn interrupted_upload_and_download_retry_without_partial_state() {
    let mut r = replicas();
    let mut relay = Flaky {
        disk: DirectoryTransport::open(&r.relay).unwrap(),
        lose_blob_receipt: true,
        break_download: Cell::new(false),
    };
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();

    // The object was stored but its receipt was lost: no packet may refer to it yet.
    assert!(exchange_metadata(&mut r.a, &mut relay).is_err());
    assert_eq!(relay_objects(&r.relay, "metadata-").len(), 0);
    assert_eq!(relay_objects(&r.relay, "attachment-").len(), 1);
    let retry = exchange_metadata(&mut r.a, &mut relay).unwrap();
    assert_eq!((retry.published, retry.uploaded), (1, 0));
    relay.break_download.set(true);

    // References commit before downloads; a dropped download leaves the PDF pending.
    let blobs = r.b_blobs();
    assert!(exchange_metadata(&mut r.b, &mut relay).is_err());
    let (_, attachment) = only_attachment(&r.b);
    assert!(!attachment.available);
    assert!(r.b.read_pdf(attachment.id).is_err());
    assert_eq!(files_in(&blobs), 0, "no partial download is left behind");

    let resumed = exchange_metadata(&mut r.b, &mut relay).unwrap();
    assert_eq!((resumed.applied, resumed.downloaded), (0, 1));
    assert_eq!(resumed.pending_attachments, 0);
    assert_eq!(r.b.read_pdf(attachment.id).unwrap(), PDF);
}

impl Replicas {
    fn b_blobs(&self) -> PathBuf {
        self.b_root.join("attachments")
    }
}

#[test]
fn a_tampered_or_missing_object_is_never_installed() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    let object = relay_objects(&r.relay, "attachment-").remove(0);
    let blobs = r.b_blobs();

    let mut altered = PDF.to_vec();
    let last = altered.len() - 2;
    altered[last] ^= 0x20;
    fs::write(&object, &altered).unwrap();
    assert!(exchange_metadata(&mut r.b, &mut relay).is_err());
    assert_eq!(files_in(&blobs), 0);

    let mut longer = PDF.to_vec();
    longer.push(b'\n');
    fs::write(&object, &longer).unwrap();
    assert!(download_attachments(&r.b, &relay, 4).is_err());
    assert_eq!(files_in(&blobs), 0);

    fs::remove_file(&object).unwrap();
    let missing = download_attachments(&r.b, &relay, 4).unwrap();
    assert_eq!(
        (missing.downloaded, missing.unavailable, missing.pending),
        (0, 1, 1)
    );

    fs::write(&object, PDF).unwrap();
    let (_, attachment) = only_attachment(&r.b);
    assert!(download_attachment(&r.b, &relay, attachment.id).unwrap());
    assert_eq!(r.b.read_pdf(attachment.id).unwrap(), PDF);
    assert!(r.b.pending_attachments().unwrap().is_empty());
}

#[test]
fn a_pending_reference_survives_backup_and_restore_then_downloads() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    let device = r.a.export_metadata_changes(0).unwrap().payload.device_id;
    assert_eq!(
        receive_metadata(&mut r.b, &relay, &device).unwrap().applied,
        2
    );
    assert_eq!(r.b.pending_attachments().unwrap().len(), 1);

    let backup = r.b.create_backup(&r.root).unwrap();
    assert_eq!((backup.item_count, backup.attachment_count), (1, 0));
    fs::create_dir(r.root.join("c")).unwrap();
    let copy = restore_backup(&backup.path, &r.root.join("c")).unwrap();
    let c = Library::open(&copy.path).unwrap();
    let (_, attachment) = only_attachment(&c);
    assert!(!attachment.available);

    let report = download_attachments(&c, &relay, 4).unwrap();
    assert_eq!((report.downloaded, report.pending), (1, 0));
    assert_eq!(c.read_pdf(attachment.id).unwrap(), PDF);
    // The restored copy and the original keep separate content directories.
    assert_eq!(r.b.pending_attachments().unwrap().len(), 1);
}

#[test]
fn importing_the_same_pdf_locally_fills_a_pending_reference() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    let device = r.a.export_metadata_changes(0).unwrap().payload.device_id;
    receive_metadata(&mut r.b, &relay, &device).unwrap();

    let outcome =
        r.b.import_pdf(&r.root.join("North Star.pdf"), None)
            .unwrap();
    assert!(matches!(
        outcome.status,
        scholarflow::ImportStatus::Duplicate
    ));
    let (_, attachment) = only_attachment(&r.b);
    assert!(attachment.available);
    assert_eq!(r.b.read_pdf(attachment.id).unwrap(), PDF);
    assert!(r
        .b
        .export_metadata_changes(0)
        .unwrap()
        .payload
        .changes
        .is_empty());
}

#[test]
fn edit_only_packets_keep_version_1_and_reject_new_operations() {
    let mut r = replicas();
    let item =
        r.a.import_pdf(&r.root.join("North Star.pdf"), None)
            .unwrap()
            .item_id;
    let created = r.a.export_metadata_changes(0).unwrap();
    assert_eq!(created.payload.version, 2);
    assert!(matches!(
        created.payload.changes[0],
        SyncChange::CreateItem(_)
    ));
    assert!(matches!(
        created.payload.changes[1],
        SyncChange::LinkAttachment(_)
    ));

    r.a.update_metadata(
        item,
        Metadata {
            title: "Edit only".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    let edit =
        r.a.export_metadata_changes(created.payload.through)
            .unwrap();
    assert_eq!(edit.payload.version, 1);
    let wire = serde_json::to_string(&edit).unwrap();
    assert!(!wire.contains("created") && !wire.contains("attachment"));

    let mut b = r.b;
    let mut downgraded = created.clone();
    downgraded.payload.version = 1;
    assert!(b.apply_metadata_changes(&downgraded).is_err());
    assert!(b.apply_metadata_changes(&created).is_ok());
    assert_eq!(b.apply_metadata_changes(&edit).unwrap().applied, 1);
}

#[test]
fn a_deleted_item_disappears_on_peers_and_stays_deleted() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    let item =
        r.a.import_pdf(&r.root.join("North Star.pdf"), None)
            .unwrap()
            .item_id;
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    exchange_metadata(&mut r.b, &mut relay).unwrap();
    assert_eq!(r.b.snapshot("", scholarflow::Area::All).unwrap().total, 1);

    r.a.delete_item(item).unwrap();
    assert!(r.a.detail(item).is_err());
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    let report = exchange_metadata(&mut r.b, &mut relay).unwrap();
    assert_eq!((report.applied, report.conflicts), (2, 0));
    assert_eq!(r.b.snapshot("", scholarflow::Area::All).unwrap().total, 0);

    // A third replica that receives the whole history never shows the item.
    let seed_copy = r.b.create_backup(&r.root).unwrap();
    fs::create_dir(r.root.join("c")).unwrap();
    let copy = restore_backup(&seed_copy.path, &r.root.join("c")).unwrap();
    let mut c = Library::open(&copy.path).unwrap();
    assert_eq!(exchange_metadata(&mut c, &mut relay).unwrap().conflicts, 0);
    assert_eq!(c.snapshot("", scholarflow::Area::All).unwrap().total, 0);
    assert!(r.b.metadata_conflicts().unwrap().is_empty());
}

#[test]
fn deleting_an_item_edited_elsewhere_keeps_it_as_a_conflict() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    let item =
        r.a.import_pdf(&r.root.join("North Star.pdf"), None)
            .unwrap()
            .item_id;
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    exchange_metadata(&mut r.b, &mut relay).unwrap();
    let (b_item, _) = only_attachment(&r.b);

    r.a.delete_item(item).unwrap();
    let mut metadata = r.b.detail(b_item).unwrap().metadata;
    metadata.title = "Kept by B".into();
    r.b.update_metadata(b_item, metadata).unwrap();
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    let report = exchange_metadata(&mut r.b, &mut relay).unwrap();
    assert_eq!(report.conflicts, 1);
    assert_eq!(r.b.detail(b_item).unwrap().metadata.title, "Kept by B");
    let conflict = &r.b.metadata_conflicts().unwrap()[0];
    assert_eq!(conflict.kind, "deleteItem");
    assert_eq!(conflict.incoming.as_ref().unwrap().title, "North Star");
    // A's tombstone means B's later edit does not resurrect the item on A.
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    assert_eq!(r.a.snapshot("", scholarflow::Area::All).unwrap().total, 0);
}

#[test]
fn an_unlinked_pdf_is_unlinked_on_peers_but_its_bytes_are_kept() {
    let mut r = replicas();
    let mut relay = DirectoryTransport::open(&r.relay).unwrap();
    r.a.import_pdf(&r.root.join("North Star.pdf"), None)
        .unwrap();
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    exchange_metadata(&mut r.b, &mut relay).unwrap();
    let (_, a_file) = only_attachment(&r.a);

    r.a.remove_attachment(a_file.id).unwrap();
    exchange_metadata(&mut r.a, &mut relay).unwrap();
    assert_eq!(exchange_metadata(&mut r.b, &mut relay).unwrap().applied, 1);
    let items = r.b.snapshot("", scholarflow::Area::All).unwrap();
    assert_eq!((items.total, items.items[0].attachment_count), (1, 0));
    assert_eq!(files_in(&r.b_blobs()), 1, "content object is retained");
}
