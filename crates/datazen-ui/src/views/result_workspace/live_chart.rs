use std::{cell::RefCell, collections::HashMap, rc::Rc};

use rune::{col, text, El, FileDialogOptions, Tx};

use crate::components::chart::{
    axis_configurator::{AxisConfigurator, AxisRecommendation},
    chart_canvas::{
        AggregationType, ChartConfig, ChartField, ChartSort, ChartValue, InferredFieldType,
    },
    chart_toolbar::ExportFormat,
    chart_view::{
        render_config, sync_config, ChartPipeline, ChartRecommendation, ChartView, ColumnInfo,
        StatementCell, StatementResult, TransformResult, MAX_CHART_ROWS,
    },
    transform::transform_data,
};
use crate::{data_grid::DataGrid, types::ResultView, AppState};

use crate::support::{chart_field_inference as inference, chart_recommend::recommend_chart};

#[derive(Debug, Default)]
pub(crate) struct ChartState {
    pub(crate) view: ResultView,
    config: Option<ChartConfig>,
    expanded: bool,
    split: bool,
    axes_collapsed: bool,
    axis_open: HashMap<String, bool>,
    export_open: bool,
    export: Option<ChartExportStatus>,
}

impl ChartState {
    pub(crate) fn dismiss_overlays(&mut self) {
        self.expanded = false;
        self.export_open = false;
        self.axis_open.clear();
    }
}

#[derive(Debug)]
enum ChartExportStatus {
    ChoosingFile,
    Saving,
    Saved,
    Failed(String),
}

impl ChartExportStatus {
    fn busy(&self) -> bool {
        matches!(self, Self::ChoosingFile | Self::Saving)
    }
}

fn active_chart(state: &mut AppState, id: u32) -> Option<&mut ChartState> {
    if state.active != crate::Section::Workspace
        || !crate::views::query_selected(state)
        || state.selected_query_result != Some(id)
        || state.effective_result_view() != ResultView::Chart
    {
        return None;
    }
    state
        .query_result_tabs
        .iter_mut()
        .find(|tab| tab.id == id)
        .map(|tab| &mut tab.chart)
}

fn statement(grid: &DataGrid, max_rows: usize) -> StatementResult {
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
    grid.total_rows() > 0 && inference::is_chartable_result(&inference_input(&statement(grid, 50)))
}

fn inference_input(result: &StatementResult) -> inference::ChartResult {
    inference::ChartResult {
        columns: result
            .columns
            .iter()
            .map(|column| inference::ChartColumn {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
            })
            .collect(),
        rows: result
            .rows
            .iter()
            .take(50)
            .map(|row| {
                row.iter()
                    .map(|cell| match cell {
                        StatementCell::Text(value) => inference::ChartValue::String(value.clone()),
                        StatementCell::Number(value) => inference::ChartValue::Number(*value),
                        StatementCell::Bool(value) => inference::ChartValue::Bool(*value),
                        StatementCell::Null => inference::ChartValue::Null,
                        StatementCell::NonScalar => inference::ChartValue::Object,
                    })
                    .collect()
            })
            .collect(),
    }
}

struct QueryChartPipeline(Vec<inference::ChartField>);

impl ChartPipeline for QueryChartPipeline {
    fn infer_fields(&self, _: &StatementResult) -> Vec<ChartField> {
        self.0
            .iter()
            .map(|field| ChartField {
                name: field.name.clone(),
                data_type: field.data_type.clone(),
                inferred_type: match field.inferred_type {
                    inference::InferredFieldType::Numeric => InferredFieldType::Numeric,
                    inference::InferredFieldType::Datetime => InferredFieldType::Datetime,
                    inference::InferredFieldType::Categorical => InferredFieldType::Categorical,
                    inference::InferredFieldType::Boolean => InferredFieldType::Boolean,
                    inference::InferredFieldType::Unknown => InferredFieldType::Unknown,
                },
                distinct_count: Some(field.distinct_count as u64),
                sample_values: field
                    .sample_values
                    .iter()
                    .cloned()
                    .map(ChartValue::Text)
                    .collect(),
            })
            .collect()
    }

    fn recommend(&self, _: &[ChartField], row_count: usize) -> Option<ChartRecommendation> {
        let rec = recommend_chart(&self.0, row_count)?;
        Some(ChartRecommendation {
            chart_type: rec.chart_type,
            x_axis: rec.xAxis,
            y_axes: rec.yAxes,
            group_by: rec.group_by,
            aggregation: rec.aggregation,
        })
    }

