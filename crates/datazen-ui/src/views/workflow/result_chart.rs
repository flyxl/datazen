//! Workflow result chart mounted with the shared native chart components.
use crate::ui::layout::Flexible;
use std::{cell::RefCell, rc::Rc};

use datazen_ui_api::NativeChartExportOwner;
use rune::{col, El, Tx};

use crate::{
    components::chart::{
        axis_configurator::AxisConfigurator,
        chart_canvas::{ChartConfig, ChartField},
        chart_toolbar::ExportFormat,
        chart_view::{sync_config, ChartPipeline, ChartRecommendation, ChartView, StatementResult},
        native_export::{save_destination, settle, snapshot, ChartExportStatus},
        native_pipeline::NativeChartPipeline,
    },
    AppState,
};

use super::step_result_utils::{StepExecutionResult, StepRows};

use crate::components::chart::renderers::NativeChartRenderers;
use crate::state_def::{WorkflowChartExport, WorkflowStepSource};
use crate::types::ResultView;

fn begin_export(
    state: &mut AppState,
    tx: &mut Tx,
    owner: &WorkflowStepSource,
    format: ExportFormat,
    image: impl FnOnce() -> Option<String>,
) {
    if state
        .workflow_chart_image_export
        .as_ref()
        .is_some_and(|export| export.status.busy())
    {
        return;
    }
    let Some(step) = owner.resolve(state) else {
        return;
    };
    let step_id = step.step_id.clone();
    state.workflow_chart_export_open.remove(&step_id);
    let svg = image();
    state.workflow_chart_export_id = state.workflow_chart_export_id.wrapping_add(1);
    let id = state.workflow_chart_export_id;
    state.workflow_chart_image_export = Some(WorkflowChartExport {
        id,
        owner: owner.clone(),
        status: ChartExportStatus::prepared(&svg),
    });
    let Some(svg) = svg else { return };
    tx.save_file(
        save_destination(format),
        move |state: &mut AppState, destination, _| {
            let Some(export) = state.workflow_chart_image_export.take_if(|export| {
                export.id == id && matches!(export.status, ChartExportStatus::ChoosingFile)
            }) else {
                return;
            };
            if export.owner.resolve(state).is_some() {
                state.workflow_chart_image_export = settle(
                    state.desktop.as_mut(),
                    NativeChartExportOwner::Workflow(id),
                    format,
                    svg,
                    destination,
                )
                .map(|status| WorkflowChartExport { status, ..export });
            }
        },
    );
}

