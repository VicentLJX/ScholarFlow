use scholarflow::{
    backup::restore_backup,
    metadata_transport::{exchange_metadata, DirectoryTransport},
    Area, GroupKind, Library,
};
use std::{fs, path::Path};
use tempfile::tempdir;

const PDF: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");

fn replicas(root: &Path) -> (Library, Library, DirectoryTransport) {
    let a = Library::open(&root.join("a")).unwrap();
    let seed = a.create_backup(root).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    let b = restore_backup(&seed.path, &root.join("b")).unwrap();
    fs::create_dir(root.join("relay")).unwrap();
    fs::write(root.join("North Star.pdf"), PDF).unwrap();
    (
        a,
        Library::open(&b.path).unwrap(),
        DirectoryTransport::open(&root.join("relay")).unwrap(),
    )
}

fn sync(from: &mut Library, to: &mut Library, relay: &mut DirectoryTransport) {
    exchange_metadata(from, relay).unwrap();
    exchange_metadata(to, relay).unwrap();
}

fn names(library: &Library, kind: GroupKind) -> Vec<(String, i64)> {
    let snapshot = library.snapshot("", Area::All).unwrap();
    let groups = match kind {
        GroupKind::Collection => snapshot.collections,
        GroupKind::Tag => snapshot.tags,
    };
    groups
        .into_iter()
        .map(|group| (group.name, group.count))
        .collect()
}

fn only_item(library: &Library) -> i64 {
    library.snapshot("", Area::All).unwrap().items[0].id
}

#[test]
fn collections_tags_and_memberships_follow_the_item() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    let item = a
        .import_pdf(&temp.path().join("North Star.pdf"), None)
        .unwrap()
        .item_id;
    let reading = a
        .create_group(GroupKind::Collection, "Reading list")
        .unwrap();
    let tag = a.create_group(GroupKind::Tag, "survey").unwrap();
    a.set_group(item, GroupKind::Collection, reading, true)
        .unwrap();
    a.set_group(item, GroupKind::Tag, tag, true).unwrap();
    sync(&mut a, &mut b, &mut relay);
    assert_eq!(
        names(&b, GroupKind::Collection),
        [("Reading list".into(), 1)]
    );
    assert_eq!(names(&b, GroupKind::Tag), [("survey".into(), 1)]);

    // B renames and unassigns; A follows.
    let b_item = only_item(&b);
    let b_detail = b.detail(b_item).unwrap();
    let b_tag = b_detail.tags[0].id;
    b.rename_group(GroupKind::Tag, b_tag, "literature review")
        .unwrap();
    b.set_group(
        b_item,
        GroupKind::Collection,
        b_detail.collections[0].id,
        false,
    )
    .unwrap();
    sync(&mut b, &mut a, &mut relay);
    assert_eq!(names(&a, GroupKind::Tag), [("literature review".into(), 1)]);
    assert_eq!(
        names(&a, GroupKind::Collection),
        [("Reading list".into(), 0)]
    );

    // Removing a group keeps its items on the other replica.
    a.remove_group(GroupKind::Tag, tag).unwrap();
    sync(&mut a, &mut b, &mut relay);
    assert!(names(&b, GroupKind::Tag).is_empty());
    assert_eq!(b.snapshot("", Area::All).unwrap().total, 1);
    assert!(a.metadata_conflicts().unwrap().is_empty());
    assert!(b.metadata_conflicts().unwrap().is_empty());
}

#[test]
fn same_named_groups_created_offline_merge_into_one() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    let item = a
        .import_pdf(&temp.path().join("North Star.pdf"), None)
        .unwrap()
        .item_id;
    sync(&mut a, &mut b, &mut relay);
    let a_tag = a.create_group(GroupKind::Tag, "ML").unwrap();
    let b_tag = b.create_group(GroupKind::Tag, "ml").unwrap();
    a.set_group(item, GroupKind::Tag, a_tag, true).unwrap();
    sync(&mut a, &mut b, &mut relay);
    assert_eq!(names(&b, GroupKind::Tag), [("ml".into(), 1)]);

    // A later rename on A reaches B's merged group through the alias.
    a.rename_group(GroupKind::Tag, a_tag, "Machine learning")
        .unwrap();
    sync(&mut a, &mut b, &mut relay);
    assert_eq!(names(&b, GroupKind::Tag), [("ml".into(), 1)]);
    assert_eq!(b.metadata_conflicts().unwrap()[0].kind, "setGroup");
    let _ = b_tag;
}

