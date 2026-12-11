use scholarflow::{
    research_matrix::{EvidenceDraft, FieldEvidence, MatrixDraft, SaveOutcome},
    Library,
};
use std::{collections::BTreeMap, fs};
use tempfile::tempdir;

#[test]
fn verified_extractions_survive_restart_and_export_filtered_rows_without_formulas() {
    let tmp = tempdir().unwrap();
    let pdf = tmp.path().join("sample.pdf");
    fs::write(
        &pdf,
        include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf"),
    )
    .unwrap();
    let root = tmp.path().join("library");
    let mut library = Library::open(&root).unwrap();
    let imported = library.import_pdf(&pdf, None).unwrap();
    let mut draft = MatrixDraft {
        attachment_id: imported.attachment_id,
        page: 1,
        excerpt: "Synthetic\n ScholarFlow fixture.".into(),
        quote: "ScholarFlow fixture.".into(),
        fields: BTreeMap::from([
            ("方法".into(), "=unsafe spreadsheet formula".into()),
            ("自定义字段".into(), "复测".into()),
        ]),
        evidence: Vec::new(),
    };
    library.save_matrix_entry(&draft).unwrap();
    draft.fields = BTreeMap::from([("方法".into(), "second extraction".into())]);
    library.save_matrix_entry(&draft).unwrap();
    draft.quote = "A fabricated quote".into();
    assert!(library.save_matrix_entry(&draft).is_err());
    drop(library);

    let library = Library::open(&root).unwrap();
    let rows = library.matrix_entries().unwrap();
    assert_eq!(rows.len(), 2);
    let row = &rows[1];
    assert_eq!(row.item_id, imported.item_id);
    assert_eq!(row.page, 1);
    assert_eq!(row.fields["自定义字段"], "复测");
    let csv = tmp.path().join("matrix.csv");
    library
        .export_matrix(&csv, &[row.id], &["方法".into()])
        .unwrap();
    let data = fs::read_to_string(&csv).unwrap();
    assert!(data.contains("'=unsafe spreadsheet formula"));
    assert!(!data.contains("复测"));
    assert!(!data.contains("second extraction"));
    assert!(library
        .export_matrix(&csv, &[row.id], &["方法".into()])
        .is_err());
    let backup = library.create_backup(tmp.path()).unwrap();
    let restore_root = tmp.path().join("restore");
    fs::create_dir(&restore_root).unwrap();
    let restored = scholarflow::backup::restore_backup(&backup.path, &restore_root).unwrap();
    assert_eq!(
        Library::open(&restored.path)
            .unwrap()
            .matrix_entries()
            .unwrap()
            .len(),
        2
    );
    library.remove_attachment(imported.attachment_id).unwrap();
    assert!(library.matrix_entries().unwrap().is_empty());
}

#[test]
fn whole_document_extractions_keep_verified_evidence_per_field() {
    let tmp = tempdir().unwrap();
    let pdf = tmp.path().join("sample.pdf");
    fs::write(
        &pdf,
        include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf"),
    )
    .unwrap();
    let mut library = Library::open(&tmp.path().join("library")).unwrap();
    let imported = library.import_pdf(&pdf, None).unwrap();
    let evidence = |field: &str, page, excerpt: &str, quote: &str| EvidenceDraft {
        field: field.into(),
        page,
        excerpt: excerpt.into(),
        quote: quote.into(),
    };
    let draft = |evidence: Vec<EvidenceDraft>| MatrixDraft {
        attachment_id: imported.attachment_id,
        page: 1,
        excerpt: "North Star - local library sample".into(),
        quote: "local library sample".into(),
        fields: BTreeMap::from([
            ("方法".into(), "Synthetic fixture".into()),
            ("结果".into(), "Preview on page two".into()),
        ]),
        evidence,
    };
    let page_one = "North Star - local library sample";
    let page_two = "Attachment preview -\n page two";

    for invalid in [
        vec![evidence("方法", 2, page_two, "fabricated preview")],
        vec![evidence("未知字段", 1, page_one, "local library")],
        vec![
            evidence("方法", 1, page_one, "local library"),
            evidence("方法", 2, page_two, "page two"),
        ],
        vec![evidence("结果", 0, page_two, "page two")],
    ] {
        assert!(library.save_matrix_entry(&draft(invalid)).is_err());
    }
    library
        .save_matrix_entry(&draft(vec![
            evidence("方法", 1, page_one, "local library"),
            evidence("结果", 2, page_two, "preview - page two"),
        ]))
        .unwrap();
    drop(library);

    let library = Library::open(&tmp.path().join("library")).unwrap();
    let rows = library.matrix_entries().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].evidence,
        [
            FieldEvidence {
                field: "方法".into(),
                page: 1,
                quote: "local library".into()
            },
            FieldEvidence {
                field: "结果".into(),
                page: 2,
                quote: "preview - page two".into()
            },
        ]
    );
    let csv = tmp.path().join("evidence.csv");
    library
        .export_matrix(&csv, &[rows[0].id], &["结果".into()])
        .unwrap();
    let data = fs::read_to_string(&csv).unwrap();
    assert!(data.contains("\"字段证据\""));
    assert!(data.contains("结果（第 2 页）：preview - page two"));
    assert!(!data.contains("方法（第 1 页）"));
}

