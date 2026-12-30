//! Rendering geometry with Rune’s inset border.
pub use super::node_metrics::{
    ER_AUTO_COLLAPSE_COLUMNS, ER_COLLAPSED_FOOTER_HEIGHT, ER_COLUMN_ROW_HEIGHT, ER_HEADER_HEIGHT,
    ER_NODE_BORDER, ER_NODE_WIDTH,
};

pub fn er_node_body_height(column_count: usize) -> f32 {
    super::node_metrics::er_node_body_height(column_count as i32)
}

pub fn er_column_row_center_y(index: usize) -> f32 {
    // React adds ER_NODE_BORDER here because its CSS border participates in
    // layout. Rune's border is drawn inside the box and adds no layout offset,
    // so applying that 1pt here would put handle dots one point too low.
    // (node_metrics::er_column_row_center_y is the contract-faithful variant
    // for the graph-side consumers; this is the rendering-side one.)
    ER_HEADER_HEIGHT + index as f32 * ER_COLUMN_ROW_HEIGHT + ER_COLUMN_ROW_HEIGHT / 2.0
}

pub fn er_node_height(column_count: usize, collapsed: bool) -> f32 {
    super::node_metrics::er_node_height(column_count as i32, collapsed)
}