    fn transform(&self, result: &StatementResult, config: &ChartConfig) -> TransformResult {
        transform_data(result, config)
    }
}

pub(crate) fn build(
    state: &AppState, grid: &DataGrid, dark: bool, layer: &mut Vec<El>,
) -> (El, Option<El>) {
    let id = state.selected_query_result;
    let tab = state
        .query_result_tabs
        .iter()
        .find(|tab| Some(tab.id) == id);
    let defaults = ChartState::default();
    let chart = tab.map_or(&defaults, |tab| &tab.chart);
    let result = statement(grid, MAX_CHART_ROWS);
    let pipeline = QueryChartPipeline(inference::infer_all_fields(&inference_input(&result)));
    let fields = pipeline.infer_fields(&result);
    let recommendation = pipeline.recommend(&fields, grid.total_rows() as usize);
    let axis_recommendation =
        recommend_chart(&pipeline.0, grid.total_rows() as usize).map(|rec| AxisRecommendation {
            reason: rec.reason.to_owned(),
        });
    let config = sync_config(chart.config.as_ref(), recommendation.as_ref(), &fields).config;
    let renderers = {
        let mut current = state.query_chart_renderers.borrow_mut();
        let key = id.unwrap_or(0);
        if current.as_ref().is_none_or(|(owner, _)| key != *owner) {
            *current = Some((
                key,
                crate::components::chart::renderers::NativeChartRenderers::default()
                    .with_local_clock(),
            ));
        }
        current
            .as_ref()
            .map(|(_, renderers)| renderers.clone())
            .unwrap_or_default()
    };
    let overlays = Rc::new(RefCell::new(Vec::new()));
    let axis_layers = Rc::clone(&overlays);
    let expanded = chart.expanded;
    let axis_open = chart.axis_open.clone();
    let collapsed = chart.axes_collapsed;
    let id = id.unwrap_or(0);
    let width_and_height = rune::memo::layout_size(if expanded {
        crate::components::chart::chart_view::OVERLAY_AREA_KEY
    } else {
        crate::components::chart::chart_view::AREA_KEY
    });
    let export_renderers = renderers.clone();
    let is_split = chart.split && !expanded && config.y_axes.len() > 1;
    let export_config = config.clone();
    let export_result = Rc::new(result.clone());
    let can_export =
        !config.y_axes.is_empty() && !chart.export.as_ref().is_some_and(ChartExportStatus::busy);
    let mut view = ChartView::<AppState>::new(&result, &pipeline, &config)
        .renderer_factory(move |kind| renderers.renderer(kind))
        .show_export(can_export)
        .export_open(chart.export_open)
        .on_export_toggle(move |state| {
            if let Some(chart) = active_chart(state, id) {
                chart.export_open = !chart.export_open;
            }
        })
        .on_export_close(move |state| {
            if let Some(chart) = active_chart(state, id) {
                chart.export_open = false;
            }
        })
        .on_export_tx(move |state, tx, format| {
            let Some(chart) = active_chart(state, id) else {
                return;
            };
            if chart.export.as_ref().is_some_and(ChartExportStatus::busy) {
                return;
            }
            chart.export_open = false;
            let transform = transform_data(&export_result, &export_config);
            let render = render_config(&export_config, &transform.series_keys);
            let configs = if is_split {
                export_config
                    .y_axes
                    .iter()
                    .map(|key| ChartConfig {
                        y_axes: vec![key.clone()],
                        ..render.clone()
                    })
                    .collect::<Vec<_>>()
            } else {
                vec![render]
            };
            let svg = width_and_height
                .and_then(|size| export_renderers.export_svg(&configs, &transform.data, dark, size))
                .filter(|svg| svg.len() <= 16 * 1024 * 1024);
            if let Some(svg) = svg {
                chart.export = Some(ChartExportStatus::ChoosingFile);
                choose_export_path(tx, id, format, svg);
            } else {
                chart.export = Some(ChartExportStatus::Failed(
                    "The chart could not be prepared for export.".into(),
                ));
            }
        })
        .modal_expansion(true)
        .split_view(chart.split)
        .expanded(expanded)
        .on_change(move |state, config| {
            if let Some(chart) = active_chart(state, id) {
                chart.config = Some(config);
            }
        })
        .on_toggle_split(move |state| {
            if let Some(chart) = active_chart(state, id) {
                chart.split = !chart.split;
            }
        })
        .on_expand(move |state| {
            if let Some(chart) = active_chart(state, id) {
                chart.expanded = true;
            }
        })
        .on_close(move |state| {
            if let Some(chart) = active_chart(state, id) {
                chart.dismiss_overlays();
            }
        })
        .axis_configurator(move |slot| {
            let mut panel = AxisConfigurator::<AppState>::new(
                slot.fields,
                slot.config,
                axis_recommendation.as_ref(),
            )
            .collapsed(collapsed)
            .on_collapsed(move |state, collapsed| {
                if let Some(chart) = active_chart(state, id) {
                    chart.axes_collapsed = collapsed;
                }
            })
            .on_select_open(axis_open.clone(), move |state, key, open| {
                if let Some(chart) = active_chart(state, id) {
                    chart.axis_open.clear();
                    if open {
                        chart.axis_open.insert(key.to_owned(), true);
                    }
                }
            });
            if let Some(change) = slot.on_change.clone() {
                panel = panel.on_change(move |state, config| change(state, config));
            }
            panel.build(dark, &mut axis_layers.borrow_mut())
        });
    // Only a one-to-one transform preserves the result row index.
    if config.aggregation == AggregationType::None
        && config.group_by.is_none()
        && config.sort_by == ChartSort::None
    {
        view = view.on_data_point_click(move |state, row| {
            if active_chart(state, id).is_some() {
                state.set_result_view(ResultView::Table);
                if let Some(grid) = state.result_grid.as_mut() {
                    grid.select(row as u32, 0);
                }
            }
        });
    }
    let mut chart_layers = Vec::new();
    let body = view.build(dark, &mut chart_layers);
    layer.extend(chart_layers);
    layer.append(&mut overlays.borrow_mut());
    let action = crate::views::dashboard::native_attach::query_trigger(state, &config, dark);
    let surface = col()
        .key("result-chart")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .children(export_status(chart, dark))
        .child(body);
    (surface, action)
}

