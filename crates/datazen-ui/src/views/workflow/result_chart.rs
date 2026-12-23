//! Workflow result chart mounted with the shared native chart components.
use std::{cell::RefCell, rc::Rc};

use datazen_ui_api::NativeChartExportOwner;
use rune::{col, El, Tx};

use crate::{
    components::chart::{
        axis_configurator::AxisConfigurator,
        chart_toolbar::ExportFormat,
        chart_view::{AREA_KEY, OVERLAY_AREA_KEY},
        native_export::{prepare, save_destination, settle, ChartExportStatus},
        native_pipeline::NativeChartPipeline,
    },
    AppState, Section,
};

use super::step_result_utils::{StatementResult, StepExecutionResult};

#[derive(PartialEq, Eq, Clone)]
struct ChartOwner {
    panel: Option<String>,
    step: String,
}

impl ChartOwner {
    fn is_current(&self, state: &AppState) -> bool {
        state.active == Section::Workflows
            && state.workflow_active_panel == self.panel
            && state.workflow_step_chart.contains(&self.step)
            && state
                .active_workflow_panel()
                .and_then(|panel| panel.execution_result())
                .zip(state.workflow_active_step)
                .and_then(|(result, index)| result.steps.get(index))
                .is_some_and(|step| step.step_id == self.step)
    }
}

pub(crate) struct ImageExport {
    id: u64,
    owner: ChartOwner,
    status: ChartExportStatus,
}

fn begin_export(
    state: &mut AppState,
    tx: &mut Tx,
    owner: ChartOwner,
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
    let Some(svg) = svg else {
        state.workflow_chart_image_export = Some(ImageExport {
            id,
            owner,
            status: ChartExportStatus::Failed("The chart could not be prepared for export.".into()),
        });
        return;
    };
    state.workflow_chart_image_export = Some(ImageExport {
        id,
        owner: owner.clone(),
        status: ChartExportStatus::ChoosingFile,
    });
    tx.save_file(
        save_destination(format),
        move |state: &mut AppState, destination, _| {
            if !state
                .workflow_chart_image_export
                .as_ref()
                .is_some_and(|export| {
                    export.id == id && matches!(export.status, ChartExportStatus::ChoosingFile)
                })
            {
                return;
            }
            state.workflow_chart_image_export = if owner.is_current(state) {
                settle(
                    state,
                    NativeChartExportOwner::Workflow(id),
                    format,
                    svg,
                    destination,
                )
                .map(|status| ImageExport { id, owner, status })
            } else {
                None
            };
        },
    );
}

pub(crate) fn finish_export(state: &mut AppState, id: u64, result: Result<(), String>) {
    if let Some(export) = state
        .workflow_chart_image_export
        .as_mut()
        .filter(|export| export.id == id && matches!(export.status, ChartExportStatus::Saving))
    {
        export.status = match result {
            Ok(()) => ChartExportStatus::Saved,
            Err(error) => ChartExportStatus::Failed(error),
        };
    }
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
    let chart_result = ChartStatementResult {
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
    };

    let pipeline = NativeChartPipeline::new(&chart_result);
    let fields = pipeline.infer_fields(&chart_result);
    let recommendation = pipeline.recommend(&fields, statement.rows.len());
    let axis_recommendation = pipeline.axis_recommendation(statement.rows.len());
    let saved = state.workflow_chart_configs.get(&step.step_id);
    let config = sync_config(saved, recommendation.as_ref(), &fields).config;

    let step_id = step.step_id.clone();
    let chart_key = (state.workflow_active_panel.clone(), step_id.clone());
    let engines = {
        let mut retained = state.workflow_chart_renderers.borrow_mut();
        if retained.as_ref().is_none_or(|(key, _)| key != &chart_key) {
            *retained = Some((chart_key, Default::default()));
        }
        retained
            .as_ref()
            .map(|(_, engines)| engines.clone())
            .unwrap_or_default()
    };
    let expanded = state.workflow_chart_expanded.contains(&step_id);
    let split = state.workflow_chart_split.contains(&step_id);
    let export_open = state.workflow_chart_export_open.contains(&step_id);
    let owner = ChartOwner {
        panel: state.workflow_active_panel.clone(),
        step: step_id.clone(),
    };
    let export = state.workflow_chart_image_export.as_ref();
    let can_export =
        !config.y_axes.is_empty() && !export.is_some_and(|export| export.status.busy());
    let status = export
        .filter(|export| export.owner == owner)
        .map(|export| &export.status);
    let dimensions = rune::memo::layout_size(if expanded { OVERLAY_AREA_KEY } else { AREA_KEY });
    let export_engines = engines.clone();
    let export_result = chart_result.clone();
    let export_config = config.clone();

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
        let svg = dimensions.and_then(|size| {
            prepare(
                &export_engines,
                &export_result,
                &export_config,
                split && !expanded,
                dark,
                size,
            )
        });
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
