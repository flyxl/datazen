use datazen_ui::views::er::table_node::{
    er_column_row_center_y, er_node_body_height, er_node_height, ER_AUTO_COLLAPSE_COLUMNS,
    ER_COLLAPSED_FOOTER_HEIGHT, ER_COLUMN_ROW_HEIGHT, ER_HEADER_HEIGHT, ER_NODE_BORDER,
    ER_NODE_WIDTH,
};

#[test]
fn node_metrics_match_the_react_contract() {
    assert_eq!(ER_NODE_WIDTH, 260.0);
    assert_eq!(ER_HEADER_HEIGHT, 36.0);
    assert_eq!(ER_COLUMN_ROW_HEIGHT, 24.0);
    assert_eq!(ER_COLLAPSED_FOOTER_HEIGHT, 24.0);
    assert_eq!(ER_NODE_BORDER, 1.0);
    assert_eq!(ER_AUTO_COLLAPSE_COLUMNS, 30);
    assert_eq!(er_node_body_height(5), 120.0);
    assert_eq!(er_node_height(5, false), 36.0 + 120.0 + 2.0);
    assert_eq!(er_node_height(5, true), 36.0 + 24.0 + 2.0);
    assert_eq!(er_node_height(60, true), er_node_height(3, true));
    // Rune's border is drawn inside the box, so unlike React's CSS box it adds
    // no 1pt layout offset before the header.
    assert_eq!(er_column_row_center_y(0), 36.0 + 12.0);
    assert_eq!(er_column_row_center_y(3) - er_column_row_center_y(2), 24.0);
}
