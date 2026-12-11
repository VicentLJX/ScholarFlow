use scholarflow::{Area, Library, Metadata, ReadingOffset};
use std::{fs, path::Path};
use tempfile::tempdir;

const SAMPLE: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");
const SAMPLE_OTHER: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - Tidal Notes.pdf");

fn import(library: &mut Library, root: &Path, name: &str, bytes: &[u8]) -> (i64, i64) {
    let path = root.join(name);
    fs::write(&path, bytes).unwrap();
    let result = library.import_pdf(&path, None).unwrap();
    (result.item_id, result.attachment_id)
}

#[test]
fn pdf_ranges_read_exact_bytes_and_reject_invalid_ranges() {
    let dir = tempdir().unwrap();
    let mut library = Library::open(&dir.path().join("library")).unwrap();
    let (_, id) = import(&mut library, dir.path(), "Example.pdf", SAMPLE);
    assert_eq!(library.read_pdf_range(id, 8, 7).unwrap(), &SAMPLE[8..15]);
    assert_eq!(
        library
            .read_pdf_range(id, SAMPLE.len() as u64 - 2, 2)
            .unwrap(),
        &SAMPLE[SAMPLE.len() - 2..]
    );
    for (offset, length) in [
        (0, 0),
        (0, 512 * 1024 + 1),
        (u64::MAX, 2),
        (SAMPLE.len() as u64 - 1, 2),
    ] {
        assert!(library.read_pdf_range(id, offset, length).is_err());
    }
}

#[test]
fn reading_state_is_persistent_scoped_by_content_and_survives_reattachment() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("library");
    let mut library = Library::open(&root).unwrap();
    let (item, id) = import(&mut library, dir.path(), "Example.pdf", SAMPLE);
    let (_, other_id) = import(&mut library, dir.path(), "Other.pdf", SAMPLE_OTHER);
    let rect = [0.1, 0.2, 0.4, 0.2, 0.4, 0.5, 0.1, 0.5];
    library.save_reading_progress(id, 2, Some(1.25)).unwrap();
    let mark = library
        .create_annotation(id, 2, "Selected words", "Note", vec![rect])
        .unwrap();
    assert!(library
        .update_annotation(other_id, &mark.id, "wrong PDF")
        .is_err());
    assert!(library.save_reading_progress(id, 0, Some(0.5)).is_err());
    assert!(library
        .create_annotation(id, 2, "Outside", "", vec![[1.1; 8]])
        .is_err());
    drop(library);

    let mut library = Library::open(&root).unwrap();
    let state = library.reader_state(id).unwrap();
    assert_eq!(state.page, 2);
    assert_eq!(state.zoom, Some(1.25));
    assert_eq!(state.annotations[0].quads, vec![rect]);
    assert!(library
        .reader_state(other_id)
        .unwrap()
        .annotations
        .is_empty());

    library.remove_attachment(id).unwrap();
    assert!(library.reader_state(id).is_err());
    let source = dir.path().join("Example.pdf");
    let again = library
        .import_pdf(&source, Some(item))
        .unwrap()
        .attachment_id;
    assert_ne!(again, id);
    assert_eq!(
        library.reader_state(again).unwrap().annotations[0].id,
        mark.id
    );
    library
        .update_annotation(again, &mark.id, "Updated")
        .unwrap();
    assert_eq!(
        library.reader_state(again).unwrap().annotations[0].note,
        "Updated"
    );
    library.delete_annotation(again, &mark.id).unwrap();
    assert!(library.reader_state(again).unwrap().annotations.is_empty());
}

#[test]
fn reading_offset_upgrades_old_libraries_and_survives_restart() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("library");
    let mut library = Library::open(&root).unwrap();
    let (_, id) = import(&mut library, dir.path(), "Example.pdf", SAMPLE);
    let (_, other) = import(&mut library, dir.path(), "Other.pdf", SAMPLE_OTHER);
    library.save_reading_progress(id, 2, Some(1.25)).unwrap();
    drop(library);

    // Recreate the exact v8 table shape while keeping its existing row.
    let db = rusqlite::Connection::open(root.join("library.sqlite3")).unwrap();
    db.execute_batch(
        "ALTER TABLE reading_progress DROP COLUMN position_json; PRAGMA user_version=8;",
    )
    .unwrap();
    drop(db);

    let library = Library::open(&root).unwrap();
    assert_eq!(library.reader_state(id).unwrap().page, 2);
    assert_eq!(library.reader_state(id).unwrap().position, None);
    let position = ReadingOffset { x: 0.42, y: 0.63 };
    library
        .save_reading_position(id, 2, Some(1.25), Some(position))
        .unwrap();
    assert!(library
        .save_reading_position(id, 2, None, Some(ReadingOffset { x: 0.5, y: 1.1 }))
        .is_err());
    drop(library);

    let library = Library::open(&root).unwrap();
    assert_eq!(library.reader_state(id).unwrap().position, Some(position));
    assert_eq!(library.reader_state(other).unwrap().position, None);
    library.save_reading_progress(id, 1, None).unwrap();
    assert_eq!(library.reader_state(id).unwrap().position, None);
}

#[test]
fn version_one_books_are_indexed_on_upgrade_and_index_tracks_edits() {
    let dir = tempdir().unwrap();
    let sqlite = dir.path().join("library.sqlite3");
    let connection = rusqlite::Connection::open(&sqlite).unwrap();
    connection
        .execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    connection.execute("INSERT INTO items(title, authors, year) VALUES ('船舶感知试验', 'Ada Lovelace', 2026), ('Different legacy entry', '', NULL)", []).unwrap();
    drop(connection);

    let library = Library::open(dir.path()).unwrap();
    for term in ["船舶感", "感知", "lovelace", "2026"] {
        assert_eq!(library.snapshot(term, Area::All).unwrap().items[0].id, 1);
    }
    assert!(library
        .snapshot("\"OR *", Area::All)
        .unwrap()
        .items
        .is_empty());
    library
        .update_metadata(
            1,
            Metadata {
                title: "新书名试验".into(),
                ..Metadata::default()
            },
        )
        .unwrap();
    assert!(library
        .snapshot("船舶感", Area::All)
        .unwrap()
        .items
        .is_empty());
    assert_eq!(
        library.snapshot("新书名", Area::All).unwrap().items.len(),
        1
    );

    let connection = rusqlite::Connection::open(&sqlite).unwrap();
    let (version, id): (i64, String) = connection
        .query_row(
            "SELECT (SELECT user_version FROM pragma_user_version), uuid FROM items WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(version >= 2);
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "4");
    connection
        .execute("INSERT INTO items(title) VALUES ('another')", [])
        .unwrap();
    let generated: String = connection
        .query_row("SELECT uuid FROM items WHERE id = 3", [], |row| row.get(0))
        .unwrap();
    assert_ne!(generated, id);
    assert_eq!(
        connection
            .query_row("SELECT count(DISTINCT uuid) FROM items", [], |row| row
                .get::<_, i64>(0),)
            .unwrap(),
        3
    );
    drop(connection);
    drop(library);
    let connection = rusqlite::Connection::open(sqlite).unwrap();
    assert_eq!(
        connection
            .query_row("SELECT uuid FROM items WHERE id = 1", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        id
    );
}
