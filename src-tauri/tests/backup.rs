use scholarflow::{
    backup::{list_copies, restore_backup, schedule_copy, selected_copy},
    Area, Library, Metadata, ReadingOffset,
};
use sha2::{Digest, Sha256};
use std::fs;
use tempfile::tempdir;

const PDF: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");

#[test]
fn backs_up_a_live_wal_and_restores_an_isolated_switchable_library() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("library");
    let shelf = tmp.path().join("exports");
    fs::create_dir(&shelf).unwrap();
    let mut active = Library::open(&base).unwrap();
    let source = tmp.path().join("Synthetic.pdf");
    fs::write(&source, PDF).unwrap();
    let entry = active.import_pdf(&source, None).unwrap();
    let writer = Library::open(&base).unwrap();
    writer
        .update_metadata(
            entry.item_id,
            Metadata {
                title: "鹭湾测试".into(),
                ..Metadata::default()
            },
        )
        .unwrap();
    let position = ReadingOffset { x: 0.42, y: 0.63 };
    writer
        .save_reading_position(entry.attachment_id, 2, Some(1.25), Some(position))
        .unwrap();
    active
        .create_annotation(
            entry.attachment_id,
            2,
            "synthetic",
            "synthetic note",
            vec![[0.1, 0.1, 0.4, 0.1, 0.4, 0.2, 0.1, 0.2]],
        )
        .unwrap();

    let exported = active.create_backup(&shelf).unwrap();
    assert_eq!(exported.item_count, 1);
    assert_eq!(exported.attachment_count, 1);
    let restored = restore_backup(&exported.path, &base).unwrap();
    assert_eq!(selected_copy(&base).unwrap(), base);
    assert_eq!(list_copies(&base).unwrap().len(), 2);

    let copy = Library::open(&restored.path).unwrap();
    assert_eq!(
        copy.snapshot("鹭湾测", Area::All).unwrap().items[0].id,
        entry.item_id
    );
    assert_eq!(copy.read_pdf(entry.attachment_id).unwrap(), PDF);
    assert_eq!(copy.reader_state(entry.attachment_id).unwrap().page, 2);
    assert_eq!(
        copy.reader_state(entry.attachment_id).unwrap().position,
        Some(position)
    );
    assert_eq!(
        copy.reader_state(entry.attachment_id).unwrap().annotations[0].note,
        "synthetic note"
    );
    copy.set_favorite(entry.item_id, true).unwrap();
    assert!(!active.detail(entry.item_id).unwrap().favorite);

    schedule_copy(&base, &restored.id).unwrap();
    assert_eq!(selected_copy(&base).unwrap(), restored.path);
    schedule_copy(&base, "default").unwrap();
    assert_eq!(selected_copy(&base).unwrap(), base);
    assert!(schedule_copy(&base, "../exports").is_err());
}

#[test]
fn rejects_an_incomplete_or_tampered_backup_without_publishing_a_copy() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("library");
    let mut library = Library::open(&base).unwrap();
    let pdf = tmp.path().join("Synthetic.pdf");
    fs::write(&pdf, PDF).unwrap();
    let entry = library.import_pdf(&pdf, None).unwrap();
    let incomplete = tmp.path().join("incomplete");
    fs::create_dir(&incomplete).unwrap();
    assert!(restore_backup(&incomplete, &base).is_err());

    let backup = library.create_backup(tmp.path()).unwrap();
    let attachment = &library.detail(entry.item_id).unwrap().attachments[0];
    let file = backup
        .path
        .join("attachments")
        .join(format!("{}.pdf", attachment.sha256));
    let mut changed = PDF.to_vec();
    changed[10] ^= 1;
    fs::write(file, changed).unwrap();
    assert!(restore_backup(&backup.path, &base).is_err());
    assert_eq!(list_copies(&base).unwrap().len(), 1);
    assert_eq!(library.read_pdf(entry.attachment_id).unwrap(), PDF);
}

#[test]
fn restore_refuses_a_database_with_an_altered_schema_even_with_matching_checksum() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("library");
    let library = Library::open(&base).unwrap();
    let backup = library.create_backup(tmp.path()).unwrap();
    let db = backup.path.join("library.sqlite3");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("CREATE TABLE unrelated_data (id INTEGER)")
        .unwrap();
    let bytes = fs::read(db).unwrap();
    let manifest_path = backup.path.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["database"]["sha256"] = format!("{:x}", Sha256::digest(&bytes)).into();
    manifest["database"]["bytes"] = (bytes.len() as u64).into();
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

    assert!(restore_backup(&backup.path, &base).is_err());
    assert_eq!(list_copies(&base).unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn rejects_a_symlink_to_content_outside_the_selected_package() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("library");
    let mut active = Library::open(&base).unwrap();
    let external = tmp.path().join("Synthetic.pdf");
    fs::write(&external, PDF).unwrap();
    let entry = active.import_pdf(&external, None).unwrap();
    let backup = active.create_backup(tmp.path()).unwrap();
    let hash = &active.detail(entry.item_id).unwrap().attachments[0].sha256;
    let blob = backup.path.join("attachments").join(format!("{hash}.pdf"));
    fs::remove_file(&blob).unwrap();
    std::os::unix::fs::symlink(external, blob).unwrap();
    assert!(restore_backup(&backup.path, &base).is_err());
    assert_eq!(list_copies(&base).unwrap().len(), 1);
}

#[test]
fn preserves_a_detached_pdf_if_reading_state_still_refers_to_it() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("library");
    let mut library = Library::open(&base).unwrap();
    let pdf = tmp.path().join("Synthetic.pdf");
    fs::write(&pdf, PDF).unwrap();
    let first = library.import_pdf(&pdf, None).unwrap();
    library
        .save_reading_progress(first.attachment_id, 2, None)
        .unwrap();
    library.remove_attachment(first.attachment_id).unwrap();

    let backup = library.create_backup(tmp.path()).unwrap();
    assert_eq!(backup.attachment_count, 1);
    let result = restore_backup(&backup.path, &base).unwrap();
    let mut copy = Library::open(&result.path).unwrap();
    let again = copy.import_pdf(&pdf, Some(first.item_id)).unwrap();
    assert_eq!(copy.reader_state(again.attachment_id).unwrap().page, 2);
}

#[test]
fn restores_a_previous_supported_schema_and_upgrades_only_the_copy() {
    let tmp = tempdir().unwrap();
    let source = tmp.path().join("v3-package");
    let root = tmp.path().join("target-library");
    fs::create_dir(&source).unwrap();
    fs::create_dir(source.join("attachments")).unwrap();
    fs::create_dir(&root).unwrap();
    let path = source.join("library.sqlite3");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../src/schema_v2.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../src/zotero_schema.sql"))
        .unwrap();
    connection
        .execute_batch(
            "PRAGMA user_version = 3; INSERT INTO items(title) VALUES ('Previous backup')",
        )
        .unwrap();
    drop(connection);

    let bytes = fs::read(&path).unwrap();
    let manifest = serde_json::json!({
        "formatVersion": 1, "schemaVersion": 3, "itemCount": 1,
        "database": {"sha256": format!("{:x}", Sha256::digest(&bytes)), "bytes": bytes.len()},
        "attachments": [],
    });
    fs::write(
        source.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let recovered = restore_backup(&source, &root).unwrap();
    assert_eq!(
        Library::open(&recovered.path)
            .unwrap()
            .detail(1)
            .unwrap()
            .metadata
            .title,
        "Previous backup"
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
}
