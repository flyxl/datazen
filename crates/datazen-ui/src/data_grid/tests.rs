use super::view::status_line;
use super::{DataGrid, FindQuery, COL_W, COL_WINDOW};
use rune::TextEdit;

#[test]
fn unloaded_grid_owns_no_generated_cells_or_writable_selection() {
    for mut grid in [DataGrid::new(), DataGrid::default()] {
        assert_eq!((grid.rows, grid.cols), (0, 0));
        assert!(!grid.has_page());
        assert!(!grid.has_selection());
        assert!(!grid.is_editable());
        assert!(grid.built_columns().is_empty());
        assert_eq!(grid.cell(0, 0), "");
        assert_eq!(grid.original(99, 99), "");
        grid.set_editable(true);
        grid.select(0, 0);
        grid.begin_edit();
        grid.paste_tsv("not a loaded row");
        assert!(!grid.is_editing());
        assert!(!grid.has_selection());
        assert!(grid.copy_tsv().is_empty());
        assert!(grid.staged_edits().is_empty());
        assert!(grid.commit_batch().is_none());
    }
}

#[test]
fn real_in_memory_demo_rows_use_the_same_loaded_page_as_the_product() {
    use datazen_ui_api::{ports::TablePort, DemoAdapter};
    let mut demo = DemoAdapter::default();
    let page = demo.read_table_page("customers", 0, 25, None, None).unwrap();
    let expected_rows = page.rows.clone();
    let expected_columns = page.columns.clone();
    assert!(!expected_rows.is_empty());
    let mut grid = DataGrid::new();
    grid.load_page_owned(page);
    assert!(grid.has_page());
    assert_eq!(grid.rows as usize, expected_rows.len());
    assert_eq!(grid.cols as usize, expected_columns.len());
    for (row, values) in expected_rows.iter().enumerate() {
        assert_eq!(values.len(), expected_columns.len());
        for (col, value) in values.iter().enumerate() {
            assert_eq!(grid.cell(row as u32, col as u32), *value);
        }
    }
    assert_eq!(grid.cell(grid.rows, 0), "");
}

#[test]
fn an_incomplete_loaded_snapshot_has_no_fabricated_or_writable_cells() {
    use datazen_ui_api::{NativeCellCopyKind as Kind, NativeTablePage, NativeTableRowCount, TablePage};
    let mut grid = DataGrid::new();
    let page = |rows| TablePage {
        table: "guarded".into(),
        columns: vec!["id".into(), "memo".into()],
        rows,
        page: 0,
        page_size: 25,
        total_rows: 2,
        sort: None,
        filter: None,
        primary_key: vec!["id".into()],
        read_only: None,
    };
    grid.load_page_owned(page(vec![vec!["1".into(), "actual".into()], vec!["2".into()]]));
    grid.set_editable(true);
    assert!(grid.has_page());
    assert_eq!(grid.cell(0, 1), "actual");
    assert_eq!(grid.cell(1, 0), "2");
    assert_eq!(grid.cell(1, 1), "");
    assert_eq!(grid.original(1, 1), "");
    assert_eq!(grid.cell(2, 0), "");
    assert!(!grid.is_editable());
    grid.select(0, 0);
    grid.click_cell(1, 1, true);
    assert_eq!(grid.copy_tsv(), "1\tactual\n2\t");
    grid.set_result_row_filter(&FindQuery {
        needle: "r1c1".into(),
        ..Default::default()
    });
    assert_eq!(grid.rows, 0);
    assert!(grid.result_row_filter().is_some_and(|rows| rows.is_empty()));
    grid.set_result_row_filter(&FindQuery::default());
    assert_eq!(grid.rows, 2);
    grid.select(1, 1);
    grid.begin_edit();
    grid.paste_tsv("pretend");
    grid.stage_temporal_edit((1, 1), "pretend");
    assert!(!grid.is_editing());
    assert_eq!(grid.dirty_cells(), 0);
    assert!(grid.staged_edits().is_empty());
    assert!(grid.commit_batch().is_none());
    grid.select_row(1);
    assert!(!grid.can_delete_selection());
    assert!(grid.deletion_candidates().is_none());

    grid.load_native_table_page_owned(NativeTablePage {
        page: page(vec![vec!["".into(), "".into()], vec!["2".into(), "actual".into()]]),
        applied_plan: None,
        cell_copy_kinds: vec![vec![Kind::Text, Kind::Null], vec![Kind::Text, Kind::Text]],
        column_types: vec!["TEXT".into(), "TEXT".into()],
        row_count: NativeTableRowCount::Exact(2),
        primitive_identity_proven: false,
        bounded_offset: true,
    });
    grid.set_editable(true);
    assert!(grid.is_editable());
    grid.select(0, 1);
    assert!(grid.is_table_null(0, 1));
    grid.begin_edit();
    assert!(grid.is_editing());
    grid.editor = TextEdit::new("set");
    grid.commit_edit();
    let batch = grid.commit_batch().expect("complete loaded row may be committed");
    assert_eq!(batch.rows[0].identity, [("id".to_owned(), String::new())]);
    assert_eq!(
        batch.rows[0].changes,
        [("memo".to_owned(), None, Some("set".to_owned()))]
    );
}