#[test]
fn concurrent_renames_keep_the_local_name_and_report_a_conflict() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    let a_group = a.create_group(GroupKind::Collection, "Draft").unwrap();
    sync(&mut a, &mut b, &mut relay);
    let b_group = b.snapshot("", Area::All).unwrap().collections[0].id;
    a.rename_group(GroupKind::Collection, a_group, "Thesis")
        .unwrap();
    b.rename_group(GroupKind::Collection, b_group, "Paper")
        .unwrap();
    sync(&mut a, &mut b, &mut relay);
    exchange_metadata(&mut a, &mut relay).unwrap();
    assert_eq!(names(&a, GroupKind::Collection)[0].0, "Thesis");
    assert_eq!(names(&b, GroupKind::Collection)[0].0, "Paper");
    let conflict = &b.metadata_conflicts().unwrap()[0];
    assert_eq!(conflict.group.as_ref().unwrap().name, "Thesis");
    assert_eq!(conflict.local_group.as_ref().unwrap().name, "Paper");
    assert_eq!(a.metadata_conflicts().unwrap().len(), 1);
}

const RECT: [f64; 8] = [0.1, 0.1, 0.4, 0.1, 0.1, 0.2, 0.4, 0.2];

fn only_pdf(library: &Library) -> i64 {
    library.detail(only_item(library)).unwrap().attachments[0].id
}

#[test]
fn highlights_and_notes_sync_by_pdf_hash() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    a.import_pdf(&temp.path().join("North Star.pdf"), None)
        .unwrap();
    let a_pdf = only_pdf(&a);
    let mark = a
        .create_annotation(a_pdf, 1, "North Star", "first note", vec![RECT])
        .unwrap();
    sync(&mut a, &mut b, &mut relay);
    let b_pdf = only_pdf(&b);
    let state = b.reader_state(b_pdf).unwrap();
    assert_eq!(state.annotations.len(), 1);
    assert_eq!(state.annotations[0].id, mark.id);
    assert_eq!(state.annotations[0].quads, vec![RECT]);
    assert_eq!(state.annotations[0].note, "first note");

    b.update_annotation(b_pdf, &mark.id, "edited on B").unwrap();
    sync(&mut b, &mut a, &mut relay);
    assert_eq!(
        a.reader_state(a_pdf).unwrap().annotations[0].note,
        "edited on B"
    );

    a.delete_annotation(a_pdf, &mark.id).unwrap();
    sync(&mut a, &mut b, &mut relay);
    assert!(b.reader_state(b_pdf).unwrap().annotations.is_empty());
    assert!(a.metadata_conflicts().unwrap().is_empty());
    assert!(b.metadata_conflicts().unwrap().is_empty());
}

#[test]
fn concurrent_note_edits_keep_each_local_note_as_a_conflict() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    a.import_pdf(&temp.path().join("North Star.pdf"), None)
        .unwrap();
    let a_pdf = only_pdf(&a);
    let mark = a
        .create_annotation(a_pdf, 1, "Star", "", vec![RECT])
        .unwrap();
    sync(&mut a, &mut b, &mut relay);
    let b_pdf = only_pdf(&b);
    a.update_annotation(a_pdf, &mark.id, "A's view").unwrap();
    b.update_annotation(b_pdf, &mark.id, "B's view").unwrap();
    sync(&mut a, &mut b, &mut relay);
    assert_eq!(
        b.reader_state(b_pdf).unwrap().annotations[0].note,
        "B's view"
    );
    let conflict = &b.metadata_conflicts().unwrap()[0];
    assert_eq!(conflict.kind, "editNote");
    assert_eq!(conflict.note.as_deref(), Some("A's view"));
    assert_eq!(conflict.local_note.as_deref(), Some("B's view"));
}

