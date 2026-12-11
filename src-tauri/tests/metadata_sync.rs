use scholarflow::{backup::restore_backup, metadata_sync::SyncChange, Library, Metadata};
use std::{fs, path::Path};
use tempfile::tempdir;

const SAMPLE: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");

fn peers(root: &Path) -> (Library, Library, i64) {
    let mut a = Library::open(&root.join("a")).unwrap();
    let source = root.join("sample.pdf");
    fs::write(&source, SAMPLE).unwrap();
    let item = a.import_pdf(&source, None).unwrap().item_id;
    let backup = a.create_backup(root).unwrap();
    let base_b = root.join("b");
    fs::create_dir(&base_b).unwrap();
    let b = restore_backup(&backup.path, &base_b).unwrap();
    (a, Library::open(&b.path).unwrap(), item)
}

#[test]
fn offline_book_edit_replays_idempotently_and_updates_searchable_metadata() {
    let tmp = tempdir().unwrap();
    let (a, mut b, id) = peers(tmp.path());
    a.update_metadata(
        id,
        Metadata {
            title: "同步合成样本".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    let emitted = a.export_metadata_changes(0).unwrap();
    // The import that seeded both replicas precedes the edit in the outbox.
    assert_eq!(emitted.payload.version, 2);
    assert_eq!(emitted.payload.changes.len(), 3);
    assert!(matches!(
        emitted.payload.changes[2],
        SyncChange::Edit(ref edit) if edit.value.title == "同步合成样本"
    ));
    let wire = serde_json::to_vec(&emitted).unwrap();
    let replayed = serde_json::from_slice(&wire).unwrap();
    assert_eq!(b.apply_metadata_changes(&replayed).unwrap().applied, 1);
    // The seeded createItem and linkAttachment operations replay as duplicates too.
    assert_eq!(b.apply_metadata_changes(&replayed).unwrap().duplicates, 3);
    assert_eq!(
        b.snapshot("同步合成", scholarflow::Area::All)
            .unwrap()
            .items[0]
            .id,
        id
    );
    assert!(b
        .export_metadata_changes(0)
        .unwrap()
        .payload
        .changes
        .is_empty());
}

#[test]
fn concurrent_book_edits_retain_both_values_without_silent_overwrite() {
    let tmp = tempdir().unwrap();
    let (mut a, mut b, id) = peers(tmp.path());
    a.update_metadata(
        id,
        Metadata {
            title: "Edited by replica A".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    b.update_metadata(
        id,
        Metadata {
            title: "Edited by replica B".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    let from_a = a.export_metadata_changes(0).unwrap();
    let from_b = b.export_metadata_changes(0).unwrap();
    assert_ne!(from_a.payload.device_id, from_b.payload.device_id);
    assert_eq!(b.apply_metadata_changes(&from_a).unwrap().conflicts, 1);
    assert_eq!(a.apply_metadata_changes(&from_b).unwrap().conflicts, 1);
    assert_eq!(b.apply_metadata_changes(&from_a).unwrap().duplicates, 3);
    assert_eq!(a.detail(id).unwrap().metadata.title, "Edited by replica A");
    assert_eq!(b.detail(id).unwrap().metadata.title, "Edited by replica B");
    let conflict = &b.metadata_conflicts().unwrap()[0];
    assert_eq!(
        conflict.local.as_ref().unwrap().title,
        "Edited by replica B"
    );
    assert_eq!(conflict.kind, "edit");
    assert_eq!(
        conflict.incoming.as_ref().unwrap().title,
        "Edited by replica A"
    );
}

#[test]
fn tampering_and_cursor_gaps_do_not_advance_a_replica() {
    let tmp = tempdir().unwrap();
    let (a, mut b, id) = peers(tmp.path());
    a.update_metadata(
        id,
        Metadata {
            title: "First".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    let first = a.export_metadata_changes(0).unwrap();
    a.update_metadata(
        id,
        Metadata {
            title: "Second".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    let second = a.export_metadata_changes(first.payload.through).unwrap();
    let mut corrupt = first.clone();
    match &mut corrupt.payload.changes[0] {
        SyncChange::CreateItem(creation) => creation.created.title = "Unverified text".into(),
        other => panic!("unexpected first change: {other:?}"),
    }
    assert!(b.apply_metadata_changes(&second).is_err());
    assert!(b.apply_metadata_changes(&corrupt).is_err());
    assert_eq!(b.detail(id).unwrap().metadata.title, "sample");
    assert_eq!(b.apply_metadata_changes(&first).unwrap().applied, 1);
    assert_eq!(b.apply_metadata_changes(&second).unwrap().applied, 1);
    assert_eq!(b.detail(id).unwrap().metadata.title, "Second");

    let mut unrelated = Library::open(&tmp.path().join("unrelated")).unwrap();
    assert!(unrelated.apply_metadata_changes(&first).is_err());
}

#[test]
fn preserves_prior_book_state_if_the_outbox_write_fails() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("library");
    let mut library = Library::open(&root).unwrap();
    let source = tmp.path().join("sample.pdf");
    fs::write(&source, SAMPLE).unwrap();
    let item = library.import_pdf(&source, None).unwrap();
    let observer = rusqlite::Connection::open(root.join("library.sqlite3")).unwrap();
    observer
        .execute_batch(
            "CREATE TRIGGER fail_sync_outbox BEFORE INSERT ON metadata_outbox
         BEGIN SELECT raise(ABORT, 'synthetic outbox failure'); END;",
        )
        .unwrap();
    assert!(library
        .update_metadata(
            item.item_id,
            Metadata {
                title: "must roll back".into(),
                ..Metadata::default()
            }
        )
        .is_err());
    assert_eq!(
        library.detail(item.item_id).unwrap().metadata.title,
        "sample"
    );
}

#[test]
fn a_seed_backup_recognizes_earlier_local_edits_without_false_conflicts() {
    let tmp = tempdir().unwrap();
    let mut a = Library::open(&tmp.path().join("a")).unwrap();
    let source = tmp.path().join("sample.pdf");
    fs::write(&source, SAMPLE).unwrap();
    let id = a.import_pdf(&source, None).unwrap().item_id;
    for title in ["Edit before seed", "Latest state in seed"] {
        a.update_metadata(
            id,
            Metadata {
                title: title.into(),
                ..Metadata::default()
            },
        )
        .unwrap();
    }
    let historic = a.export_metadata_changes(0).unwrap();
    let backup = a.create_backup(tmp.path()).unwrap();
    let base = tmp.path().join("b");
    fs::create_dir(&base).unwrap();
    let recovered = restore_backup(&backup.path, &base).unwrap();
    let mut b = Library::open(&recovered.path).unwrap();
    assert_eq!(b.apply_metadata_changes(&historic).unwrap().duplicates, 4);
    assert!(b.metadata_conflicts().unwrap().is_empty());
    a.update_metadata(
        id,
        Metadata {
            title: "Next after seed".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    let next = a.export_metadata_changes(historic.payload.through).unwrap();
    assert_eq!(b.apply_metadata_changes(&next).unwrap().applied, 1);
    assert_eq!(b.detail(id).unwrap().metadata.title, "Next after seed");
}

#[test]
fn pages_a_batch_without_dropping_changes_and_resumes_after_reopening() {
    let tmp = tempdir().unwrap();
    let (a, mut b, id) = peers(tmp.path());
    let seeded = a.export_metadata_changes(0).unwrap().payload.through;
    for position in 1..=66 {
        a.update_metadata(
            id,
            Metadata {
                title: format!("Edit {position}"),
                ..Metadata::default()
            },
        )
        .unwrap();
    }
    let first = a.export_metadata_changes(seeded).unwrap();
    let second = a.export_metadata_changes(first.payload.through).unwrap();
    assert_eq!(first.payload.changes.len(), 64);
    assert_eq!(second.payload.changes.len(), 2);
    assert_eq!(b.apply_metadata_changes(&first).unwrap().applied, 64);

    drop(b);
    let copies = scholarflow::backup::list_copies(&tmp.path().join("b")).unwrap();
    let mut reopened = Library::open(&copies[1].path).unwrap();
    assert_eq!(
        reopened.apply_metadata_changes(&first).unwrap().duplicates,
        64
    );
    assert_eq!(reopened.apply_metadata_changes(&second).unwrap().applied, 2);
    assert_eq!(reopened.detail(id).unwrap().metadata.title, "Edit 66");
    assert!(a
        .export_metadata_changes(second.payload.through)
        .unwrap()
        .payload
        .changes
        .is_empty());
}