#[test]
fn a_mounted_row_builds_a_window_not_every_column() {
    let grid = DataGrid::synthetic_fixture();
    let cols = grid.built_columns();
    assert_eq!(cols.len(), COL_WINDOW as usize);
    assert!(cols.contains(&0));
    assert!(!cols.contains(&40));
}

#[test]
fn scroll_offset_moves_the_column_window_and_keeps_the_frozen_column() {
    let mut grid = DataGrid::synthetic_fixture();
    grid.scroll_x().set(COL_W * 50.0 + 4.0);
    assert!(grid.sync_scroll());
    assert_eq!(grid.origin_col(), 50);
    let cols = grid.built_columns();
    assert!(cols.contains(&0), "frozen column stays built");
    assert!(cols.contains(&50));
    assert!(!cols.contains(&11));
    assert!(cols.len() <= COL_WINDOW as usize + 1);
}

#[test]
fn paste_writes_the_rectangle_and_copy_reads_it_back() {
    let mut grid = DataGrid::synthetic_fixture();
    grid.select(2, 3);
    grid.paste_tsv("A\tB\nC\tD");
    assert_eq!(grid.cell(2, 3), "A");
    assert_eq!(grid.cell(2, 4), "B");
    assert_eq!(grid.cell(3, 3), "C");
    assert_eq!(grid.cell(3, 4), "D");
    assert_eq!(grid.cell(2, 5), "r2c5");
    grid.focus = (3, 4);
    grid.anchor = (2, 3);
    assert_eq!(grid.copy_tsv(), "A\tB\nC\tD");
}

#[test]
fn a_cell_edited_back_to_its_original_value_is_not_dirty() {
    let mut grid = DataGrid::synthetic_fixture();
    assert_eq!(grid.dirty_cells(), 0);
    grid.select(2, 2);
    grid.begin_edit();
    grid.editor.insert("x");
    grid.commit_edit();
    assert_eq!(grid.cell(2, 2), "r2c2x");
    assert_eq!(grid.dirty_cells(), 1, "an edited cell is dirty");

    grid.begin_edit();
    grid.editor = TextEdit::new(String::new());
    grid.editor.insert("r2c2");
    grid.commit_edit();
    assert_eq!(grid.cell(2, 2), "r2c2");
    assert_eq!(grid.dirty_cells(), 0, "edited back to the original value");
}

#[test]
fn the_status_line_counts_dirty_cells_not_edits() {
    let mut grid = DataGrid::synthetic_fixture();
    grid.select(1, 1);
    grid.begin_edit();
    grid.editor.insert("z");
    assert!(status_line(&grid, true).contains(crate::i18n::t("hub.editingCell")));
    grid.commit_edit();
    assert!(
        status_line(&grid, false).contains(&crate::i18n::t("hub.dirtyCells").replace("{n}", "1"))
    );
    assert!(
        !status_line(&grid, true).contains(&crate::i18n::t("hub.dirtyCells").replace("{n}", "1"))
    );
    grid.begin_edit();
    grid.editor = TextEdit::new(String::new());
    grid.editor.insert("r1c1");
    grid.commit_edit();
    let status = status_line(&grid, false);
    assert!(
        status.contains(&crate::i18n::t("hub.dirtyCells").replace("{n}", "0")),
        "status says 0 dirty: {status}"
    );
    assert!(status.contains("R2C2"), "selection stays: {status}");
}

