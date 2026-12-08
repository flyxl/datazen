//! The `windows/dashboard` subtree ports (AddToDashboardDialog is its first;
//! the drawers / DashboardPanel land with their own tasks).

pub mod add_to_dashboard_dialog;
// T069: the chart widget tile (header switches, the eight body states, the
// expand overlay with the axis-configurator seam).
pub mod chart_widget_tile;
// T112: the dashboards page body (the board tab strip, the toolbar, the
// widget grid of tiles, the run-history drawer mount, the delete
// confirmations; the editor drawer is the T201 seam).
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
pub mod widget_editor_drawer;
mod report_database_field;
pub(crate) mod native_stock_create;
pub(crate) mod native_basic_sql_draft;

pub(crate) mod native_selected;
mod native_integer_tile;
pub(super) mod native_delete;
pub(crate) mod native_attach;
pub(crate) mod query_result_chart;
mod query_refresh;
pub(super) mod native_query_history;
pub(super) mod native_widget_edit;
mod native_workflow_widget;
mod native_projection_series;
mod native_projection_axes;
pub(crate) mod native_legacy_report;

pub(super) mod native_rename;
