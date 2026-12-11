use scholarflow::{
    backup::restore_backup,
    metadata_transport::{
        exchange_metadata, publish_metadata, receive_metadata, DirectoryTransport,
        MetadataTransport,
    },
    Library, Metadata,
};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};
use tempfile::tempdir;

const PDF: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");

fn paired_libraries(root: &Path) -> (Library, Library, i64, DirectoryTransport) {
    let mut source = Library::open(&root.join("a")).unwrap();
    fs::write(root.join("sample.pdf"), PDF).unwrap();
    let id = source
        .import_pdf(&root.join("sample.pdf"), None)
        .unwrap()
        .item_id;
    fs::create_dir(root.join("b")).unwrap();
    let seed = source.create_backup(root).unwrap();
    let restored = restore_backup(&seed.path, &root.join("b")).unwrap();
    let receiver = Library::open(&restored.path).unwrap();
    let relay = root.join("relay");
    fs::create_dir(&relay).unwrap();
    (
        source,
        receiver,
        id,
        DirectoryTransport::open(&relay).unwrap(),
    )
}

/// Counts metadata packets, leaving out content objects in the same relay.
fn packets(directory: &Path) -> usize {
    fs::read_dir(directory)
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            name.to_str().unwrap().starts_with("metadata-")
        })
        .count()
}

fn rename(library: &mut Library, id: i64, title: &str) {
    let mut metadata = library.detail(id).unwrap().metadata;
    metadata.title = title.into();
    library.update_metadata(id, metadata).unwrap();
}

#[test]
fn exchange_discovers_replicas_and_reuses_the_published_cursor() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, id, mut relay) = paired_libraries(temp.path());
    rename(&mut a, id, "First edit");
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().published, 1);
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().published, 0);
    assert_eq!(exchange_metadata(&mut b, &mut relay).unwrap().applied, 1);
    assert_eq!(b.detail(id).unwrap().metadata.title, "First edit");
    rename(&mut b, id, "Return edit");
    assert_eq!(exchange_metadata(&mut b, &mut relay).unwrap().published, 1);
    let report = exchange_metadata(&mut a, &mut relay).unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(report.published, 0);
    assert!(!report.has_more);
    assert_eq!(a.detail(id).unwrap().metadata.title, "Return edit");
    assert_eq!(packets(&temp.path().join("relay")), 2);
}

#[test]
fn paused_replica_retains_its_cursor_and_resumes_after_restart() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, id, mut relay) = paired_libraries(temp.path());
    let sender = a.sync_devices().unwrap().local_id;
    let receiver = b.sync_devices().unwrap().local_id;
    assert_ne!(sender, receiver);
    assert!(b.set_sync_device_paused(&receiver, true).is_err());

    rename(&mut a, id, "Before pause");
    exchange_metadata(&mut a, &mut relay).unwrap();
    exchange_metadata(&mut b, &mut relay).unwrap();
    let known = b.sync_devices().unwrap();
    assert_eq!(known.peers.len(), 1);
    assert_eq!(known.peers[0].id, sender);
    assert!(!known.peers[0].paused);
    b.set_sync_device_paused(&sender, true).unwrap();

    rename(&mut a, id, "While paused");
    exchange_metadata(&mut a, &mut relay).unwrap();
    let report = exchange_metadata(&mut b, &mut relay).unwrap();
    assert_eq!(report.paused_devices, 1);
    assert_eq!(report.applied, 0);
    assert!(
        b.apply_metadata_changes(&a.export_metadata_changes(0).unwrap())
            .unwrap()
            .paused
    );
    assert_eq!(b.detail(id).unwrap().metadata.title, "Before pause");

    let path = scholarflow::backup::list_copies(&temp.path().join("b"))
        .unwrap()
        .into_iter()
        .find(|copy| copy.restored_at.is_some())
        .unwrap()
        .path;
    drop(b);
    let mut b = Library::open(&path).unwrap();
    assert!(b.sync_devices().unwrap().peers[0].paused);

    let seed = b.create_backup(temp.path()).unwrap();
    let restored = restore_backup(&seed.path, &temp.path().join("b")).unwrap();
    let recovered = Library::open(&restored.path).unwrap();
    let recovered_devices = recovered.sync_devices().unwrap();
    assert_ne!(recovered_devices.local_id, receiver);
    assert_eq!(recovered_devices.peers[0].id, sender);
    assert!(!recovered_devices.peers[0].paused);

    b.set_sync_device_paused(&sender, false).unwrap();
    assert_eq!(exchange_metadata(&mut b, &mut relay).unwrap().applied, 1);
    assert_eq!(exchange_metadata(&mut b, &mut relay).unwrap().applied, 0);
    assert_eq!(b.detail(id).unwrap().metadata.title, "While paused");
}

