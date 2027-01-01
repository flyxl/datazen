use super::*;
use datazen_ui_api::{
    NativeCellCopyKind::{Null, Text},
    NativeTablePage, NativeTableRowCount, TablePage,
};

fn grid() -> DataGrid {
    let mut grid = DataGrid::new();
    grid.load_native_table_page_owned(NativeTablePage {
        page: TablePage {
            table: "customers".to_owned(),
            columns: ["id", "note", "other"].map(str::to_owned).to_vec(),
            rows: [
                ["key-1", "prior", "a"],
                ["key-2", "", "b"],
                ["key-3", "", "c"],
            ]
            .map(|row| row.map(str::to_owned).to_vec())
            .to_vec(),
            page: 0,
            page_size: 25,
            total_rows: 3,
            sort: None,
            filter: None,
            primary_key: vec!["id".to_owned()],
            read_only: None,
        },
        column_types: vec!["TEXT".to_owned(); 3],
        primitive_identity_proven: true,
        bounded_offset: false,
        applied_plan: None,
        row_count: NativeTableRowCount::Exact(3),
        cell_copy_kinds: vec![
            vec![Text, Text, Text],
            vec![Text, Text, Text],
            vec![Text, Null, Text],
        ],
    });
    grid.set_editable(true);
    grid
}

fn select_pair(grid: &mut DataGrid, first: u32, last: u32) -> TableDetailRow {
    grid.select_row(first);
    grid.select_row_with_modifiers(last, true, false);
    let owner = grid.table_detail_row().unwrap();
    assert_eq!(owner.row, last);
    assert_eq!(owner.count, 2);
    assert!(owner.anchored);
    assert!(grid.detail_row_owner().is_none());
    owner
}

#[test]
fn bulk_text_stages_exact_noncontiguous_original_identities() {
    let mut grid = grid();
    let owner = select_pair(&mut grid, 0, 2);
    assert!(grid.detail_inline_keys_valid(owner.row, owner.revision));
    assert_eq!(
        grid.owned_inline_text_source(2, owner.revision, 1),
        Some(None)
    );
    assert!(grid
        .owned_inline_text_source(2, owner.revision, 0)
        .is_none());
    assert!(grid.stage_owned_inline_text(2, owner.revision, 1, "note", None, "bulk".to_owned()));
    let batch = grid.commit_batch().unwrap();
    assert_eq!(batch.rows.len(), 2);
    assert!(batch.requires_typed_page);
    assert_eq!(batch.rows[0].index, 0);
    assert_eq!(
        batch.rows[0].identity,
        [("id".to_owned(), "key-1".to_owned())]
    );
    assert_eq!(
        batch.rows[0].changes,
        [(
            "note".to_owned(),
            Some("prior".to_owned()),
            Some("bulk".to_owned())
        )]
    );
    assert_eq!(batch.rows[1].index, 2);
    assert_eq!(
        batch.rows[1].identity,
        [("id".to_owned(), "key-3".to_owned())]
    );
    assert_eq!(
        batch.rows[1].changes,
        [("note".to_owned(), None, Some("bulk".to_owned()))]
    );
    assert!(matches!(
        grid.detail_value(2, 1),
        OwnedValue::StagedText("bulk")
    ));
    assert!(matches!(grid.detail_value(1, 1), OwnedValue::Text("")));
}

#[test]
fn clear_and_unchanged_representatives_preserve_empty_and_sql_null() {
    let mut first = grid();
    let owner = select_pair(&mut first, 2, 0);
    assert!(first.stage_owned_inline_text(
        0,
        owner.revision,
        1,
        "note",
        Some("prior"),
        String::new()
    ));
    let batch = first.commit_batch().unwrap();
    assert_eq!(batch.rows.len(), 1);
    assert_eq!(batch.rows[0].index, 0);
    assert_eq!(
        batch.rows[0].changes,
        [("note".to_owned(), Some("prior".to_owned()), None)]
    );
    assert!(matches!(first.detail_value(0, 1), OwnedValue::StagedNull));
    assert!(matches!(first.detail_value(1, 1), OwnedValue::Text("")));
    assert!(matches!(first.detail_value(2, 1), OwnedValue::Null));

    let mut second = grid();
    let owner = select_pair(&mut second, 0, 1);
    assert!(second.stage_owned_inline_text(1, owner.revision, 1, "note", Some(""), String::new()));
    assert!(second.commit_batch().is_none());
    assert!(matches!(
        second.detail_value(0, 1),
        OwnedValue::Text("prior")
    ));
}