pub(super) fn mount(
    state: &AppState,
    step: &StepExecutionResult,
    rows: &StepRows<'_>,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let plot = StepChartData::new(rows);
    let saved = state.workflow_chart_configs.get(&step.step_id);
    let config = plot.config(saved);
    let recommendation = plot.recommendation.clone();

    let step_id = step.step_id.clone();
    let chart_key = (state.workflow_active_panel.clone(), step_id.clone());
    let engines = NativeChartRenderers::retained(
        &state.workflow_chart_renderers,
        chart_key,
        Default::default,
    );
    let expanded = state.workflow_chart_expanded.contains(&step_id);
    let split = state.workflow_chart_split.contains(&step_id);
    let export_open = state.workflow_chart_export_open.contains(&step_id);
    let owner = WorkflowStepSource::capture(state, ResultView::Chart);
    let export = state.workflow_chart_image_export.as_ref();
    let can_export = owner.is_some()
        && !config.y_axes.is_empty()
        && !export.is_some_and(|export| export.status.busy());
    let status = export
        .filter(|export| export.owner.resolve(state).is_some())
        .map(|export| &export.status);
    let image = snapshot(&engines, &plot.result, &config, split, expanded, dark);
    let axes = Rc::new(RefCell::new(Vec::new()));
    let axis_layers = Rc::clone(&axes);
    let collapsed = state.workflow_chart_axes_collapsed;
    let open_axes = state.workflow_chart_axis_open.clone();

    let mut view = ChartView::<AppState>::new(&plot.result, &plot.pipeline, &config)
        .renderer_factory(move |kind| engines.renderer(kind))
        .modal_expansion(true)
        .expanded(expanded)
        .split_view(split)
        .show_export(can_export)
        .overlay_status(status.and_then(ChartExportStatus::message))
        .export_open(export_open)
        .on_change(move |state, config| {
            state.workflow_chart_configs.insert(step_id.clone(), config);
        })
        .axis_configurator(move |slot| {
            let mut axes = AxisConfigurator::<AppState>::new(
                slot.fields,
                slot.config,
                recommendation.as_ref(),
            )
            .collapsed(collapsed)
            .on_collapsed(|state, collapsed| state.workflow_chart_axes_collapsed = collapsed)
            .on_select_open(open_axes.clone(), |state, key, open| {
                state.workflow_chart_axis_open.clear();
                if open {
                    state.workflow_chart_axis_open.insert(key.to_owned(), true);
                }
            });
            if let Some(change) = slot.on_change.clone() {
                axes = axes.on_change(move |state, config| change(state, config));
            }
            axes.build(dark, &mut axis_layers.borrow_mut())
        });
    {
        let step_id = step.step_id.clone();
        view = view.on_toggle_split(move |state| {
            if state.workflow_chart_split.contains(&step_id) {
                state.workflow_chart_split.remove(&step_id);
            } else {
                state.workflow_chart_split.insert(step_id.clone());
            }
        });
    }
    {
        let step_id = step.step_id.clone();
        view = view.on_expand(move |state| {
            state.workflow_chart_expanded.insert(step_id.clone());
        });
    }
    {
        let step_id = step.step_id.clone();
        view = view.on_close(move |state| {
            state.workflow_chart_expanded.remove(&step_id);
            state.workflow_chart_axis_open.clear();
        });
    }
    {
        let step_id = step.step_id.clone();
        view = view.on_export_toggle(move |state| {
            if state.workflow_chart_export_open.contains(&step_id) {
                state.workflow_chart_export_open.remove(&step_id);
            } else {
                state.workflow_chart_export_open.insert(step_id.clone());
            }
        });
    }
    {
        let step_id = step.step_id.clone();
        view = view.on_export_close(move |state| {
            state.workflow_chart_export_open.remove(&step_id);
        });
    }
    if let Some(owner) = owner {
        view = view.on_export_tx(move |state, tx, format| {
            begin_export(state, tx, &owner, format, &image);
        });
    }
    {
        let step_id = step.step_id.clone();
        view = view.on_data_point_click(move |state, _index| {
            state.set_workflow_step_chart(&step_id, false);
        });
    }
    let chart = view.build(dark, layer);
    layer.append(&mut axes.borrow_mut());
    col()
        .flex_height()
        .children(
            status
                .filter(|_| !expanded)
                .and_then(|status| status.view(dark)),
        )
        .child(chart)
}

pub(super) struct StepChartData {
    pub(super) result: Rc<StatementResult>,
    pub(super) pipeline: NativeChartPipeline,
    pub(super) recommendation: Option<ChartRecommendation>,
    fields: Vec<ChartField>,
}

impl StepChartData {
    pub(super) fn new(rows: &StepRows<'_>) -> Self {
        let result = Rc::new(step_chart_result(rows));
        let pipeline = NativeChartPipeline::new(&result);
        let fields = pipeline.infer_fields(&result);
        let recommendation = pipeline.recommend(&fields, rows.len());
        Self { result, pipeline, recommendation, fields }
    }

    pub(super) fn config(&self, saved: Option<&ChartConfig>) -> ChartConfig {
        sync_config(saved, self.recommendation.as_ref(), &self.fields).config
    }
}

/// Project only the sampled statement rows used by both Workflow chart mounts.
fn step_chart_result(rows: &StepRows<'_>) -> StatementResult {
    use crate::components::chart::chart_view::{
        ColumnInfo, StatementCell, StatementResult as ChartStatementResult, MAX_CHART_ROWS,
    };
    use serde_json::Value;

    ChartStatementResult {
        columns: rows
            .headers()
            .map(|(name, data_type)| ColumnInfo {
                name: name.to_owned(),
                data_type: data_type.to_owned(),
            })
            .collect(),
        rows: (0..rows.len().min(MAX_CHART_ROWS))
            .map(|index| {
                rows.row(index)
                    .map(|cell| match cell {
                        Some(Value::Number(number)) => {
                            StatementCell::Number(number.as_f64().unwrap_or_default())
                        }
                        Some(Value::String(text)) => StatementCell::Text(text.clone()),
                        Some(Value::Bool(flag)) => StatementCell::Bool(*flag),
                        Some(Value::Null) | None => StatementCell::Null,
                        _ => StatementCell::NonScalar,
                    })
                    .collect()
            })
            .collect(),
    }
}