#[test]
fn exchange_rejects_a_gap_or_altered_published_history() {
    let temp = tempdir().unwrap();
    let (mut a, _, id, mut relay) = paired_libraries(temp.path());
    rename(&mut a, id, "First edit");
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().published, 1);
    rename(&mut a, id, "Second edit");
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().published, 1);
    let directory = temp.path().join("relay");
    let mut files = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("metadata-")
        })
        .collect::<Vec<_>>();
    files.sort_unstable();
    let saved = fs::read(&files[0]).unwrap();
    fs::remove_file(&files[0]).unwrap();
    rename(&mut a, id, "Third edit");
    assert!(exchange_metadata(&mut a, &mut relay).is_err());
    fs::write(&files[0], b"{}").unwrap();
    assert!(exchange_metadata(&mut a, &mut relay).is_err());
    fs::write(&files[0], saved).unwrap();
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().published, 1);
    assert_eq!(packets(&directory), 3);
}

#[test]
fn exchange_retains_both_versions_when_independent_edits_conflict() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, id, mut relay) = paired_libraries(temp.path());
    rename(&mut a, id, "A title");
    rename(&mut b, id, "B title");
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().conflicts, 0);
    assert_eq!(exchange_metadata(&mut b, &mut relay).unwrap().conflicts, 1);
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().conflicts, 1);
    assert_eq!(exchange_metadata(&mut a, &mut relay).unwrap().conflicts, 0);
    let conflicts = a.metadata_conflicts().unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].local.as_ref().unwrap().title, "A title");
    assert_eq!(conflicts[0].incoming.as_ref().unwrap().title, "B title");
    assert_eq!(a.detail(id).unwrap().metadata.title, "A title");
}

struct UnreliableTransport {
    disk: DirectoryTransport,
    offline: bool,
    lose_next_receipt: bool,
}
impl MetadataTransport for UnreliableTransport {
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        if self.offline {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "synthetic offline",
            ));
        }
        self.disk.list(prefix)
    }

    fn read(&self, key: &str) -> io::Result<Vec<u8>> {
        self.disk.read(key)
    }

    fn create(&mut self, key: &str, bytes: &[u8]) -> io::Result<bool> {
        let result = self.disk.create(key, bytes)?;
        if std::mem::take(&mut self.lose_next_receipt) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "synthetic lost acknowledgement",
            ));
        }
        Ok(result)
    }

    fn create_blob(&mut self, key: &str, source: &mut dyn Read, length: u64) -> io::Result<bool> {
        self.disk.create_blob(key, source, length)
    }

    fn read_blob(&self, key: &str, sink: &mut dyn Write, limit: u64) -> io::Result<u64> {
        self.disk.read_blob(key, sink, limit)
    }
}

#[test]
fn a_lost_publish_receipt_retries_without_a_duplicate_file_or_book_edit() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let mut source = Library::open(&root.join("a")).unwrap();
    fs::write(root.join("sample.pdf"), PDF).unwrap();
    let id = source
        .import_pdf(&root.join("sample.pdf"), None)
        .unwrap()
        .item_id;
    fs::create_dir(root.join("b")).unwrap();
    let seed = source.create_backup(root).unwrap();
    let target = restore_backup(&seed.path, &root.join("b")).unwrap();
    let mut receiver = Library::open(&target.path).unwrap();
    let relay = root.join("relay");
    fs::create_dir(&relay).unwrap();
    let mut transport = UnreliableTransport {
        disk: DirectoryTransport::open(&relay).unwrap(),
        offline: false,
        lose_next_receipt: true,
    };

    source
        .update_metadata(
            id,
            Metadata {
                title: "Delivered after retry".into(),
                ..Metadata::default()
            },
        )
        .unwrap();
    let device = source.export_metadata_changes(0).unwrap().payload.device_id;
    assert!(publish_metadata(&source, &mut transport, 0).is_err());
    assert_eq!(packets(&relay), 1);
    let retry = publish_metadata(&source, &mut transport, 0).unwrap();
    assert!(!retry.created);
    assert_eq!(retry.uploaded, 0);
    assert_eq!(packets(&relay), 1);

    transport.offline = true;
    assert!(receive_metadata(&mut receiver, &transport, &device).is_err());
    assert_eq!(receiver.detail(id).unwrap().metadata.title, "sample");
    transport.offline = false;
    assert_eq!(
        receive_metadata(&mut receiver, &transport, &device)
            .unwrap()
            .applied,
        1
    );
    assert_eq!(
        receiver.detail(id).unwrap().metadata.title,
        "Delivered after retry"
    );
    assert_eq!(
        receive_metadata(&mut receiver, &transport, &device)
            .unwrap()
            .applied,
        0
    );
    assert_eq!(
        publish_metadata(&source, &mut transport, retry.through)
            .unwrap()
            .packets,
        0
    );
}
