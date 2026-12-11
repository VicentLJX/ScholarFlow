use scholarflow::{Area, GroupKind, ImportStatus, Library, Metadata};
use std::{fs, path::Path};
use tempfile::tempdir;

const PRIMARY: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");
const EXTRA: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - Tidal Notes.pdf");

fn source(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn identical_bytes_find_the_original_managed_attachment() {
    let dir = tempdir().unwrap();
    let main = source(dir.path(), "North Star.pdf", PRIMARY);
    let copy = source(dir.path(), "Different name.pdf", PRIMARY);
    let mut library = Library::open(&dir.path().join("data")).unwrap();

    let first = library.import_pdf(&main, None).unwrap();
    assert_eq!(first.status, ImportStatus::Imported);
    fs::remove_file(main).unwrap();

    let duplicate = library.import_pdf(&copy, None).unwrap();
    assert_eq!(duplicate.status, ImportStatus::Duplicate);
    assert_eq!(duplicate.item_id, first.item_id);
    let detail = library.detail(first.item_id).unwrap();
    assert_eq!(detail.metadata.title, "North Star");
    assert_eq!(detail.attachments.len(), 1);
    let attachment = &detail.attachments[0];
    assert_eq!(library.read_pdf(attachment.id).unwrap(), PRIMARY);
    assert_eq!(library.snapshot("", Area::All).unwrap().total, 1);

    fs::remove_file(library.pdf_path(attachment.id).unwrap()).unwrap();
    assert!(library.read_pdf(attachment.id).is_err());
    assert_eq!(
        library.import_pdf(&copy, None).unwrap().status,
        ImportStatus::Duplicate
    );
    assert_eq!(library.read_pdf(attachment.id).unwrap(), PRIMARY);
}

#[test]
fn a_reopened_library_retains_edits_favorites_collections_and_tags() {
    let dir = tempdir().unwrap();
    let data = dir.path().join("data");
    let pdf = source(dir.path(), "原始文献.pdf", PRIMARY);
    let mut library = Library::open(&data).unwrap();
    let item = library.import_pdf(&pdf, None).unwrap().item_id;
    let collection = library
        .create_group(GroupKind::Collection, "海洋感知")
        .unwrap();
    let tag = library.create_group(GroupKind::Tag, "阅读队列").unwrap();
    library
        .set_group(item, GroupKind::Collection, collection, true)
        .unwrap();
    library.set_group(item, GroupKind::Tag, tag, true).unwrap();
    library.set_favorite(item, true).unwrap();
    let metadata = Metadata {
        title: "多传感器融合".into(),
        authors: "Ada Lovelace".into(),
        year: Some(2026),
        publication: "离线研究笔记".into(),
        doi: "10.0000/synthetic-fixture".into(),
        abstract_text: "测试摘要 100%".into(),
    };
    library.update_metadata(item, metadata.clone()).unwrap();
    drop(library);

    let reopened = Library::open(&data).unwrap();
    assert_eq!(reopened.detail(item).unwrap().metadata, metadata);
    for area in [
        Area::All,
        Area::Favorites,
        Area::Collection { id: collection },
        Area::Tag { id: tag },
    ] {
        assert_eq!(reopened.snapshot("ada", area).unwrap().items[0].id, item);
    }
    assert_eq!(reopened.snapshot("传感", Area::All).unwrap().items.len(), 1);
    assert_eq!(reopened.snapshot("%", Area::All).unwrap().items.len(), 1);
    assert!(reopened.snapshot("_", Area::All).unwrap().items.is_empty());
}

#[test]
fn a_secondary_pdf_can_be_detached_and_reimported_without_touching_sources() {
    let dir = tempdir().unwrap();
    let main = source(dir.path(), "First.pdf", PRIMARY);
    let secondary = source(dir.path(), "Appendix.pdf", EXTRA);
    let mut library = Library::open(&dir.path().join("data")).unwrap();
    let item = library.import_pdf(&main, None).unwrap().item_id;
    let extra = library.import_pdf(&secondary, Some(item)).unwrap();
    assert_eq!(extra.item_id, item);
    assert_eq!(library.detail(item).unwrap().attachments.len(), 2);
    library.remove_attachment(extra.attachment_id).unwrap();
    assert!(library.read_pdf(extra.attachment_id).is_err());
    assert_eq!(library.detail(item).unwrap().attachments.len(), 1);
    assert_eq!(fs::read(&secondary).unwrap(), EXTRA);
    assert_eq!(
        library.import_pdf(&secondary, Some(item)).unwrap().status,
        ImportStatus::Imported
    );
}

#[test]
fn rejected_imports_and_invalid_metadata_do_not_change_the_library() {
    let dir = tempdir().unwrap();
    let invalid = source(dir.path(), "Not really.pdf", b"Hello");
    let valid = source(dir.path(), "Valid.pdf", PRIMARY);
    let mut library = Library::open(&dir.path().join("data")).unwrap();
    assert!(library.import_pdf(&invalid, None).is_err());
    assert!(library.import_pdf(&valid, Some(482)).is_err());
    assert_eq!(library.snapshot("", Area::All).unwrap().total, 0);
    let item = library.import_pdf(&valid, None).unwrap().item_id;
    assert!(library
        .update_metadata(
            item,
            Metadata {
                title: " ".into(),
                ..Metadata::default()
            }
        )
        .is_err());
    assert!(library
        .update_metadata(
            item,
            Metadata {
                title: "Valid".into(),
                year: Some(10000),
                ..Metadata::default()
            }
        )
        .is_err());
    assert_eq!(library.detail(item).unwrap().metadata.title, "Valid");
}

#[test]
fn removing_a_group_does_not_remove_its_documents() {
    let dir = tempdir().unwrap();
    let path = source(dir.path(), "Primary.pdf", PRIMARY);
    let mut library = Library::open(&dir.path().join("data")).unwrap();
    let item = library.import_pdf(&path, None).unwrap().item_id;
    let id = library
        .create_group(GroupKind::Collection, "第一组")
        .unwrap();
    library
        .set_group(item, GroupKind::Collection, id, true)
        .unwrap();
    library
        .rename_group(GroupKind::Collection, id, "阅读清单")
        .unwrap();
    assert_eq!(
        library.detail(item).unwrap().collections[0].name,
        "阅读清单"
    );
    library.remove_group(GroupKind::Collection, id).unwrap();
    assert!(library.detail(item).unwrap().collections.is_empty());
    assert_eq!(library.snapshot("", Area::All).unwrap().total, 1);
    assert!(
        library
            .create_group(GroupKind::Collection, "新的收藏夹")
            .unwrap()
            > id
    );
}

#[test]
fn export_preserves_existing_files_and_returns_the_original_pdf() {
    let dir = tempdir().unwrap();
    let original = source(dir.path(), "Original.pdf", PRIMARY);
    let output = source(dir.path(), "Occupied.pdf", b"Keep me");
    let mut library = Library::open(&dir.path().join("data")).unwrap();
    let file = library.import_pdf(&original, None).unwrap();
    assert!(library.export_pdf(file.attachment_id, &output).is_err());
    assert_eq!(fs::read(output).unwrap(), b"Keep me");
    let output = dir.path().join("Export.pdf");
    library.export_pdf(file.attachment_id, &output).unwrap();
    assert_eq!(fs::read(output).unwrap(), PRIMARY);
    assert_eq!(fs::read(original).unwrap(), PRIMARY);
}
