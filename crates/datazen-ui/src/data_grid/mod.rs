//! DataGrid proof of concept.
//!
//! Rows come from `virtual_rows`: the list is long, and only the mounted window is built.
//! Columns are not virtualized by Rune, so each mounted row builds a window of cells plus the
//! pinned prefix. The window follows the horizontal scroll offset.
//!
//! Cell text, the selection rectangle and the editor live on the grid, not on the row element.
//! A row that scrolls away is destroyed. The values are not.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod binary_save;
mod close_tab;
pub(crate) mod detail;
pub(crate) mod field_filter;
mod filter_layout;
pub(crate) mod filter_sql;
pub(crate) mod freeze;
mod input;
pub(crate) mod native_column_presentation;
mod native_column_presentation_save;
mod native_column_presentation_snapshot;
pub(crate) mod native_column_stats;
pub(crate) mod native_export;
pub(crate) mod query_detail;
pub(crate) mod quick_filter;
pub(crate) mod result_edit;
pub(crate) mod table_toolbar;
pub(crate) use close_tab::clean_focused_table_close_target;

pub(crate) fn can_hint_table_close_when_focused(state: &crate::AppState) -> bool {
    close_tab::can_hint_when_focused(state)
}
mod model;
mod quick_look;
mod quick_look_binary;
mod quick_look_structured;
mod view;
mod view_grid_controls;

pub(crate) mod binary_load;
pub(crate) mod date_picker;
mod temporal_edit;
pub(crate) mod temporal_paint;
#[cfg(test)]
mod tests;

pub use input::on_key;
pub(crate) use input::on_table_key;
pub use model::find::{FindOperator, FindQuery};
pub use model::{DataGrid, COL_COUNT, COL_W, COL_WINDOW, GUTTER_W, ROW_COUNT, ROW_H};
pub use view::{panel, result_panel, GridSlot};

pub use view::grid_of;
pub(crate) use view::{
    flexible_query_result_panel, query_result_auto_grid_height, query_result_viewport_floor,
};
