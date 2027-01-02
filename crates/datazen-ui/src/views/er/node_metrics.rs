
pub const ER_NODE_WIDTH: f32 = 260.0;
pub const ER_HEADER_HEIGHT: f32 = 36.0;
pub const ER_COLUMN_ROW_HEIGHT: f32 = 24.0;
pub const ER_COLLAPSED_FOOTER_HEIGHT: f32 = 24.0;
pub const ER_NODE_BORDER: f32 = 1.0;
pub const ER_AUTO_COLLAPSE_COLUMNS: usize = 30;

pub fn er_node_body_height(column_count: i32) -> f32 {
    column_count.max(0) as f32 * ER_COLUMN_ROW_HEIGHT
}

pub fn er_column_row_center_y(index: i32) -> f32 {
    ER_NODE_BORDER
        + ER_HEADER_HEIGHT
        + index.max(0) as f32 * ER_COLUMN_ROW_HEIGHT
        + ER_COLUMN_ROW_HEIGHT / 2.0
}

pub fn er_node_height(column_count: i32, collapsed: bool) -> f32 {
    let inner = if collapsed {
        ER_HEADER_HEIGHT + ER_COLLAPSED_FOOTER_HEIGHT
    } else {
        ER_HEADER_HEIGHT + er_node_body_height(column_count)
    };
    inner + ER_NODE_BORDER * 2.0
}