#[test]
fn loading_the_next_page_keeps_the_column_window_and_the_frozen_column() {
    let columns: Vec<String> = (0..30).map(|i| format!("c{i}")).collect();
    let rows: Vec<Vec<String>> = (0..50)
        .map(|r| columns.iter().map(|c| format!("{c}-{r}")).collect())
        .collect();
    let page = |rows: Vec<Vec<String>>, page: u32| datazen_ui_api::TablePage {
        table: "t".into(),
        columns: columns.clone(),
        rows,
        page,
        page_size: 25,
        total_rows: 50,
        sort: None,
        filter: None,
        primary_key: Vec::new(),
        read_only: None,
    };
    let mut grid = DataGrid::new();
    grid.load_page(&page(rows[..25].to_vec(), 0));
    grid.scroll_x().set(COL_W * 20.0);
    assert!(grid.sync_scroll());
    assert_eq!(grid.origin_col(), 20);

    grid.load_page(&page(rows[25..].to_vec(), 1));
    assert_eq!(grid.page(), 1);
    assert_eq!(grid.pages(), 2);
    assert_eq!(
        grid.origin_col(),
        0,
        "a fresh page starts at the first column"
    );
    grid.scroll_x().set(COL_W * 20.0);
    assert!(grid.sync_scroll());
    let cols = grid.built_columns();
    assert!(cols.contains(&0), "the frozen column stays");
    assert!(cols.contains(&20));
}

#[test]
fn editing_commits_into_the_cell_and_survives_as_data() {
    let mut grid = DataGrid::synthetic_fixture();
    grid.select(4, 6);
    grid.begin_edit();
    grid.editor.insert("雪");
    grid.commit_edit();
    assert!(!grid.is_editing());
    assert_eq!(grid.cell(4, 6), "r4c6雪");
}

fn sample_result_grid() -> DataGrid {
    let page = datazen_ui_api::TablePage {
        table: "result".into(),
        columns: vec!["id".into(), "name".into(), "note".into()],
        rows: vec![
            vec!["1".into(), "alice".into(), "hello".into()],
            vec!["2".into(), "bob".into(), "ALICE again".into()],
            vec!["3".into(), "carol".into(), "world".into()],
        ],
        page: 0,
        page_size: 50,
        total_rows: 3,
        sort: None,
        filter: None,
        primary_key: Vec::new(),
        read_only: Some("result".into()),
    };
    let mut grid = DataGrid::new();
    grid.load_page(&page);
    grid
}

#[test]
fn result_find_keeps_matching_rows_in_original_order() {
    let mut grid = sample_result_grid();
    grid.select(2, 1);
    grid.set_result_row_filter(&FindQuery {
        needle: "alice".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[0, 1][..]));
    assert_eq!(grid.rows, 2);
    assert_eq!(grid.cell(0, 1), "alice");
    assert_eq!(grid.cell(1, 2), "ALICE again");
    assert_eq!(grid.focus(), (0, 0));
    assert!(!grid.has_selection());
}

#[test]
fn result_find_replaces_previous_query_and_restores_all_rows_on_clear() {
    let mut grid = sample_result_grid();
    grid.set_result_row_filter(&FindQuery {
        needle: "alice".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[0, 1][..]));
    grid.set_result_row_filter(&FindQuery {
        needle: "bob".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[1][..]));
    assert_eq!(grid.original_row(0), 1);
    assert_eq!(grid.cell(0, 1), "bob");
    grid.set_result_row_filter(&FindQuery::default());
    assert!(grid.result_row_filter().is_none());
    assert_eq!(grid.rows, 3);
    assert_eq!(grid.cell(2, 1), "carol");
}

