
use datazen_ui::views::er::er_relation_legend::PREDICTED_DASH;
use datazen_ui::views::er::node_metrics::{
    er_column_row_center_y, er_node_body_height, er_node_height, ER_AUTO_COLLAPSE_COLUMNS,
    ER_COLLAPSED_FOOTER_HEIGHT, ER_COLUMN_ROW_HEIGHT, ER_HEADER_HEIGHT, ER_NODE_BORDER,
    ER_NODE_WIDTH,
};
use datazen_ui::views::er::relation_style::{
    ER_DECLARED_COLOR, ER_PREDICTED_COLOR, ER_PREDICTED_DASH,
};

#[test]
fn node_metrics_gives_a_fixed_width_the_layout_can_pack_against() {
    assert!(ER_NODE_WIDTH > 0.0);
    assert_eq!(ER_NODE_WIDTH, 260.0);
}

#[test]
fn node_metrics_sizes_a_node_from_header_rows_and_border() {
    let columns = 5;
    assert_eq!(
        er_node_height(columns, false),
        ER_HEADER_HEIGHT + columns as f32 * ER_COLUMN_ROW_HEIGHT + ER_NODE_BORDER * 2.0
    );
}

#[test]
fn node_metrics_grows_with_every_column_with_no_scroll_cap() {
    assert_eq!(er_node_body_height(40), 40.0 * ER_COLUMN_ROW_HEIGHT);
    assert_eq!(
        er_node_height(40, false),
        ER_HEADER_HEIGHT + 40.0 * ER_COLUMN_ROW_HEIGHT + ER_NODE_BORDER * 2.0
    );
}

#[test]
fn node_metrics_matches_the_body_height() {
    assert_eq!(er_node_body_height(3), 3.0 * ER_COLUMN_ROW_HEIGHT);
    assert_eq!(er_node_body_height(0), 0.0);
}

#[test]
fn node_metrics_centres_each_column_row_inside_the_node() {
    assert_eq!(
        er_column_row_center_y(0),
        ER_NODE_BORDER + ER_HEADER_HEIGHT + ER_COLUMN_ROW_HEIGHT / 2.0
    );
    let delta = er_column_row_center_y(3) - er_column_row_center_y(2);
    assert_eq!(delta, ER_COLUMN_ROW_HEIGHT);
    assert!(er_column_row_center_y(9) < er_node_height(10, false));
}

#[test]
fn node_metrics_clamps_a_negative_column_index_to_the_first_row() {
    assert_eq!(er_column_row_center_y(-1), er_column_row_center_y(0));
}

#[test]
fn node_metrics_ignores_a_negative_column_count_rather_than_rising_above_the_header() {
    assert_eq!(er_node_body_height(-4), 0.0);
    assert_eq!(er_node_height(-4, false), ER_HEADER_HEIGHT + ER_NODE_BORDER * 2.0);
}

#[test]
fn node_metrics_makes_a_collapsed_node_shorter_than_the_same_node_expanded() {
    let expanded = er_node_height(20, false);
    let collapsed = er_node_height(20, true);
    assert_eq!(
        collapsed,
        ER_HEADER_HEIGHT + ER_COLLAPSED_FOOTER_HEIGHT + ER_NODE_BORDER * 2.0
    );
    assert!(collapsed < expanded);
}

#[test]
fn node_metrics_collapses_to_the_same_height_regardless_of_column_count() {
    assert_eq!(er_node_height(3, true), er_node_height(60, true));
}

#[test]
fn node_metrics_threshold_is_thirty_columns() {
    assert_eq!(ER_AUTO_COLLAPSE_COLUMNS, 30);
}

#[test]
fn relation_style_paints_from_theme_tokens() {
    assert_eq!(ER_DECLARED_COLOR, "var(--c-accent, #3b82f6)");
    assert_eq!(ER_PREDICTED_COLOR, "var(--c-warning, #e39a27)");
    assert_eq!(ER_PREDICTED_DASH, "4 3");
    for value in [ER_DECLARED_COLOR, ER_PREDICTED_COLOR] {
        assert!(value.starts_with("var(--c-"));
        assert!(value.contains('#'));
    }
}

#[test]
fn legend_dash_is_derived_from_the_relation_style_constant() {
    assert_eq!(PREDICTED_DASH, (4.0, 3.0));
}

#[test]
fn table_node_rendering_variants_stay_pinned_to_the_shared_contract() {
    use datazen_ui::views::er::table_node;
    assert_eq!(
        table_node::er_node_height(7, false),
        er_node_height(7, false)
    );
    assert_eq!(
        table_node::er_node_body_height(7),
        er_node_body_height(7)
    );
    assert_eq!(
        table_node::er_node_height(7, true),
        er_node_height(7, true)
    );
    assert_eq!(
        table_node::er_column_row_center_y(0),
        er_column_row_center_y(0) - ER_NODE_BORDER
    );
}
