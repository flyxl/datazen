use super::*;

#[test]
fn owned_column_widths_reuse_allocation_while_clamping_and_filling_defaults() {
    let mut grid = DataGrid::new();
    grid.cols = 4;
    let mut widths = Vec::with_capacity(4);
    widths.extend([10, 75]);
    let allocation = widths.as_ptr();
    grid.set_column_widths(widths);
    assert!(std::ptr::eq(grid.col_widths.as_ptr(), allocation));
    assert_eq!(grid.column_widths(), [40, 75, 120, 120]);
    assert_eq!(grid.sheet_data_width(), 355.0);
    assert_eq!(grid.span_width(1, 9), 315.0);
    assert_eq!(grid.x_of_col(2), 115.0);

    grid.set_col_w(1, 8);
    assert_eq!(grid.column_widths(), [40, 40, 120, 120]);
    grid.set_column_widths(vec![70, 100, 180, 300, 999]);
    assert_eq!(grid.column_widths(), [70, 100, 180, 300]);
    grid.cols = 0;
    grid.set_column_widths(vec![10, 20]);
    assert!(grid.column_widths().is_empty());
    assert!(grid.built_columns().is_empty());
    assert_eq!(grid.sheet_data_width(), 0.0);
}

#[test]
fn page_replacement_has_implicit_default_widths_until_explicit_sizing() {
    let page = |cols: usize| datazen_ui_api::TablePage {
        table: "real".into(),
        columns: (0..cols).map(|i| format!("c{i}")).collect(),
        rows: vec![vec!["value".into(); cols]],
        page: 0,
        page_size: 25,
        total_rows: 1,
        sort: None,
        filter: None,
        primary_key: vec![],
        read_only: None,
    };
    let mut grid = DataGrid::new();
    grid.load_page_owned(page(4));
    assert!(grid.col_widths.is_empty());
    assert_eq!(grid.column_widths(), [120; 4]);
    grid.set_column_widths(vec![70, 100, 180, 300]);
    let capacity = grid.col_widths.capacity();
    grid.scroll_x().set(215.0);
    assert!(grid.sync_scroll());
    grid.load_page_owned(page(2));
    assert!(grid.col_widths.is_empty());
    assert_eq!(grid.col_widths.capacity(), capacity);
    assert_eq!(grid.column_widths(), [120; 2]);
    assert_eq!(grid.origin_col(), 0);
    assert_eq!(grid.scroll_x().get(), 0.0);
    assert_eq!(grid.sheet_data_width(), 240.0);
}
