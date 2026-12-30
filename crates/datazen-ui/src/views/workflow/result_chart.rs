//! Workflow result chart mounted with the shared native chart components.
use std::{cell::RefCell, rc::Rc};

use datazen_ui_api::NativeChartExportOwner;
use rune::{col, El, Tx};

use crate::{
    components::chart::{
        axis_configurator::AxisConfigurator,
        chart_toolbar::ExportFormat,
        native_export::{save_destination, settle, snapshot, ChartExportStatus},
        native_pipeline::NativeChartPipeline,
    },
    AppState,
};

use super::step_result_utils::{StatementResult, StepExecutionResult};

use crate::components::chart::renderers::NativeChartRenderers;
use crate::state_def::{WorkflowChartExport, WorkflowChartOwner};

fn begin_export(
    state: &mut AppState,
    tx: &mut Tx,
    owner: WorkflowChartOwner,
    format: ExportFormat,
    svg: Option<String>,
) {
    if !owner.is_current(state)
        || state
            .workflow_chart_image_export
            .as_ref()
            .is_some_and(|export| export.status.busy())
    {
        return;
    }
    state.workflow_chart_export_open.remove(&owner.step);
    state.workflow_chart_export_id = state.workflow_chart_export_id.wrapping_add(1);
    let id = state.workflow_chart_export_id;
    state.workflow_chart_image_export = Some(WorkflowChartExport {
        id,
        owner,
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
            if export.owner.is_current(state) {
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
    statement: &StatementResult,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    use crate::components::chart::chart_view::{
        sync_config, ChartPipeline, ChartView, ColumnInfo, StatementCell,
        StatementResult as ChartStatementResult, MAX_CHART_ROWS,
    };
    use serde_json::Value;

    // The chart mirror of the step's statement result (the columns and rows
    // the pipeline reads; non-scalar cells ride as the chart value space's
    // null arm).
    let chart_result = Rc::new(ChartStatementResult {
        columns: statement
            .columns
            .iter()
            .map(|column| ColumnInfo {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
            })
            .collect(),
        rows: statement
            .rows
            .iter()
            .take(MAX_CHART_ROWS)
            .map(|row| {
                row.iter()
                    .map(|cell| match cell.as_ref() {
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
    });

    let pipeline = NativeChartPipeline::new(&chart_result);
    let fields = pipeline.infer_fields(&chart_result);
    let recommendation = pipeline.recommend(&fields, statement.rows.len());
    let axis_recommendation = pipeline.axis_recommendation(statement.rows.len());
    let saved = state.workflow_chart_configs.get(&step.step_id);
    let config = sync_config(saved, recommendation.as_ref(), &fields).config;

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
    let owner = WorkflowChartOwner {
        panel: state.workflow_active_panel.clone(),
        step: step_id.clone(),
    };
    let export = state.workflow_chart_image_export.as_ref();
    let can_export =
        !config.y_axes.is_empty() && !export.is_some_and(|export| export.status.busy());
    let status = export
        .filter(|export| export.owner == owner)
        .map(|export| &export.status);
    let image = snapshot(&engines, &chart_result, &config, split, expanded, dark);
    let axes = Rc::new(RefCell::new(Vec::new()));
    let axis_layers = Rc::clone(&axes);
    let collapsed = state.workflow_chart_axes_collapsed;
    let open_axes = state.workflow_chart_axis_open.clone();

    let mut view = ChartView::<AppState>::new(&chart_result, &pipeline, &config)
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
                axis_recommendation.as_ref(),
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
    view = view.on_export_tx(move |state, tx, format| {
        let svg = image();
        begin_export(state, tx, owner.clone(), format, svg);
    });
    {
        let step_id = step.step_id.clone();
        view = view.on_data_point_click(move |state, _index| {
            state.set_workflow_step_chart(&step_id, false);
        });
    }
    let chart = view.build(dark, layer);
    layer.append(&mut axes.borrow_mut());
    col()
        .grow(1.0)
        .min_h(0.0)
        .children(
            status
                .filter(|_| !expanded)
                .and_then(|status| status.view(dark)),
        )
        .child(chart)
}
