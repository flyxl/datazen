use crate::ui::layout::Flexible;
use std::{cell::RefCell, rc::Rc};

use datazen_ui_api::NativeChartExportOwner;
use rune::{col, El, Tx};

use crate::{
    components::chart::{
        axis_configurator::AxisConfigurator,
        chart_canvas::ChartConfig,
        chart_toolbar::ExportFormat,
        chart_view::{sync_config, ChartPipeline, ChartRecommendation, ChartView, StatementResult},
        native_export::{save_destination, settle, snapshot, ChartExportStatus},
        native_pipeline::NativeChartPipeline,
    },
    AppState,
};

use super::step_result_utils::{StepExecutionResult, StepRows};

use crate::components::chart::renderers::NativeChartRenderers;
use crate::state_def::{WorkflowChartExport, WorkflowStepChart, WorkflowStepSource};
use crate::types::ResultView;

fn begin_export(
    state: &mut AppState,
    tx: &mut Tx,
    owner: &WorkflowStepSource,
    format: ExportFormat,
    image: impl FnOnce() -> Option<String>,
) {
    if state
        .workflow.workflow_chart_image_export
        .as_ref()
        .is_some_and(|export| export.status.busy())
    {
        return;
    }
    let Some(step) = owner.resolve(state) else {
        return;
    };
    let step_id = step.step_id.clone();
    if let Some(view) = state.workflow.workflow_chart_steps.get_mut(step_id.as_str()) {
        view.export_open = false;
    }
    let svg = image();
    state.workflow.workflow_chart_export_id = state.workflow.workflow_chart_export_id.wrapping_add(1);
    let id = state.workflow.workflow_chart_export_id;
    state.workflow.workflow_chart_image_export = Some(WorkflowChartExport {
        id,
        owner: owner.clone(),
        status: ChartExportStatus::prepared(&svg),
    });
    let Some(svg) = svg else { return };
    tx.save_file(
        save_destination(format),
        move |state: &mut AppState, destination, _| {
            let Some(export) = state.workflow.workflow_chart_image_export.take_if(|export| {
                export.id == id && matches!(export.status, ChartExportStatus::ChoosingFile)
            }) else {
                return;
            };
            if export.owner.resolve(state).is_some() {
                state.workflow.workflow_chart_image_export = settle(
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
    let Some((step_id, controls)) = state.workflow.workflow_chart_steps.get_key_value(step.step_id.as_str()) else {
        return col().flex_height();
    };
    let plot = StepChartData::new(rows);
    let config = plot.config(controls.config.as_ref());
    let recommendation = plot.recommendation.clone();
    let WorkflowStepChart { expanded, split, export_open, .. } = *controls;

    let on_flag = |action: fn(&mut WorkflowStepChart)| {
        let step_id = Rc::clone(step_id);
        move |state: &mut AppState| {
            if let Some(view) = state.workflow.workflow_chart_steps.get_mut(step_id.as_ref()) {
                action(view);
            }
        }
    };
    let chart_key = (state.workflow.workflow_active_panel.clone(), step.step_id.clone());
    let engines = NativeChartRenderers::retained(
        &state.workflow.workflow_chart_renderers,
        chart_key,
        Default::default,
    );
    let owner = WorkflowStepSource::capture(state, ResultView::Chart);
    let export = state.workflow.workflow_chart_image_export.as_ref();
    let can_export = owner.is_some()
        && !config.y_axes.is_empty()
        && !export.is_some_and(|export| export.status.busy());
    let status = export
        .filter(|export| export.owner.resolve(state).is_some())
        .map(|export| &export.status);
    let image = snapshot(&engines, &plot.result, &config, split, expanded, dark);
    let axes = Rc::new(RefCell::new(Vec::new()));
    let axis_layers = Rc::clone(&axes);
    let collapsed = state.workflow.workflow_chart_axes_collapsed;
    let open_axes = state.workflow.workflow_chart_axis_open.clone();

    let mut view = ChartView::<AppState>::new(&plot.result, &plot.pipeline, &config, move |kind| engines.renderer(kind))
        .modal_expansion(true)
        .expanded(expanded)
        .split_view(split)
        .show_export(can_export)
        .overlay_status(status.and_then(ChartExportStatus::message))
        .export_open(export_open)
        .on_change({
            let step_id = Rc::clone(step_id);
            move |state, config| {
                if let Some(view) = state.workflow.workflow_chart_steps.get_mut(step_id.as_ref()) {
                    view.config = Some(config);
                }
            }
        })
        .axis_configurator(move |slot| {
            let mut axes = AxisConfigurator::<AppState>::new(
                slot.fields,
                slot.config,
                recommendation.as_ref(),
            )
            .collapsed(collapsed)
            .on_collapsed(|state, collapsed| state.workflow.workflow_chart_axes_collapsed = collapsed)
            .on_select_open(open_axes.clone(), |state, key, open| {
                state.workflow.workflow_chart_axis_open.clear();
                if open {
                    state.workflow.workflow_chart_axis_open.insert(key.to_owned(), true);
                }
            });
            if let Some(change) = slot.on_change.clone() {
                axes = axes.on_change(move |state, config| change(state, config));
            }
            axes.build(dark, &mut axis_layers.borrow_mut())
        });
    view = view
        .on_toggle_split(on_flag(|view| view.split = !view.split))
        .on_expand(on_flag(|view| view.expanded = true))
        .on_close({
            let close = on_flag(|view| view.expanded = false);
            move |state| {
                close(state);
                state.workflow.workflow_chart_axis_open.clear();
            }
        })
        .on_export_toggle(on_flag(|view| view.export_open = !view.export_open))
        .on_export_close(on_flag(|view| view.export_open = false));
    if let Some(owner) = owner {
        view = view.on_export_tx(move |state, tx, format| {
            begin_export(state, tx, &owner, format, &image);
        });
    }
    let step_id = Rc::clone(step_id);
    view = view.on_data_point_click(move |state, _index| {
        state.set_workflow_step_chart(&step_id, false);
    });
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
}

impl StepChartData {
    pub(super) fn new(rows: &StepRows<'_>) -> Self {
        let result = Rc::new(step_chart_result(rows));
        let pipeline = NativeChartPipeline::new(&result);
        let recommendation = pipeline.recommend(&pipeline.infer_fields(&result), rows.len());
        Self {
            result,
            pipeline,
            recommendation,
        }
    }

    pub(super) fn config(&self, saved: Option<&ChartConfig>) -> ChartConfig {
        sync_config(
            saved,
            self.recommendation.as_ref(),
            &self.pipeline.infer_fields(&self.result),
        )
        .config
    }
}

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
