//! Per-tab query, structure and widget results retained by the workspace.
use super::AppState;
use crate::components::chart::{
    chart_canvas::ChartConfig,
    chart_view::{ColumnInfo, StatementCell, StatementResult},
    native_export::ChartExportStatus,
    native_pipeline::NativeChartPipeline,
};
use crate::data_grid::DataGrid;
use crate::types::{ResultView, Section};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use datazen_ui_api::{StepExecutionResult, WorkflowExecutionResult};

#[derive(Debug, Default)]
pub(crate) struct ChartState {
    pub(crate) view: ResultView,
    pub(crate) config: Option<ChartConfig>,
    pub(crate) expanded: bool,
    pub(crate) split: bool,
    pub(crate) axes_collapsed: bool,
    pub(crate) axis_open: HashMap<String, bool>,
    pub(crate) export_open: bool,
    pub(crate) export: Option<ChartExportStatus>,
}

impl ChartState {
    pub(crate) fn statement(grid: &DataGrid, max_rows: usize) -> StatementResult {
        let columns = (0..grid.cols)
            .map(|index| ColumnInfo {
                name: grid.column_name(index).unwrap_or_default().to_owned(),
                data_type: grid.query_column_type(index).unwrap_or_default().to_owned(),
            })
            .collect::<Vec<_>>();
        let rows = (0..grid.total_rows().min(max_rows as u32))
            .map(|row| {
                columns
                    .iter()
                    .enumerate()
                    .map(|(index, _)| {
                        if grid.is_result_null(row as usize, index as u32) {
                            return StatementCell::Null;
                        }
                        StatementCell::Text(grid.unfiltered_cell(row as usize, index as u32))
                    })
                    .collect()
            })
            .collect();
        StatementResult { columns, rows }
    }

    pub(crate) fn available(grid: &DataGrid) -> bool {
        grid.total_rows() > 0 && NativeChartPipeline::is_chartable(&Self::statement(grid, 50))
    }

    pub(crate) fn dismiss_overlays(&mut self) {
        self.expanded = false;
        self.export_open = false;
        self.axis_open.clear();
    }
}

#[derive(Default)]
pub(crate) struct WorkflowStepChart {
    pub(crate) config: Option<ChartConfig>,
    pub(crate) chart: bool,
    pub(crate) expanded: bool,
    pub(crate) split: bool,
    pub(crate) export_open: bool,
}

impl WorkflowStepChart {
    pub(crate) fn reset_presentation(&mut self) -> bool {
        *self = Self { config: self.config.take(), ..Self::default() };
        self.config.is_some()
    }
}

impl AppState {
    pub(crate) fn workflow_step_is_chart(&self, step: &str) -> bool {
        self.workflow_chart_steps.get(step).is_some_and(|view| view.chart)
    }

    pub fn set_workflow_step_chart(&mut self, step: &str, chart: bool) {
        self.retire_workflow_csv_picker();
        if let Some(view) = self.workflow_chart_steps.get_mut(step) {
            view.chart = chart;
        } else if chart {
            self.workflow_chart_steps.entry(step.into()).or_default().chart = true;
        }
        if !chart {
            *self.workflow_chart_renderers.get_mut() = None;
        }
    }
}

#[cfg(test)]
#[path = "results/workflow_step_chart_tests.rs"]
mod workflow_step_chart_tests;

/// The rendered Workflow step's exact report. A picker is not an additional
/// report owner, and a replacement cannot reuse the same allocation identity.
#[derive(Clone)]
pub(crate) struct WorkflowStepSource {
    panel: String,
    report: Weak<WorkflowExecutionResult>,
    ordinal: usize,
    view: ResultView,
}

impl WorkflowStepSource {
    fn active(
        state: &AppState,
        view: ResultView,
    ) -> Option<(&str, &Arc<WorkflowExecutionResult>, usize, &StepExecutionResult)> {
        if state.active != Section::Workflows {
            return None;
        }
        let panel = state.active_workflow_panel()?;
        let report = panel.execution_report()?;
        let ordinal = state.workflow_active_step?;
        let step = report.steps.get(ordinal)?;
        let showing_chart = state.workflow_step_is_chart(&step.step_id);
        (showing_chart == (view == ResultView::Chart)).then_some((panel.id(), report, ordinal, step))
    }