#[test]
fn resolving_a_conflict_converges_both_replicas() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    let a_group = a.create_group(GroupKind::Collection, "Draft").unwrap();
    a.import_pdf(&temp.path().join("North Star.pdf"), None)
        .unwrap();
    let a_pdf = only_pdf(&a);
    let mark = a
        .create_annotation(a_pdf, 1, "Star", "", vec![RECT])
        .unwrap();
    sync(&mut a, &mut b, &mut relay);
    let b_group = b.snapshot("", Area::All).unwrap().collections[0].id;
    let b_pdf = only_pdf(&b);
    a.rename_group(GroupKind::Collection, a_group, "Thesis")
        .unwrap();
    b.rename_group(GroupKind::Collection, b_group, "Paper")
        .unwrap();
    a.update_annotation(a_pdf, &mark.id, "A note").unwrap();
    b.update_annotation(b_pdf, &mark.id, "B note").unwrap();
    sync(&mut a, &mut b, &mut relay);
    exchange_metadata(&mut a, &mut relay).unwrap();

    // B adopts A's name but keeps its own note; A then just dismisses.
    for conflict in b.metadata_conflicts().unwrap() {
        b.resolve_conflict(&conflict.operation_id, conflict.kind == "setGroup")
            .unwrap();
    }
    assert!(b.metadata_conflicts().unwrap().is_empty());
    assert_eq!(names(&b, GroupKind::Collection)[0].0, "Thesis");
    exchange_metadata(&mut b, &mut relay).unwrap();
    let report = exchange_metadata(&mut a, &mut relay).unwrap();
    assert_eq!(report.conflicts, 0);
    // B's decisions supersede the conflicts its earlier edits caused on A.
    assert!(a.metadata_conflicts().unwrap().is_empty());
    sync(&mut a, &mut b, &mut relay);
    assert_eq!(names(&a, GroupKind::Collection)[0].0, "Thesis");
    assert_eq!(a.reader_state(a_pdf).unwrap().annotations[0].note, "B note");
    assert_eq!(b.reader_state(b_pdf).unwrap().annotations[0].note, "B note");
    assert!(a.metadata_conflicts().unwrap().is_empty());
    assert!(b.metadata_conflicts().unwrap().is_empty());
    assert!(b.resolve_conflict("missing", true).is_err());
}

#[test]
fn a_peer_decision_arriving_with_its_earlier_edit_reports_no_conflict() {
    let temp = tempdir().unwrap();
    let (mut a, mut b, mut relay) = replicas(temp.path());
    let a_tag = a.create_group(GroupKind::Tag, "Draft").unwrap();
    sync(&mut a, &mut b, &mut relay);
    let b_tag = b.snapshot("", Area::All).unwrap().tags[0].id;
    a.rename_group(GroupKind::Tag, a_tag, "Thesis").unwrap();
    exchange_metadata(&mut a, &mut relay).unwrap();
    b.rename_group(GroupKind::Tag, b_tag, "Paper").unwrap();
    exchange_metadata(&mut b, &mut relay).unwrap();
    let conflict = b.metadata_conflicts().unwrap().remove(0);
    b.resolve_conflict(&conflict.operation_id, true).unwrap();
    exchange_metadata(&mut b, &mut relay).unwrap();

    // A gets B's rename and B's decision in separate packets of one exchange.
    let report = exchange_metadata(&mut a, &mut relay).unwrap();
    assert_eq!(report.conflicts, 0);
    assert!(a.metadata_conflicts().unwrap().is_empty());
    assert_eq!(names(&a, GroupKind::Tag)[0].0, "Thesis");
    assert_eq!(names(&b, GroupKind::Tag)[0].0, "Thesis");
}