#[test]
fn selection_membership_and_removed_anchor_invalidate_bulk_input() {
    let mut grid = grid();
    let owner = select_pair(&mut grid, 2, 0);
    grid.toggle_select_all_rows();
    let all = grid.table_detail_row().unwrap();
    assert_eq!((all.row, all.count, all.anchored), (0, 3, false));
    assert_ne!(all.revision, owner.revision);
    assert!(!grid.detail_inline_keys_valid(all.row, all.revision));
    assert!(!grid.stage_owned_inline_text(
        0,
        owner.revision,
        1,
        "note",
        Some("prior"),
        "stale".to_owned()
    ));

    grid.select_row_with_modifiers(1, true, false);
    let removed = grid.table_detail_row().unwrap();
    assert_eq!(
        (removed.row, removed.count, removed.anchored),
        (0, 2, false)
    );
    assert!(grid
        .owned_inline_text_source(removed.row, removed.revision, 1)
        .is_none());
    grid.clear_selection();
    let same = select_pair(&mut grid, 2, 0);
    assert_eq!(same.row, owner.row);
    assert_ne!(same.revision, owner.revision);
    assert!(!grid.stage_owned_inline_text(
        0,
        owner.revision,
        1,
        "note",
        Some("prior"),
        "stale".to_owned()
    ));
    assert!(grid.commit_batch().is_none());
}

#[test]
fn bulk_rejects_unproven_page_and_pending_key() {
    let mut duplicate = grid();
    // Duplicate/NULL/unknown typed keys are refused by Core before the
    // actual read sets its proof bit (including unselected duplicate rows).
    duplicate.primitive_identity_proven = false;
    let owner = select_pair(&mut duplicate, 0, 2);
    assert!(!duplicate.detail_inline_keys_valid(owner.row, owner.revision));
    assert!(!duplicate.stage_owned_inline_text(
        2,
        owner.revision,
        1,
        "note",
        None,
        "bad".to_owned()
    ));
    assert!(duplicate.commit_batch().is_none());

    let mut pending = grid();
    pending.stage_local_value((0, 0), Some("other-key".to_owned()));
    let owner = select_pair(&mut pending, 0, 2);
    assert!(!pending.detail_inline_keys_valid(owner.row, owner.revision));
    assert!(!pending.stage_owned_inline_text(2, owner.revision, 1, "note", None, "bad".to_owned()));
    assert_eq!(pending.commit_batch().unwrap().rows[0].changes.len(), 1);
}

#[test]
fn invalid_selected_member_cannot_partially_stage_and_sibling_draft_survives() {
    let mut grid = grid();
    grid.stage_local_value((0, 1), Some("pending".to_owned()));
    grid.stage_local_value((2, 2), Some("sibling".to_owned()));
    let owner = select_pair(&mut grid, 0, 2);
    assert!(grid.detail_inline_keys_valid(owner.row, owner.revision));
    assert!(grid
        .owned_inline_text_source(2, owner.revision, 1)
        .is_none());
    assert!(!grid.stage_owned_inline_text(2, owner.revision, 1, "note", None, "bad".to_owned()));
    let batch = grid.commit_batch().unwrap();
    assert_eq!(batch.rows.len(), 2);
    assert_eq!(
        batch.rows[0].changes,
        [(
            "note".to_owned(),
            Some("prior".to_owned()),
            Some("pending".to_owned())
        )]
    );
    assert_eq!(
        batch.rows[1].changes,
        [(
            "other".to_owned(),
            Some("c".to_owned()),
            Some("sibling".to_owned())
        )]
    );
    grid.set_editable(false);
    assert!(grid
        .owned_inline_text_source(2, owner.revision, 1)
        .is_none());
}

#[test]
fn copied_draft_keeps_exact_page_requirement_after_ordinary_local_overwrite() {
    let mut grid = grid();
    let owner = select_pair(&mut grid, 0, 2);
    assert!(grid.stage_owned_inline_text(2, owner.revision, 1, "note", None, "copied".to_owned()));
    assert!(grid.has_typed_page_edits());
    grid.stage_local_value((2, 1), Some("new".to_owned()));
    grid.clear_selection();
    let batch = grid.commit_batch().unwrap();
    assert!(batch.requires_typed_page);
    assert_eq!(batch.rows[1].changes[0].2.as_deref(), Some("new"));
}