fn export_status(chart: &ChartState, dark: bool) -> Option<El> {
    let (key, message) = match chart.export.as_ref()? {
        ChartExportStatus::ChoosingFile => return None,
        ChartExportStatus::Saving => (
            "chart-export-saving",
            crate::i18n::t("export.exporting").to_owned(),
        ),
        ChartExportStatus::Saved => (
            "chart-export-saved",
            crate::i18n::t("export.success").to_owned(),
        ),
        ChartExportStatus::Failed(error) => ("chart-export-error", error.clone()),
    };
    let kit = crate::ui::kit::kit(dark);
    Some(
        text(message)
            .font(kit.ty.text_xsmall)
            .color(kit.c.text_muted)
            .role("status")
            .key(key),
    )
}

fn choose_export_path(tx: &mut Tx, id: u32, format: ExportFormat, svg: String) {
    let png = format == ExportFormat::Png;
    let extension = if png { "png" } else { "svg" };
    let name = format!(
        "chart-{}.{extension}",
        chrono::Utc::now().timestamp_millis()
    );
    let picker = FileDialogOptions {
        title: crate::i18n::t("export.export").into(),
        file_name: Some(name),
        ..Default::default()
    }
    .filter(format.menu_label(), &[extension]);
    tx.save_file(picker, move |state: &mut AppState, result, _| {
        let Some(chart) = active_chart(state, id) else {
            if let Some(tab) = state.retained_query_result_mut(id) {
                tab.chart.export = None;
            }
            return;
        };
        if !matches!(chart.export, Some(ChartExportStatus::ChoosingFile)) {
            return;
        }
        let status = match result {
            Ok(Some(destination)) => {
                if state
                    .desktop
                    .begin_job(datazen_ui_api::AdapterJob::SaveNativeChart {
                        result_id: id,
                        png,
                        svg,
                        destination,
                    })
                {
                    Some(ChartExportStatus::Saving)
                } else {
                    Some(ChartExportStatus::Failed(
                        "The chart export did not start.".into(),
                    ))
                }
            }
            Ok(None) => None,
            Err(_) => Some(ChartExportStatus::Failed(
                "The file picker was unavailable.".into(),
            )),
        };
        if let Some(chart) = active_chart(state, id) {
            chart.export = status;
        }
    });
}

pub(crate) fn finish_export(state: &mut AppState, id: u32, result: Result<(), String>) {
    if let Some(tab) = state.retained_query_result_mut(id) {
        if matches!(tab.chart.export, Some(ChartExportStatus::Saving)) {
            tab.chart.export = Some(match result {
                Ok(()) => ChartExportStatus::Saved,
                Err(error) => ChartExportStatus::Failed(error),
            });
        }
    }
}
