use crate::{ColumnFilter, ColumnSort, MemoryWorkspace, WorkspaceApi};

#[test]
fn connect_open_and_stage_round_trip() {
    let mut workspace = MemoryWorkspace::new();
    assert!(workspace.connect("missing").is_err());
    workspace.connect("local").unwrap();
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(page.columns[1], "name");
    assert_eq!(page.rows[0][1], "customer-0");
    workspace.stage_cell(0, "name", "alice".into()).unwrap();
    let again = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(again.rows[0][1], "alice");
}

#[test]
fn the_second_page_is_not_the_first_page() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let first = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    let second = workspace
        .open_table("customers", 1, 25, None, None)
        .unwrap();
    assert_eq!(first.rows.len(), 25);
    assert_eq!(second.rows.len(), 15);
    assert_eq!(first.rows[0][0], "0");
    assert_eq!(second.rows[0][0], "25");
    assert_eq!(first.page, 0);
    assert_eq!(second.page, 1);
    assert_eq!(second.total_rows, 40);
    assert_ne!(first.rows[0], second.rows[0]);
}

#[test]
fn an_out_of_range_page_clamps_to_the_last_page() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let page = workspace
        .open_table("customers", 99, 25, None, None)
        .unwrap();
    assert_eq!(page.page, 1);
    assert_eq!(page.rows.len(), 15);
}

#[test]
fn sorting_orders_the_page_over_the_whole_table() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let ascending = ColumnSort {
        column: "name".into(),
        descending: false,
    };
    let page = workspace
        .open_table("customers", 0, 25, Some(&ascending), None)
        .unwrap();
    assert_eq!(page.rows[0][1], "customer-0");
    assert_eq!(
        page.rows[2][1], "customer-10",
        "lexicographic ascending order"
    );
    assert_eq!(page.sort, Some(ascending.clone()));

    let descending = ColumnSort {
        column: "name".into(),
        descending: true,
    };
    let page = workspace
        .open_table("customers", 0, 25, Some(&descending), None)
        .unwrap();
    assert_eq!(
        page.rows[0][1], "customer-9",
        "descending starts at the lexicographic max"
    );
    assert_eq!(page.rows[6][1], "customer-39");
    assert_eq!(page.rows.len(), 25);
}

#[test]
fn sorting_by_an_unknown_column_is_an_error() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let sort = ColumnSort {
        column: "missing".into(),
        descending: false,
    };
    assert!(workspace
        .open_table("customers", 0, 25, Some(&sort), None)
        .is_err());
}

#[test]
fn a_filter_narrows_the_page_and_the_total() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let filter = ColumnFilter {
        column: "name".into(),
        contains: "customer-3".into(),
    };
    let page = workspace
        .open_table("customers", 0, 25, None, Some(&filter))
        .unwrap();
    assert_eq!(page.rows.len(), 11, "customer-3 itself and customer-30..39");
    assert_eq!(page.total_rows, 11);
    assert!(page.rows.iter().all(|row| row[1].contains("customer-3")));
    assert_eq!(page.filter, Some(filter));
}

#[test]
fn a_filter_with_sort_pages_over_the_matching_rows() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let filter = ColumnFilter {
        column: "name".into(),
        contains: "customer-3".into(),
    };
    let sort = ColumnSort {
        column: "name".into(),
        descending: true,
    };
    let page = workspace
        .open_table("customers", 0, 25, Some(&sort), Some(&filter))
        .unwrap();
    assert_eq!(page.rows.len(), 11);
    assert_eq!(
        page.rows[0][1], "customer-39",
        "descending over the filtered set"
    );
    assert_eq!(page.rows[10][1], "customer-3");
}

#[test]
fn filtering_an_unknown_column_is_an_error() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let filter = ColumnFilter {
        column: "missing".into(),
        contains: "x".into(),
    };
    assert!(workspace
        .open_table("customers", 0, 25, None, Some(&filter))
        .is_err());
}

#[test]
fn rollback_restores_the_original_value() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "staged".into()).unwrap();
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(page.rows[0][1], "staged", "staged values show on the page");
    workspace.rollback_staged();
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(page.rows[0][1], "customer-0");
}

#[test]
fn commit_keeps_the_new_value_after_reopening() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "kept".into()).unwrap();
    assert_eq!(workspace.commit_staged().unwrap(), 1);
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(page.rows[0][1], "kept");
    workspace.rollback_staged();
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(page.rows[0][1], "kept", "rollback cannot undo a commit");
}

#[test]
fn staged_values_follow_their_row_through_sorting() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "aaa-first".into()).unwrap();
    let sort = ColumnSort {
        column: "name".into(),
        descending: false,
    };
    let page = workspace
        .open_table("customers", 0, 25, Some(&sort), None)
        .unwrap();
    assert_eq!(
        page.rows[0][1], "aaa-first",
        "the staged name sorts with its row"
    );
}

#[test]
fn open_result_is_read_only_and_blocks_staging() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    let page = workspace.open_result(
        vec!["a".into(), "b".into()],
        vec![vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]],
    );
    assert_eq!(page.table, "result");
    assert_eq!(page.total_rows, 2);
    assert_eq!(page.read_only.as_deref(), Some("query result"));
    assert!(
        workspace.stage_cell(0, "name", "x".into()).is_err(),
        "staging while a result is open is rejected"
    );

    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "x".into()).unwrap();
    assert_eq!(
        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap()
            .rows[0][1],
        "x",
        "reopening a table releases the result lock"
    );
}

#[test]
fn a_read_only_table_rejects_staging_and_commit() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let page = workspace.open_table("orders", 0, 25, None, None).unwrap();
    assert_eq!(page.read_only.as_deref(), Some("no primary key"));
    assert!(
        workspace.stage_cell(0, "name", "x".into()).is_err(),
        "staging on a read-only page is rejected"
    );
    assert!(
        workspace.commit_staged().is_err(),
        "committing while a read-only page is open is rejected"
    );

    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "ok".into()).unwrap();
    assert_eq!(
        workspace.commit_staged().unwrap(),
        1,
        "a writable table is unaffected"
    );
}

#[test]
fn staging_addresses_the_row_behind_the_open_page() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    workspace
        .open_table("customers", 1, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "staged".into()).unwrap();
    let again = workspace
        .open_table("customers", 1, 25, None, None)
        .unwrap();
    assert_eq!(again.rows[0][1], "staged", "page 2 row 0 is stored row 25");
    let first = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(first.rows[0][1], "customer-0");
    assert_eq!(first.rows[24][1], "customer-24");
}
