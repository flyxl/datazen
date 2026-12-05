use datazen_ui_api::{
    AggregationType as ApiAggregation, ChartConfig as ApiConfig, ChartSortBy as ApiSort,
    ChartType as ApiChartType, NativeDashboardQueryChart,
};
use rune::{col, El};

use crate::components::chart::{
    chart_canvas::{AggregationType, ChartCanvas, ChartConfig, ChartSort, ChartType},
    chart_empty_state::{ChartEmptyReason, ChartEmptyState},
    chart_view::{render_config, ColumnInfo, StatementCell, StatementResult, MAX_CHART_ROWS},
    renderers::NativeChartRenderers,
    transform::transform_data,
};
use crate::AppState;

macro_rules! variants {
    ($value:expr, $source:ident, $target:ident, $($variant:ident),+) => {
        match $value { $($source::$variant => $target::$variant,)+ }
    };
}

pub(super) fn to_api_config(config: &ChartConfig) -> ApiConfig {
    ApiConfig {
        chart_type: variants!(
            config.chart_type,
            ChartType,
            ApiChartType,
            Bar,
            Line,
            Pie,
            Scatter,
            Area
        ),
        x_axis: config.x_axis.clone(),
        y_axes: config.y_axes.clone(),
        group_by: config.group_by.clone(),
        aggregation: variants!(
            config.aggregation,
            AggregationType,
            ApiAggregation,
            None,
            Sum,
            Avg,
            Count,
            Min,
            Max,
            DistinctCount
        ),
        sort_by: variants!(
            config.sort_by,
            ChartSort,
            ApiSort,
            None,
            XAsc,
            XDesc,
            YAsc,
            YDesc
        ),
        show_legend: config.show_legend,
        show_grid: config.show_grid,
        show_values: config.show_values,
        color_scheme: config.color_scheme.clone(),
        time_domain: config.time_domain.map(|[min, max]| (min, max)),
        time_ticks: (!config.time_ticks.is_empty()).then(|| config.time_ticks.clone()),
    }
}

fn render_vm(config: &ApiConfig) -> ChartConfig {
    ChartConfig {
        chart_type: variants!(
            config.chart_type,
            ApiChartType,
            ChartType,
            Bar,
            Line,
            Pie,
            Scatter,
            Area
        ),
        x_axis: config.x_axis.clone(),
        y_axes: config.y_axes.clone(),
        group_by: config.group_by.clone(),
        aggregation: variants!(
            config.aggregation,
            ApiAggregation,
            AggregationType,
            None,
            Sum,
            Avg,
            Count,
            Min,
            Max,
            DistinctCount
        ),
        sort_by: variants!(
            config.sort_by,
            ApiSort,
            ChartSort,
            None,
            XAsc,
            XDesc,
            YAsc,
            YDesc
        ),
        show_legend: config.show_legend,
        show_grid: config.show_grid,
        show_values: config.show_values,
        color_scheme: config.color_scheme.clone(),
        time_domain: config.time_domain.map(|(min, max)| [min, max]),
        time_ticks: config.time_ticks.clone().unwrap_or_default(),
    }
}

pub(super) fn mount(chart: &NativeDashboardQueryChart, dark: bool) -> El {
    mount_sized(chart, dark, 270.0)
}

pub(super) fn mount_sized(chart: &NativeDashboardQueryChart, dark: bool, height: f32) -> El {
    if chart.table.rows.is_empty() {
        return col().key("dashboard-exact-query-chart").w_full().h(height)
            .child(ChartEmptyState::new(ChartEmptyReason::NoData).build(dark));
    }
    let config = render_vm(&chart.config);
    let result = StatementResult {
        columns: chart
            .table
            .columns
            .iter()
            .map(|field| ColumnInfo {
                name: field.name.clone(),
                data_type: field.data_type.clone(),
            })
            .collect(),
        rows: chart
            .table
            .rows
            .iter()
            .take(MAX_CHART_ROWS)
            .map(|row| {
                use serde_json::Value;
                row.iter()
                    .map(|cell| match cell {
                        Value::Null => StatementCell::Null,
                        Value::String(text) => StatementCell::Text(text.clone()),
                        Value::Number(value) => value
                            .as_f64()
                            .map_or(StatementCell::Null, StatementCell::Number),
                        Value::Bool(value) => StatementCell::Bool(*value),
                        Value::Array(_) | Value::Object(_) => StatementCell::NonScalar,
                    })
                    .collect()
            })
            .collect(),
    };
    let transform = transform_data(&result, &config);
    let config = render_config(&config, &transform.series_keys);
    let renderers = NativeChartRenderers::default().with_local_clock();
    ChartCanvas::<AppState>::new(&config, &transform.data)
        .dark(dark)
        .height(height)
        .renderer_factory(move |kind| renderers.renderer(kind))
        .build()
        .key("dashboard-exact-query-chart")
}