#[test]
fn repeated_whole_document_extractions_update_one_row_per_pdf() {
    let tmp = tempdir().unwrap();
    let pdf = tmp.path().join("sample.pdf");
    fs::write(
        &pdf,
        include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf"),
    )
    .unwrap();
    let root = tmp.path().join("library");
    let mut library = Library::open(&root).unwrap();
    let imported = library.import_pdf(&pdf, None).unwrap();
    let page_one = "North Star - local library sample";
    let page_two = "Attachment preview - page two";
    let whole = |fields: &[(&str, &str, u32, &str)]| MatrixDraft {
        attachment_id: imported.attachment_id,
        page: fields[0].2,
        excerpt: if fields[0].2 == 1 { page_one } else { page_two }.into(),
        quote: fields[0].3.into(),
        fields: fields
            .iter()
            .map(|(name, value, ..)| (name.to_string(), value.to_string()))
            .collect(),
        evidence: fields
            .iter()
            .map(|(name, _, page, quote)| EvidenceDraft {
                field: name.to_string(),
                page: *page,
                excerpt: if *page == 1 { page_one } else { page_two }.into(),
                quote: quote.to_string(),
            })
            .collect(),
    };
    let first = whole(&[
        ("方法", "old method", 1, "local library"),
        ("结果", "old result", 2, "page two"),
    ]);
    assert_eq!(
        library.save_matrix_entry(&first).unwrap(),
        SaveOutcome::Created
    );
    // An older duplicate row, as left by the first batch version, is folded in on the next save.
    rusqlite::Connection::open(root.join("library.sqlite3"))
        .unwrap()
        .execute(
            "INSERT INTO ai_matrix_entries(attachment_id, page, quote, fields_json, evidence_json)
             SELECT attachment_id, page, quote, '{\"数据集\":\"duplicate\"}',
                    '[{\"field\":\"数据集\",\"page\":1,\"quote\":\"North Star\"}]'
             FROM ai_matrix_entries",
            [],
        )
        .unwrap();
    let selection = MatrixDraft {
        attachment_id: imported.attachment_id,
        page: 2,
        excerpt: page_two.into(),
        quote: "Attachment preview".into(),
        fields: BTreeMap::from([("方法".into(), "selection".into())]),
        evidence: Vec::new(),
    };
    assert_eq!(
        library.save_matrix_entry(&selection).unwrap(),
        SaveOutcome::Created
    );
    let again = whole(&[("结果", "new result", 1, "library sample")]);
    assert_eq!(
        library.save_matrix_entry(&again).unwrap(),
        SaveOutcome::Updated
    );
    drop(library);

    let rows = Library::open(&root).unwrap().matrix_entries().unwrap();
    assert_eq!(
        rows.len(),
        2,
        "one whole-document row plus the selection row"
    );
    let merged = rows.iter().find(|row| !row.evidence.is_empty()).unwrap();
    assert_eq!(
        merged.fields,
        BTreeMap::from([
            ("方法".into(), "old method".into()),
            ("数据集".into(), "duplicate".into()),
            ("结果".into(), "new result".into()),
        ])
    );
    assert_eq!((merged.page, merged.quote.as_str()), (1, "library sample"));
    assert_eq!(merged.evidence[0].field, "结果");
    assert_eq!(merged.evidence[0].page, 1);
    assert_eq!(merged.evidence.len(), 3);
    let plain = rows.iter().find(|row| row.evidence.is_empty()).unwrap();
    assert_eq!(plain.fields["方法"], "selection");
}