    pub(crate) fn capture(state: &AppState, view: ResultView) -> Option<Self> {
        let (panel, report, ordinal, _) = Self::active(state, view)?;
        Some(Self {
            panel: panel.to_owned(),
            report: Arc::downgrade(report),
            ordinal,
            view,
        })
    }

    pub(crate) fn resolve<'a>(&self, state: &'a AppState) -> Option<&'a StepExecutionResult> {
        let (panel, report, ordinal, step) = Self::active(state, self.view)?;
        (panel == self.panel
            && ordinal == self.ordinal
            && std::ptr::eq(self.report.as_ptr(), Arc::as_ptr(report)))
            .then_some(step)
    }
}

pub(crate) struct WorkflowChartExport {
    pub(crate) id: u64,
    pub(crate) owner: WorkflowStepSource,
    pub(crate) status: ChartExportStatus,
}

#[derive(Debug)]
pub(crate) enum NativeQueryExportStatus {
    ChoosingFile,
    Saving,
    Saved,
    Cancelled,
    Failed(String),
}

impl NativeQueryExportStatus {
    pub(crate) fn busy(&self) -> bool {
        matches!(self, Self::ChoosingFile | Self::Saving)
    }
}

/// A3: one query result tab. Multiple executions produce multiple tabs; pinned
/// tabs stay across later runs.
#[derive(Debug, Default)]
pub struct QueryResultTab {
    pub id: u32,
    pub label: String,
    pub generation: Option<u32>,
    pub execution_stats: Option<datazen_ui_api::QueryExecutionStats>,
    pub(crate) executed_sql: String,
    pub(crate) owner_editor_tab: Option<u32>,
    pub(crate) owner_target: Option<datazen_ui_api::NativeQueryDatabase>,
    pub(crate) result_edits: super::result_edits::ResultEdits,
    pub error_key: Option<&'static str>,
    pub(crate) error_message: Option<String>,
    pub error_copied_until: Option<f64>,
    pub(crate) artifact: Option<datazen_ui_api::NativeQueryArtifact>,
    pub(crate) published_export_review: Option<String>,
    pub(crate) published_results: Option<datazen_ui_api::NativePublishedQueryResults>,
    pub(crate) published_export:
        crate::components::query::query_artifact_export::ArtifactExportState,
    pub(crate) export_status: Option<NativeQueryExportStatus>,
    pub(crate) auto_chart: bool,
    pub(crate) chart: ChartState,
    pub grid: Option<DataGrid>,
    pub pinned: bool,
}

/// Query plan work is owned by the editor and cannot publish into a newer run.
pub(crate) struct NativeExplainState {
    pub(crate) tab_id: u32,
    pub(crate) generation: u32,
    pub(crate) outcome: Option<Result<datazen_ui_api::ExplainResult, String>>,
    pub(crate) tree_overrides: crate::components::query::explain_plan_tree::ExpandOverrides,
}

/// One table's structure read state (E1): the generation the entry waits
/// on, its loading and error marks, and the four-part answer once it
/// lands. Render functions read the data; the honest states say
/// themselves instead of drawing a phantom empty table.
pub struct StructureState {
    pub generation: u32,
    pub loading: bool,
    pub error: Option<String>,
    pub data: Option<datazen_ui_api::TableStructure>,
}

/// One widget's bars read state (E2): the generation the entry waits on,
/// its loading and error marks, and the chart's answer once it lands.
pub struct WidgetBarsState {
    pub generation: u32,
    pub loading: bool,
    pub error: Option<String>,
    pub bars: Option<Vec<(String, u32)>>,
}

/// A4: one step in the FK navigation breadcrumb trail.
#[derive(Clone, Debug, PartialEq)]
pub struct FkBreadcrumb {
    pub label: String,
    pub table: String,
    pub page: u32,
    pub sort: Option<datazen_ui_api::ColumnSort>,
    pub filter: Option<datazen_ui_api::ColumnFilter>,
    pub(crate) structured_filter: Vec<datazen_ui_api::FilterCondition>,
    pub(crate) structured_logic: datazen_ui_api::FilterConnector,
    pub(crate) bound: Option<datazen_ui_api::NativeStructureTarget>,
    pub(crate) bound_filter: Option<datazen_ui_api::native_navigator_objects::ValuePredicate>,
}