#[test]
fn native_row_selection_matches_shared_single_multi_range_and_select_all_rules() {
    let mut grid = sample_result_grid();

    grid.select_row(0);
    assert_eq!(grid.selected_row_indices(), Some(vec![0]));
    assert_eq!(grid.selected_row(), Some(0));
    assert_eq!(grid.copy_tsv(), "1\talice\thello");

    grid.select_row_with_modifiers(2, false, true);
    assert_eq!(grid.selected_row_indices(), Some(vec![0, 1, 2]));
    assert_eq!(grid.selected_row(), None);
    assert!(
        status_line(&grid, false).contains(&crate::i18n::t("hub.selectedRows").replace("{n}", "3"))
    );
    assert_eq!(
        grid.copy_tsv(),
        "1\talice\thello\n2\tbob\tALICE again\n3\tcarol\tworld"
    );

    grid.select_row_with_modifiers(1, true, false);
    assert_eq!(grid.selected_row_indices(), Some(vec![0, 2]));
    assert_eq!(grid.copy_tsv(), "1\talice\thello\n3\tcarol\tworld");

    assert!(grid.set_displayed_columns(Some(&[])));
    assert_eq!(grid.selected_row_indices(), Some(vec![0, 2]));
    assert!(!grid.has_selection());
    assert_eq!(grid.copy_tsv(), "", "no columns, no blank lines");
    assert!(grid.set_displayed_columns(None));
    assert!(grid.has_selection());
    assert_eq!(grid.copy_tsv(), "1\talice\thello\n3\tcarol\tworld");

    grid.toggle_select_all_rows();
    assert_eq!(grid.selected_row_count(), 3);
    assert!(grid.all_selected());
    grid.toggle_select_all_rows();
    assert!(!grid.has_selection());
    assert!(!grid.all_selected());

    grid.select_row(1);
    grid.select_row(1);
    assert!(
        !grid.has_selection(),
        "clicking the sole selected row clears it"
    );
}

#[test]
fn result_find_is_case_insensitive_and_preserves_literal_whitespace() {
    let mut grid = sample_result_grid();
    grid.set_result_row_filter(&FindQuery {
        needle: "ALICE".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[0, 1][..]));
    grid.set_result_row_filter(&FindQuery {
        needle: " ".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[1][..]));
    grid.set_result_row_filter(&FindQuery {
        needle: "   ".into(),
        ..Default::default()
    });
    assert_eq!(grid.rows, 0);
    grid.set_result_row_filter(&FindQuery::default());
    assert_eq!(grid.rows, 3);
    assert!(grid.result_row_filter().is_none());
}

#[test]
fn result_find_with_no_matches_reports_zero_and_keeps_no_selection() {
    let mut grid = sample_result_grid();
    grid.select(0, 0);
    grid.set_result_row_filter(&FindQuery {
        needle: "zzz".into(),
        ..Default::default()
    });
    assert_eq!(grid.rows, 0);
    assert!(grid.result_row_filter().is_some_and(|rows| rows.is_empty()));
    assert!(!grid.has_selection());
}

#[test]
fn result_find_clear_and_new_page_restore_unfiltered_rows() {
    let mut grid = sample_result_grid();
    grid.set_result_row_filter(&FindQuery {
        needle: "alice".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[0, 1][..]));
    grid.set_result_row_filter(&FindQuery::default());
    assert_eq!(grid.rows, 3);
    assert!(grid.result_row_filter().is_none());
    grid.set_result_row_filter(&FindQuery {
        needle: "bob".into(),
        ..Default::default()
    });
    assert_eq!(grid.result_row_filter(), Some(&[1][..]));
    grid.load_page(&datazen_ui_api::TablePage {
        table: "result".into(),
        columns: vec!["x".into()],
        rows: vec![vec!["bob".into()]],
        page: 0,
        page_size: 50,
        total_rows: 1,
        sort: None,
        filter: None,
        primary_key: Vec::new(),
        read_only: Some("result".into()),
    });
    assert!(grid.result_row_filter().is_none(), "loading a page clears find");
    assert_eq!(grid.rows, 1);
    assert_eq!(grid.cell(0, 0), "bob");
}

