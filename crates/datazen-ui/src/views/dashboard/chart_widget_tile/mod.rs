//! Run history presentation, chart data and shared dashboard header controls.
mod header;
pub(in crate::views) use header::{card_header_shell, header_icon, view_segment};

use crate::components::chart::chart_canvas::{ChartConfig, ChartDataPoint};
use crate::support::chart_field_inference::{self as inference, ChartResult, ChartValue};
use crate::ui::table::{Column as GridColumn, DataTable as GridTable};
use rune::El;

/// React `ViewMode` (`'chart' | 'table'`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileViewMode {
    Chart,
    Table,
}

impl TileViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chart => "chart",
            Self::Table => "table",
        }
    }

    /// Parse a wire `ViewMode`; unknown values fall back to React's default.
    pub fn from_str(value: &str) -> Self {
        match value {
            "table" => Self::Table,
            _ => Self::Chart,
        }
    }
}

/// The slice of React's `DashboardWidget` the tile reads (the host converts
/// the wire type; `layout` / `refresh` / `alert` are the panel's business).
#[derive(Clone, Debug)]
pub struct ChartWidgetVm {
    pub id: String,
    pub title: String,
    pub view_mode: TileViewMode,
    pub chart_config: Option<ChartConfig>,
    pub enabled: bool,
}

/// React `WidgetRunStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetRunStatus {
    Ok,
    Error,
    Timeout,
}

impl WidgetRunStatus {
    /// Parse a wire status; unknown values fall back to `error` so a malformed
    /// payload cannot paint a success state. (Also the run-history drawer's
    /// index-entry parser, T175.)
    pub fn from_str(value: &str) -> Self {
        match value {
            "ok" => Self::Ok,
            "timeout" => Self::Timeout,
            _ => Self::Error,
        }
    }
}

/// The slice of React's `WidgetRun` the tile reads. `rows` keeps the JS value
/// space ([`ChartValue`]) so the inference pass sees real cells; `row_count`
/// is the run's own count (it can exceed `rows.len()` when truncated).
#[derive(Clone, Debug)]
pub struct WidgetRunVm {
    pub status: WidgetRunStatus,
    pub error: Option<String>,
    pub row_count: u64,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<ChartValue>>,
    pub alert_fired: bool,
}

impl WidgetRunVm {
    /// Build from the wire fields (`status` is the wire string).
    pub fn from_wire(
        status: &str,
        error: Option<String>,
        row_count: u64,
        columns: Vec<String>,
        rows: Vec<Vec<ChartValue>>,
        alert_fired: bool,
    ) -> Self {
        Self {
            status: WidgetRunStatus::from_str(status),
            error,
            row_count,
            columns,
            rows,
            alert_fired,
        }
    }
}

/// `hasRenderableChart` (`lib/dashboard/runToChart.ts`), verbatim:
/// `!!(chartData && chartData.data.length > 0 && chartConfig.yAxes.length > 0)`.
/// The seam hands over the points slice, so `chartData.data` is the slice.
pub fn has_renderable_chart(data: Option<&[ChartDataPoint]>, config: &ChartConfig) -> bool {
    data.is_some_and(|points| !points.is_empty()) && !config.y_axes.is_empty()
}

/// `widgetRunToStatementResult` (`lib/dashboard/runToResult.ts`): the run
/// snapshot adapted for the chart pipeline — columns typed `unknown`
/// (`nullable`, which inference never reads), rows passed through. T030 will
/// promote this to the shared support module; until then the tile owns its
/// copy.
pub fn widget_run_to_chart_result(run: &WidgetRunVm) -> ChartResult {
    ChartResult {
        columns: run
            .columns
            .iter()
            .map(|name| inference::ChartColumn {
                name: name.clone(),
                data_type: "unknown".to_owned(),
            })
            .collect(),
        rows: run.rows.clone(),
    }
}

/// The overlay's `fields` memo: `inferAllFields(widgetRunToStatementResult(run))`.
/// React wraps it in `try { … } catch { [] }`; the port cannot throw, so the
/// catch arm is unreachable (and documented).
pub fn run_fields(run: &WidgetRunVm) -> Vec<inference::ChartField> {
    inference::infer_all_fields(&widget_run_to_chart_result(run))
}

/// The table mode's `tableColumns` memo: one `ColumnDef` per run column
/// (`{ id: name, name, type: 'unknown' }`).
fn table_columns(run: &WidgetRunVm) -> Vec<GridColumn> {
    run.columns
        .iter()
        .map(|name| GridColumn::new(name.clone()))
        .collect()
}

/// Render a run using the shared grid with keys scoped to the caller.
pub fn table_grid(run: &WidgetRunVm, prefix: &str, dark: bool) -> El {
    let columns = table_columns(run);
    let rows: Vec<Vec<String>> = run
        .rows
        .iter()
        .map(|cells| cells.iter().map(inference::js_string).collect())
        .collect();
    GridTable::new(format!("{prefix}-grid"), &columns)
        .rows(rows)
        .grow()
        .build(dark)
}
