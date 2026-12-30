use std::{cell::RefCell, rc::Rc};

use rune::{El, Tx};

use crate::components::chart::{
    axis_configurator::AxisConfigurator,
    chart_canvas::{AggregationType, ChartSort},
    chart_toolbar::ExportFormat,
    chart_view::{sync_config, ChartPipeline, ChartView, MAX_CHART_ROWS},
    native_export::{save_destination, settle, snapshot, ChartExportStatus},
    native_pipeline::NativeChartPipeline,
};
use crate::{data_grid::DataGrid, types::ResultView, AppState};

use crate::components::chart::renderers::NativeChartRenderers;
use crate::state_def::ChartState;

fn active_chart(state: &mut AppState, id: u32) -> Option<&mut ChartState> {
    if state.active != crate::Section::Workspace
        || !crate::views::query_selected(state)
        || state.selected_query_result != Some(id)
        || state.effective_result_view() != ResultView::Chart
    {
        return None;
    }
    state.selected_result_mut().map(|tab| &mut tab.chart)
}

pub(crate) fn build(
    state: &AppState,
    grid: &DataGrid,
    dark: bool,
    layer: &mut Vec<El>,
) -> (El, Option<El>) {
    let id = state.selected_query_result;
    let tab = state.selected_result();
    let defaults = ChartState::default();
    let chart = tab.map_or(&defaults, |tab| &tab.chart);
    let result = Rc::new(ChartState::statement(grid, MAX_CHART_ROWS));
    let pipeline = NativeChartPipeline::new(&result);
    let fields = pipeline.infer_fields(&result);
    let recommendation = pipeline.recommend(&fields, grid.total_rows() as usize);
    let axis_recommendation = pipeline.axis_recommendation(grid.total_rows() as usize);
    let config = sync_config(chart.config.as_ref(), recommendation.as_ref(), &fields).config;
    let renderers =
        NativeChartRenderers::retained(&state.query_chart_renderers, id.unwrap_or(0), || {
            NativeChartRenderers::default().with_local_clock()
        });
    let overlays = Rc::new(RefCell::new(Vec::new()));
    let axis_layers = Rc::clone(&overlays);
    let expanded = chart.expanded;
    let axis_open = chart.axis_open.clone();
    let collapsed = chart.axes_collapsed;
    let id = id.unwrap_or(0);
    let image = snapshot(
        &renderers,
        &result,
        &config,
        chart.split && config.y_axes.len() > 1,
        expanded,
        dark,
    );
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
            let svg = image();
            chart.export = Some(ChartExportStatus::prepared(&svg));
            if let Some(svg) = svg {
                choose_export_path(tx, id, format, svg);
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
    let surface = crate::ui::layout::pane("result-chart")
        .children(chart.export.as_ref().and_then(|status| status.view(dark)))
        .child(body);
    (surface, action)
}

fn choose_export_path(tx: &mut Tx, id: u32, format: ExportFormat, svg: String) {
    tx.save_file(
        save_destination(format),
        move |state: &mut AppState, result, _| {
            let Some(chart) = active_chart(state, id) else {
                if let Some(tab) = state.retained_query_result_mut(id) {
                    tab.chart
                        .export
                        .take_if(|status| matches!(status, ChartExportStatus::ChoosingFile));
                }
                return;
            };
            if !matches!(chart.export, Some(ChartExportStatus::ChoosingFile)) {
                return;
            }
            let status = settle(
                state.desktop.as_mut(),
                datazen_ui_api::NativeChartExportOwner::Query(id),
                format,
                svg,
                result,
            );
            if let Some(chart) = active_chart(state, id) {
                chart.export = status;
            }
        },
    );
}
