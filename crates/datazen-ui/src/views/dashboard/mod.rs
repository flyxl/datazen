//! Dashboard creation, selection, report editing and run history.

pub mod add_to_dashboard_dialog;
pub mod chart_widget_tile;
pub mod dashboard_panel;
// T146: the scheduled-refresh authorization card (grant load, the
// authorized-until status line, the authorize/revoke guards).
pub mod monitor_schedule_authorization;
// T175: the run-history drawer (the right-anchored overlay with the run
// index list and the loaded run's chart/table states).
pub mod run_history_drawer;
// T201: the widget editor drawer (the right-anchored form over the widget
// config — title, source, refresh, the T146 monitor card, view mode, chart
// axes, the alert rule — with the save guards and the dirty comparison).
pub(crate) mod native_basic_sql_draft;
pub(crate) mod native_stock_create;
mod report_database_field;
pub mod widget_editor_drawer;

pub(crate) mod native_attach;
pub(super) mod native_delete;
mod native_integer_tile;
pub(crate) mod native_legacy_report;
mod native_overlay;
mod native_projection_axes;
mod native_projection_series;
pub(super) mod native_query_history;
pub(super) mod native_widget_layout;
pub(super) use native_widget_layout::{
    controls as dashboard_layout_controls, grid_rows as dashboard_layout_grid_rows,
    width_points as dashboard_layout_width_points, GRID_COLUMNS as DASHBOARD_GRID_COLUMNS,
};
pub(crate) mod native_selected;
pub(super) mod native_widget_edit;
mod native_workflow_widget;
mod query_refresh;
pub(crate) mod query_result_chart;
mod retained_table;

pub(super) mod native_rename;