#[test]
fn native_table_pager_distinguishes_exact_estimated_and_unknown_counts() {
    use super::view::{table_count_text, table_page_text};
    use crate::i18n::t;
    use datazen_ui_api::{NativeTablePage, NativeTableRowCount as Count, TablePage};

    let mut grid = DataGrid::new();
    let mut read = NativeTablePage {
        applied_plan: None,
        cell_copy_kinds: Vec::new(),
        column_types: vec!["INTEGER".into()],
        page: TablePage {
            table: "scoped".into(),
            columns: vec!["id".into()],
            rows: vec![vec!["a".into()], vec!["b".into()]],
            page: 0,
            page_size: 2,
            total_rows: 0,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: Some("read only fixture".into()),
        },
        row_count: Count::Estimated(1),
        primitive_identity_proven: false,
        bounded_offset: true,
    };
    grid.load_native_table_page(&read);
    assert_eq!(grid.column_type(0), Some("INTEGER"));
    assert!(
        grid.can_next_page(),
        "a small estimate is not a paging bound"
    );
    assert_eq!(table_page_text(&grid), t("hub.page").replace("{n}", "1"));
    assert_eq!(
        table_count_text(&grid),
        format!(
            "{} {}",
            t("pagination.rowCountEstimated").replace("{count}", "1"),
            t("connWin.rowCount"),
        ),
    );
    assert_eq!(grid.read_only_reason(), Some("read only fixture"));

    read.page.page = 1;
    read.row_count = Count::Unknown;
    grid.load_native_table_page(&read);
    assert!(
        grid.can_next_page(),
        "a full unknown-total offset page can advance"
    );
    assert_eq!(table_page_text(&grid), t("hub.page").replace("{n}", "2"));
    assert_eq!(table_count_text(&grid), t("pagination.rowsUnknown"));

    read.bounded_offset = false;
    grid.load_native_table_page(&read);
    assert!(
        !grid.can_next_page(),
        "do not guess after a cursor or unpaged read"
    );
    read.bounded_offset = true;
    read.page.rows.pop();
    grid.load_native_table_page(&read);
    assert!(
        !grid.can_next_page(),
        "a short offset page stops even with no count"
    );
    read.page.rows.clear();
    read.row_count = Count::Estimated(100);
    grid.load_native_table_page(&read);
    assert!(
        !grid.can_next_page(),
        "a large estimate cannot advance an empty page"
    );

    read.page.page = 0;
    read.row_count = Count::Exact(0);
    grid.load_native_table_page(&read);
    assert!(!grid.can_next_page());
    assert_eq!(
        table_page_text(&grid),
        t("hub.pages").replace("{n}", "1").replace("{total}", "0")
    );
    assert_eq!(table_count_text(&grid), "0 rows");

    read.page.total_rows = 12;
    grid.load_page(&read.page);
    assert!(
        grid.can_next_page(),
        "legacy/query load resets nonexact metadata"
    );
    assert_eq!(grid.row_count(), Count::Exact(12));
    assert_eq!(
        table_page_text(&grid),
        t("hub.pages").replace("{n}", "1").replace("{total}", "6")
    );
    assert_eq!(table_count_text(&grid), "12 rows");
}

#[test]
fn native_table_column_types_cannot_outlive_their_page() {
    use datazen_ui_api::{NativeTablePage, NativeTableRowCount, TablePage};

    let mut grid = DataGrid::new();
    let mut read = NativeTablePage {
        applied_plan: None,
        cell_copy_kinds: Vec::new(),
        page: TablePage {
            table: "first".into(),
            columns: vec!["same_name".into(), "undeclared".into()],
            rows: Vec::new(),
            page: 0,
            page_size: 50,
            total_rows: 0,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: None,
        },
        column_types: vec!["INTEGER".into(), "".into()],
        row_count: NativeTableRowCount::Exact(0),
        primitive_identity_proven: false,
        bounded_offset: true,
    };
    grid.load_native_table_page(&read);
    assert_eq!(
        (grid.column_type(0), grid.column_type(1)),
        (Some("INTEGER"), None)
    );
    assert!(grid.is_declared_numeric(0));
    assert!(!grid.is_declared_numeric(1));

    read.page.table = "second".into();
    read.column_types = vec!["TEXT".into(), "   ".into()];
    grid.load_native_table_page(&read);
    assert_eq!(
        (grid.column_type(0), grid.column_type(1)),
        (Some("TEXT"), None)
    );
    assert!(!grid.is_declared_numeric(0));

    read.column_types.pop();
    grid.load_native_table_page(&read);
    assert_eq!(
        grid.column_type(0),
        None,
        "unmatched metadata is not projected"
    );

    read.column_types.push("BLOB".into());
    grid.load_native_table_page(&read);
    assert_eq!(grid.column_type(1), Some("BLOB"));
    grid.load_page(&read.page);
    assert_eq!((grid.column_type(0), grid.column_type(1)), (None, None));
}

