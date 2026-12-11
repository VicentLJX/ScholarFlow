use rusqlite::Connection;
use scholarflow::{zotero::ZoteroPlan, Area, Library};
use std::{fs, path::Path};

fn fixture(root: &Path) -> Connection {
    let db = Connection::open(root.join("zotero.sqlite")).unwrap();
    db.execute_batch(include_str!("../../fixtures/zotero-source.sql"))
        .unwrap();
    db
}

fn add_pdf(root: &Path, key: &str, name: &str) {
    let directory = root.join("storage").join(key);
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join(name),
        format!("%PDF-1.7 independently generated {key}\n"),
    )
    .unwrap();
}

#[cfg(unix)]
#[test]
fn preview_and_retry_preserve_source_and_existing_edits() {
    let source = tempfile::tempdir().unwrap();
    drop(fixture(source.path()));
    add_pdf(source.path(), "STORAGE1", "paper.pdf");
    let path = source.path().join("zotero.sqlite");
    let source_bytes = fs::read(&path).unwrap();
    let destination = tempfile::tempdir().unwrap();
    let mut library = Library::open(destination.path()).unwrap();
    let plan = ZoteroPlan::read(&path).unwrap();
    let preview = plan.preview();
    assert_eq!(preview.item_count, 1);
    assert_eq!(preview.pdf_count, 1);
    assert_eq!(preview.titles, ["A synthesized study"]);
    assert_eq!(library.snapshot("", Area::All).unwrap().total, 0);

    let report = library.execute_zotero(&plan).unwrap();
    assert_eq!(report.imported_items, 1);
    assert_eq!(report.imported_attachments, 1);
    assert_eq!(report.failed, 1);
    let snapshot = library.snapshot("A synthesized", Area::All).unwrap();
    let item_id = snapshot.items[0].id;
    let mut metadata = library.detail(item_id).unwrap().metadata;
    assert_eq!(metadata.authors, "Alice Lin; Bob Yu");
    assert_eq!(metadata.year, Some(2025));
    assert_eq!(snapshot.collections[0].name, "研究 › 数据");
    assert_eq!(snapshot.tags[0].name, "合成标签");
    metadata.title = "Edited title".to_owned();
    library.update_metadata(item_id, metadata).unwrap();

    add_pdf(source.path(), "STORAGE2", "missing.pdf");
    let retry = library
        .execute_zotero(&ZoteroPlan::read(&path).unwrap())
        .unwrap();
    assert_eq!(retry.existing_items, 1);
    assert_eq!(retry.imported_attachments, 1);
    drop(library);
    let mut library = Library::open(destination.path()).unwrap();
    let detail = library.detail(item_id).unwrap();
    assert_eq!(
        library.latest_zotero_report().unwrap().unwrap().run_id,
        retry.run_id
    );
    assert_eq!(detail.metadata.title, "Edited title");
    assert_eq!(detail.attachments.len(), 2);
    assert_eq!(fs::read(&path).unwrap(), source_bytes);
    assert!(!source.path().join("zotero.sqlite-wal").exists());

    assert!(library.rollback_zotero(report.run_id).is_err());
    library.rollback_zotero(retry.run_id).unwrap();
    assert_eq!(library.detail(item_id).unwrap().attachments.len(), 1);
    assert!(library.rollback_zotero(report.run_id).is_err());
    let mut metadata = library.detail(item_id).unwrap().metadata;
    metadata.title = "A synthesized study".to_owned();
    library.update_metadata(item_id, metadata).unwrap();
    library.rollback_zotero(report.run_id).unwrap();
    assert!(library.detail(item_id).is_err());
    assert_eq!(library.snapshot("", Area::All).unwrap().total, 0);
    assert!(library.latest_zotero_report().unwrap().is_none());
    assert_eq!(library.zotero_report(report.run_id).unwrap().failed, 1);
}

#[test]
fn accepts_a_checkpointed_wal_database_without_creating_source_sidecars() {
    let source = tempfile::tempdir().unwrap();
    let db = fixture(source.path());
    db.execute_batch("PRAGMA journal_mode = WAL; INSERT INTO tags VALUES(2,'checkpointed')")
        .unwrap();
    drop(db);
    let path = source.path().join("zotero.sqlite");
    let before = fs::read(&path).unwrap();
    assert_eq!(&before[18..20], &[2, 2]);
    assert_eq!(ZoteroPlan::read(&path).unwrap().preview().item_count, 1);
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read_dir(source.path()).unwrap().count(), 1);
}

#[test]
fn refuses_live_wal_without_altering_its_sidecars() {
    let source = tempfile::tempdir().unwrap();
    let db = fixture(source.path());
    db.execute_batch("PRAGMA journal_mode = WAL; INSERT INTO tags VALUES(2,'pending')")
        .unwrap();
    let wal = source.path().join("zotero.sqlite-wal");
    let before = fs::read(&wal).unwrap();
    assert!(ZoteroPlan::read(&source.path().join("zotero.sqlite")).is_err());
    assert_eq!(fs::read(wal).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn storage_symlink_and_traversal_never_import_external_pdf() {
    use std::os::unix::fs::symlink;
    let source = tempfile::tempdir().unwrap();
    let db = fixture(source.path());
    db.execute_batch("UPDATE itemAttachments SET path='storage:../escaped.pdf' WHERE itemID=3")
        .unwrap();
    drop(db);
    let outside = tempfile::tempdir().unwrap();
    add_pdf(outside.path(), "STORAGE1", "paper.pdf");
    symlink(
        outside.path().join("storage"),
        source.path().join("storage"),
    )
    .unwrap();
    let plan = ZoteroPlan::read(&source.path().join("zotero.sqlite")).unwrap();
    assert_eq!(plan.preview().pdf_count, 0);
    let destination = tempfile::tempdir().unwrap();
    let mut library = Library::open(destination.path()).unwrap();
    let report = library.execute_zotero(&plan).unwrap();
    assert_eq!(report.imported_attachments, 0);
    assert_eq!(report.failed, 1);
    assert!(report.issues.iter().any(|entry| entry.source_item_id == 3));
}
