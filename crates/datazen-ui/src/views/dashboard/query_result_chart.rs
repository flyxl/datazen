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

/// Only fields represented by the configurator may change. In particular,
/// preserve the exact dormant time encoding (empty ticks vs. absent).
pub(super) fn config_update(current: &ApiConfig, next: &ChartConfig) -> Option<ApiConfig> {
    if render_vm(current) == *next {
        return None;
    }
    let mut config = to_api_config(next);
    config.time_domain = current.time_domain;
    config.time_ticks = current.time_ticks.clone();
    (config != *current).then_some(config)
}

pub(super) fn render_vm(config: &ApiConfig) -> ChartConfig {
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

pub(super) fn mount_inline(chart: &NativeDashboardQueryChart, dark: bool) -> El {
    mount_retained(chart, dark, Some(270.0))
}

pub(super) fn mount_retained(
    chart: &NativeDashboardQueryChart,
    dark: bool,
    height: Option<f32>,
) -> El {
    let config = render_vm(&chart.config);
    if chart.table.rows.is_empty() {
        let empty = col().key("dashboard-exact-query-chart").w_full();
        let empty = match height {
            Some(height) => empty.h(height),
            None => empty.grow(1.0).min_h(0.0),
        };
        return empty.child(ChartEmptyState::new(ChartEmptyReason::NoData).build(dark));
    }
    let result = statement_result(chart);
    mount_result(
        &result,
        config,
        dark,
        height,
        "dashboard-exact-query-chart",
        false,
    )
}

pub(super) fn mount_stock_scalar(result: &StatementResult, config: &ApiConfig, dark: bool) -> El {
    mount_result(
        result,
        render_vm(config),
        dark,
        Some(270.0),
        "dashboard-stock-scalar-chart",
        true,
    )
}

fn mount_result(
    result: &StatementResult,
    config: ChartConfig,
    dark: bool,
    height: Option<f32>,
    key: &'static str,
    require_numeric: bool,
) -> El {
    let transform = transform_data(result, &config);
    if require_numeric && !transform.data.iter().any(|row| transform.series_keys.iter().any(|series|
        matches!(row.get(series), Some(crate::components::chart::chart_canvas::ChartValue::Number(n)) if n.is_finite())
    )) {
        return col().key(key).w_full().h(270.0)
            .child(ChartEmptyState::new(ChartEmptyReason::NoNumericField).build(dark));
    }
    let config = render_config(&config, &transform.series_keys);
    let renderers = NativeChartRenderers::default()
        .with_local_clock()
        .with_named_palette(&config.color_scheme);
    let canvas = ChartCanvas::<AppState>::new(&config, &transform.data)
        .dark(dark)
        .renderer_factory(move |kind| renderers.renderer(kind));
    let canvas = match height {
        Some(height) => canvas.height(height),
        None => canvas,
    };
    canvas.build().key(key)
}

pub(super) fn history_chart_model(
    table: &datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable,
    config: &ApiConfig,
) -> Option<NativeDashboardQueryChart> {
    let exact = |axis: &str| {
        table
            .columns
            .iter()
            .filter(|column| column.name == axis)
            .count()
            == 1
    };
    if config.y_axes.is_empty()
        || config.y_axes.len() > 256
        || !config
            .y_axes
            .iter()
            .enumerate()
            .all(|(idx, axis)| exact(axis) && !config.y_axes[..idx].contains(axis))
        || config.x_axis.as_deref().is_some_and(|axis| !exact(axis))
        || config.group_by.as_deref().is_some_and(|axis| !exact(axis))
    {
        return None;
    }
    let model = NativeDashboardQueryChart {
        preferred_display:
            datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay::Chart,
        config: config.clone(),
        table: table.clone(),
        config_revision: None,
    };
    if table.rows.is_empty() {
        return Some(model);
    } // compatible schema, true No Data
    let result = transform_data(&statement_result(&model), &render_vm(config));
    result.data.iter().any(|row| result.series_keys.iter().any(|series|
        matches!(row.get(series), Some(crate::components::chart::chart_canvas::ChartValue::Number(value)) if value.is_finite())
    )).then_some(model)
}

fn statement_result(chart: &NativeDashboardQueryChart) -> StatementResult {
    StatementResult {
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
    }
}

pub(super) fn fields(
    chart: &NativeDashboardQueryChart,
) -> Vec<crate::components::chart::chart_canvas::ChartField> {
    use crate::components::chart::chart_canvas::{ChartField, ChartValue, InferredFieldType};
    use crate::support::chart_field_inference as inf;
    use serde_json::Value;

    fn value(cell: &Value) -> inf::ChartValue {
        match cell {
            Value::Null => inf::ChartValue::Null,
            Value::Bool(v) => inf::ChartValue::Bool(*v),
            Value::Number(v) => v
                .as_f64()
                .map_or(inf::ChartValue::Null, inf::ChartValue::Number),
            Value::String(v) => inf::ChartValue::String(v.clone()),
            Value::Array(v) => inf::ChartValue::Array(v.iter().map(value).collect()),
            Value::Object(_) => inf::ChartValue::Object,
        }
    }

    let sample = inf::ChartResult {
        columns: chart
            .table
            .columns
            .iter()
            .map(|column| inf::ChartColumn {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
            })
            .collect(),
        rows: chart
            .table
            .rows
            .iter()
            .take(50)
            .map(|row| row.iter().map(value).collect())
            .collect(),
    };
    inf::infer_all_fields(&sample)
        .into_iter()
        .map(|field| ChartField {
            name: field.name,
            data_type: field.data_type,
            inferred_type: match field.inferred_type {
                inf::InferredFieldType::Numeric => InferredFieldType::Numeric,
                inf::InferredFieldType::Datetime => InferredFieldType::Datetime,
                inf::InferredFieldType::Categorical => InferredFieldType::Categorical,
                inf::InferredFieldType::Boolean => InferredFieldType::Boolean,
                inf::InferredFieldType::Unknown => InferredFieldType::Unknown,
            },
            distinct_count: Some(field.distinct_count as u64),
            sample_values: field
                .sample_values
                .into_iter()
                .map(ChartValue::Text)
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod config_update_tests {
    use super::*;

    #[test]
    fn changed_choice_keeps_dormant_time_encoding_and_same_choice_is_a_noop() {
        let mut current = ApiConfig::default();
        current.time_domain = Some((1.0, 2.0));
        current.time_ticks = Some(Vec::new());
        let mut next = render_vm(&current);
        assert_eq!(config_update(&current, &next), None);
        next.color_scheme = "warm".into();
        let updated = config_update(&current, &next).expect("chart change");
        assert_eq!(updated.color_scheme, "warm");
        assert_eq!(updated.time_domain, current.time_domain);
        assert_eq!(updated.time_ticks, current.time_ticks);
        assert_eq!(config_update(&updated, &next), None);
    }
}