#[test]
fn a_measured_live_table_window_covers_narrow_columns_and_keeps_raw_pin_order() {
    let mut grid = DataGrid::synthetic_fixture();
    grid.set_column_widths(vec![40; grid.cols as usize]);
    grid.scroll_x().set(804.0);
    assert!(grid.sync_scroll());
    assert_eq!(grid.origin_col(), 20);
    let unpinned = grid.built_columns_with_pin(0, Some(1000.0));
    assert!(!unpinned.contains(&0));
    assert!(unpinned.contains(&45), "far partially visible column");
    let pinned = grid.built_columns_with_pin(3, Some(1000.0));
    assert_eq!(&pinned[..3], &[0, 1, 2]);
    assert_eq!(pinned[3..], unpinned);
    let overlapping = grid.built_columns_with_pin(25, Some(1000.0));
    assert!(overlapping.windows(2).all(|pair| pair[0] + 1 == pair[1]));
}

#[test]
fn field_filter_projects_geometry_navigation_and_copy_but_not_raw_edits_or_pk() {
    use datazen_ui_api::TablePage;
    let mut grid = DataGrid::new();
    grid.load_page(&TablePage {
        table: "customers".into(),
        columns: vec![
            "id".into(),
            "private".into(),
            "display name".into(),
            "score".into(),
        ],
        rows: vec![vec!["91".into(), "secret".into(), "Åsa".into(), "7".into()]],
        page: 0,
        page_size: 25,
        total_rows: 1,
        sort: None,
        filter: None,
        primary_key: vec!["id".into()],
        read_only: None,
    });
    grid.set_column_widths(vec![80, 260, 140, 65]);
    grid.select(0, 3);
    grid.begin_edit();
    grid.editor = TextEdit::new("8");
    grid.commit_edit();
    let original_batch = grid
        .commit_batch()
        .expect("draft addresses raw score and PK");
    assert_eq!(
        original_batch.rows[0].identity,
        [("id".to_string(), "91".to_string())]
    );
    assert_eq!(original_batch.rows[0].changes[0].0, "score");

    assert!(grid.set_displayed_columns(Some(&["score".into(), "display name".into()])));
    assert_eq!(grid.cols, 4);
    assert_eq!(grid.displayed_count(), 2);
    assert_eq!(grid.displayed_raw(0), Some(2));
    assert_eq!(grid.displayed_raw(1), Some(3));
    assert_eq!(grid.x_of_col(1), 140.0);
    assert_eq!(grid.sheet_data_width(), 205.0);
    assert_eq!(grid.commit_batch().unwrap(), original_batch);
    assert_eq!(grid.focus(), (0, 3), "visible focus is preserved");
    assert_eq!(grid.copy_tsv(), "8");

    grid.nudge(0, -1, true);
    assert_eq!(grid.focus(), (0, 2));
    assert_eq!(grid.copy_tsv(), "Åsa\t8");
    grid.select_row(0);
    assert_eq!(
        grid.copy_tsv(),
        "Åsa\t8",
        "whole row copy cannot leak hidden values"
    );
    assert!(grid.set_displayed_columns(Some(&[])));
    assert_eq!(grid.selected_row(), Some(0));
    assert!(!grid.has_selection());
    assert_eq!(grid.copy_tsv(), "");
    assert!(grid.set_displayed_columns(None));
    assert_eq!(grid.selected_row(), Some(0));
    assert_eq!(grid.copy_tsv(), "91\tsecret\tÅsa\t8");

    grid.select(0, 1);
    assert!(grid.set_displayed_columns(Some(&["id".into(), "display name".into()])));
    assert!(
        !grid.has_selection(),
        "hiding the anchor/focus truly clears cell selection"
    );
    grid.select(0, 1);
    assert!(
        !grid.has_selection(),
        "stale hidden hit cannot select or edit the raw cell"
    );
    grid.nudge(0, 1, false);
    assert_eq!(
        grid.focus(),
        (0, 2),
        "native arrows skip hidden raw columns"
    );
    assert_eq!(grid.commit_batch().unwrap(), original_batch);
}

