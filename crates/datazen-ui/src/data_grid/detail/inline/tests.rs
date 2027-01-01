use crate::{components::data_table::detail_panel::OwnedValue, data_grid::DataGrid};
use datazen_ui_api::{
    NativeCellCopyKind::{Null, Text, Unsupported},
    NativeTablePage, NativeTableRowCount, TablePage,
};

fn grid() -> DataGrid {
    let mut grid = DataGrid::new();
    grid.load_native_table_page_owned(NativeTablePage {
        page: TablePage {
            table: "customers".into(),
            columns: ["id", "note", "unproven"].map(str::to_owned).to_vec(),
            rows: [
                ["key-1", "prior", "raw"],
                ["key-2", "", "raw"],
                ["key-3", "", "raw"],
            ]
            .map(|row| row.map(str::to_owned).to_vec())
            .to_vec(),
            page: 0,
            page_size: 25,
            total_rows: 3,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: None,
        },
        column_types: vec!["TEXT".into(); 3],
        primitive_identity_proven: false,
        bounded_offset: false,
        applied_plan: None,
        row_count: NativeTableRowCount::Exact(3),
        cell_copy_kinds: vec![
            vec![Text, Text, Unsupported],
            vec![Text, Text, Unsupported],
            vec![Text, Null, Unsupported],
        ],
    });
    grid.set_editable(true);
    grid
}

#[test]
fn real_text_empty_and_sql_null_have_distinct_originals_and_drafts() {
    let mut grid = grid();
    grid.select(1, 1);
    let (_, revision) = grid.detail_row_owner().unwrap();
    assert_eq!(
        grid.owned_inline_text_source(1, revision, 1),
        Some(Some(""))
    );
    assert!(grid.stage_owned_inline_text(1, revision, 1, "note", Some(""), String::new()));
    assert!(grid.commit_batch().is_none());
    assert!(!grid.is_table_null(1, 1));

    grid.select(2, 1);
    let (_, revision) = grid.detail_row_owner().unwrap();
    assert_eq!(grid.owned_inline_text_source(2, revision, 1), Some(None));
    assert!(grid.stage_owned_inline_text(2, revision, 1, "note", None, String::new()));
    assert!(grid.commit_batch().is_none());
    assert!(grid.is_table_null(2, 1));
    assert!(grid.stage_owned_inline_text(2, revision, 1, "note", None, "first\nsecond".into()));
    assert!(matches!(
        grid.detail_value(2, 1),
        OwnedValue::StagedText("first\nsecond")
    ));

    grid.select(0, 1);
    let (_, revision) = grid.detail_row_owner().unwrap();
    assert!(grid.stage_owned_inline_text(0, revision, 1, "note", Some("prior"), String::new()));
    assert!(matches!(grid.detail_value(0, 1), OwnedValue::StagedNull));
    assert!(grid.is_table_null(0, 1));

    let batch = grid.commit_batch().unwrap();
    assert_eq!(batch.rows.len(), 2);
    let clear = batch.rows.iter().find(|row| row.index == 0).unwrap();
    let filled = batch.rows.iter().find(|row| row.index == 2).unwrap();
    assert_eq!(clear.identity, [("id".to_owned(), "key-1".to_owned())]);
    assert_eq!(
        clear.changes,
        [("note".to_owned(), Some("prior".to_owned()), None)]
    );
    assert_eq!(filled.identity, [("id".to_owned(), "key-3".to_owned())]);
    assert_eq!(
        filled.changes,
        [("note".to_owned(), None, Some("first\nsecond".to_owned()))]
    );
}

#[test]
fn text_editor_rejects_read_only_primary_key_unproven_stale_and_changed_source() {
    let mut grid = grid();
    grid.select(0, 1);
    let (_, revision) = grid.detail_row_owner().unwrap();
    assert!(grid.owned_inline_text_source(0, revision, 0).is_none());
    assert!(grid.owned_inline_text_source(0, revision, 2).is_none());
    for (name, original, replacement) in [
        ("wrong", Some("prior"), "new".to_owned()),
        ("note", None, "new".to_owned()),
        ("note", Some("wrong"), "new".to_owned()),
        ("note", Some("prior"), "NUL\0".to_owned()),
        ("note", Some("prior"), "x".repeat(16 * 1024 + 1)),
    ] {
        assert!(!grid.stage_owned_inline_text(0, revision, 1, name, original, replacement));
    }
    grid.set_editable(false);
    assert!(grid.owned_inline_text_source(0, revision, 1).is_none());
    grid.set_editable(true);
    grid.select(1, 1);
    assert!(!grid.stage_owned_inline_text(0, revision, 1, "note", Some("prior"), "stale".into()));
    grid.select(0, 1);
    let (_, current) = grid.detail_row_owner().unwrap();
    assert_ne!(current, revision);
    assert!(!grid.stage_owned_inline_text(0, revision, 1, "note", Some("prior"), "stale".into()));
    assert!(grid.commit_batch().is_none());
    assert!(grid.stage_owned_inline_text(0, current, 1, "note", Some("prior"), "valid".into()));
    assert!(!grid.stage_owned_inline_text(0, current, 1, "note", Some("prior"), "replayed".into()));
}