#[test]
fn quick_look_plain_staging_cannot_cross_row_or_projection_and_only_updates_local_batch() {
    use super::model::QuickLookWrite::Selected;
    use datazen_ui_api::{
        NativeCellCopyKind::{Text, Unsupported},
        NativeTablePage, NativeTableRowCount, TablePage,
    };
    let mut grid = DataGrid::new();
    grid.load_native_table_page_owned(NativeTablePage {
        page: TablePage {
            table: "customers".into(),
            columns: vec!["id".into(), "memo".into()],
            rows: vec![
                vec!["1".into(), "prior".into()],
                vec!["2".into(), "other".into()],
            ],
            page: 0,
            page_size: 25,
            total_rows: 2,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: None,
        },
        column_types: vec!["INTEGER".into(), "TEXT".into()],
        primitive_identity_proven: false,
        bounded_offset: false,
        applied_plan: None,
        row_count: NativeTableRowCount::Exact(2),
        cell_copy_kinds: vec![vec![Unsupported, Text], vec![Unsupported, Text]],
    });
    grid.select(0, 1);
    let (row, original_revision) = grid.detail_row_owner().unwrap();
    assert!(grid.stage_owned_quick_look_text(
        row,
        Selected(original_revision),
        1,
        "memo",
        "prior",
        "prior".into()
    ));
    for candidate in ["{not-json", "contains\0nul"] {
        assert!(!grid.stage_owned_quick_look_text(
            row,
            Selected(original_revision),
            1,
            "memo",
            "prior",
            candidate.into()
        ));
    }
    grid.select(1, 1);
    assert!(!grid.stage_owned_quick_look_text(
        row,
        Selected(original_revision),
        1,
        "memo",
        "prior",
        "stale".into()
    ));
    grid.set_displayed_columns(Some(&["id".into()]));
    assert!(!grid.stage_owned_quick_look_text(
        row,
        Selected(original_revision),
        1,
        "memo",
        "prior",
        "hidden".into()
    ));
    assert!(grid.commit_batch().is_none());
    grid.set_displayed_columns(None);
    grid.select(0, 1);
    let (_, current_revision) = grid.detail_row_owner().unwrap();
    grid.set_editable(false);
    assert!(!grid.stage_owned_quick_look_text(
        row,
        Selected(current_revision),
        1,
        "memo",
        "prior",
        "readonly".into()
    ));
    grid.set_editable(true);
    assert!(grid.stage_owned_quick_look_text(
        row,
        Selected(current_revision),
        1,
        "memo",
        "prior",
        "  staged\n ".into()
    ));
    assert!(!grid.stage_owned_quick_look_text(
        row,
        Selected(current_revision),
        1,
        "memo",
        "prior",
        "replay".into()
    ));
    assert_eq!(grid.focus(), (0, 1));
    assert_eq!(grid.original(0, 1), "prior");
    let batch = grid
        .commit_batch()
        .expect("same local Grid commit batch, not sent");
    assert_eq!(batch.rows[0].identity, [("id".to_owned(), "1".to_owned())]);
    assert_eq!(
        batch.rows[0].changes,
        [(
            "memo".to_owned(),
            Some("prior".to_owned()),
            Some("  staged\n ".to_owned())
        )]
    );
}

pub(super) fn editor_profile(
    engine: &str,
) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'static>> {
    use datazen_ui_api::native_navigator_objects::{EditorProfile, FileCatalog};
    let engine = match engine {
        "sqlite" | "SQLITE" => "sqlite",
        "fixture-file" => "fixture-file",
        "fixture-server" => return Some(EditorProfile::Sql),
        _ => return None,
    };
    Some(EditorProfile::File(FileCatalog {
        engine,
        name: "main",
    }))
}

pub(super) struct FileGrid;

datazen_ui_api::default_desktop_ports!(FileGrid, except QueryPort);

impl datazen_ui_api::ports::ConnectionPort for FileGrid {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::QueryPort for FileGrid {
    fn native_editor_profile(
        &self,
        engine: &str,
    ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
        editor_profile(engine)
    }
}

impl datazen_ui_api::ports::TablePort for FileGrid {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::DesktopAdapter for FileGrid {}
