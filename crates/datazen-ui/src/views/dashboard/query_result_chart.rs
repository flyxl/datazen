use crate::ui::layout;
use crate::ui::layout::Flexible;
use datazen_ui_api::{dashboard_types::NativeWorkflowDashboardTable, NativeDashboardQueryChart};
use rune::El;

use crate::components::chart::{
    chart_canvas::{ChartCanvas, ChartConfig, ChartField, ChartValue},
    chart_empty_state::{ChartEmptyReason, ChartEmptyState},
    chart_view::{
        render_config, ColumnInfo, StatementCell, StatementResult, TransformResult, MAX_CHART_ROWS,
    },
    renderers::NativeChartRenderers,
    transform::transform_data,
};
use crate::AppState;

/// A new chart omits empty ticks. Saved charts preserve their wire encoding.
pub(super) fn new_chart_config(mut config: ChartConfig) -> ChartConfig {
    config.time_ticks = config.time_ticks.filter(|ticks| !ticks.is_empty());
    config
}

/// Only fields represented by the configurator may change. In particular,
/// preserve the exact dormant time encoding (empty ticks vs. absent).
pub(super) fn config_update(current: &ChartConfig, next: &ChartConfig) -> Option<ChartConfig> {
    let mut config = next.clone();
    config.time_domain = current.time_domain;
    config.time_ticks = current.time_ticks.clone();
    (config != *current).then_some(config)
}

pub(super) fn mount_inline(chart: &NativeDashboardQueryChart, dark: bool) -> El {
    mount_retained(chart, dark, Some(270.0))
}

const RETAINED_CHART: &str = "dashboard-exact-query-chart";

pub(super) fn mount_retained(
    chart: &NativeDashboardQueryChart,
    dark: bool,
    height: Option<f32>,
) -> El {
    if chart.table.rows.is_empty() {
        return empty_chart(RETAINED_CHART, height, ChartEmptyReason::NoData, dark);
    }
    mount_plot(
        &prepare_plot(&chart.table, &chart.config),
        &chart.config,
        dark,
        height,
        RETAINED_CHART,
    )
}

/// An admitted history plot can only be empty when the retained source had
/// compatible columns and no rows; invalid/non-numeric sources stay Table-only.
pub(super) fn mount_history_chart(plot: &TransformResult, config: &ChartConfig, dark: bool) -> El {
    if plot.data.is_empty() {
        return empty_chart(RETAINED_CHART, None, ChartEmptyReason::NoData, dark);
    }
    mount_plot(plot, config, dark, None, RETAINED_CHART)
}

pub(super) fn mount_stock_scalar(result: &StatementResult, config: &ChartConfig, dark: bool) -> El {
    let plot = transform_data(result, config);
    let key = "dashboard-stock-scalar-chart";
    let height = Some(270.0);
    if has_finite_series(&plot) {
        mount_plot(&plot, config, dark, height, key)
    } else {
        empty_chart(key, height, ChartEmptyReason::NoNumericField, dark)
    }
}

fn empty_chart(key: &'static str, height: Option<f32>, reason: ChartEmptyReason, dark: bool) -> El {
    let empty = layout::full_column(key);
    let empty = match height {
        Some(height) => empty.h(height),
        None => empty.flex_height(),
    };
    empty.child(ChartEmptyState::new(reason).build(dark))
}

fn has_finite_series(plot: &TransformResult) -> bool {
    plot.data.iter().any(|row| {
        plot.series_keys.iter().any(|series| {
            matches!(row.get(series), Some(ChartValue::Number(number)) if number.is_finite())
        })
    })
}

fn mount_plot(
    plot: &TransformResult,
    config: &ChartConfig,
    dark: bool,
    height: Option<f32>,
    key: &'static str,
) -> El {
    let config = render_config(config, &plot.series_keys);
    let renderers = NativeChartRenderers::default()
        .with_local_clock()
        .with_named_palette(&config.color_scheme);
    let canvas = ChartCanvas::<AppState>::new(&config, &plot.data)
        .dark(dark)
        .renderer_factory(move |kind| renderers.renderer(kind));
    let canvas = match height {
        Some(height) => canvas.height(height),
        None => canvas,
    };
    canvas.build().key(key)
}

/// Reuse the result of the exact numeric admission test for the renderer.
/// The authorized report and its settings remain borrowed from history.
pub(super) fn prepare_history_chart(
    table: &NativeWorkflowDashboardTable,
    config: &ChartConfig,
) -> Option<TransformResult> {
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
    if table.rows.is_empty() {
        return Some(TransformResult::default());
    }
    let plot = prepare_plot(table, config);
    has_finite_series(&plot).then_some(plot)
}

fn prepare_plot(table: &NativeWorkflowDashboardTable, config: &ChartConfig) -> TransformResult {
    transform_data(&statement_result(table), config)
}

fn statement_result(table: &NativeWorkflowDashboardTable) -> StatementResult {
    StatementResult {
        columns: table
            .columns
            .iter()
            .map(|field| ColumnInfo {
                name: field.name.clone(),
                data_type: field.data_type.clone(),
            })
            .collect(),
        rows: table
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

pub(super) fn fields(chart: &NativeDashboardQueryChart) -> Vec<ChartField> {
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

    let columns: Vec<_> = chart
        .table
        .columns
        .iter()
        .map(|column| inf::ChartColumn {
            name: column.name.clone(),
            data_type: column.data_type.clone(),
        })
        .collect();
    inf::infer_rows(&columns, &chart.table.rows, value)
        .into_iter()
        .map(ChartField::from)
        .collect()
}

#[cfg(test)]
mod prepare_tests;

#[cfg(test)]
mod config_update_tests {
    use super::*;

    #[test]
    fn dashboard_inference_preserves_nested_values_and_the_fifty_row_boundary() {
        use crate::components::chart::chart_canvas::ChartValue;
        use datazen_ui_api::dashboard_types::{
            NativeWorkflowDashboardColumn, NativeWorkflowDashboardTable,
        };
        use serde_json::json;

        let mut rows = vec![vec![]; 51];
        rows[0] = vec![json!(["a", null, ["b", 3]])];
        rows[1] = vec![json!(null)];
        rows[2] = vec![json!({"key": 5})];
        rows[49] = rows[0].clone();
        rows[50] = vec![json!("ignored")];
        let model = NativeDashboardQueryChart {
            preferred_display:
                datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay::Chart,
            config: ChartConfig::default(),
            config_revision: None,
            table: NativeWorkflowDashboardTable {
                columns: vec![NativeWorkflowDashboardColumn {
                    name: "sample".into(),
                    data_type: "TEXT".into(),
                    nullable: true,
                }],
                rows,
                truncated: false,
            },
        };
        let inferred = fields(&model);
        assert_eq!(inferred.len(), 1);
        assert_eq!(inferred[0].distinct_count, Some(2));
        assert_eq!(
            inferred[0].sample_values,
            [
                ChartValue::Text("a,,b,3".into()),
                ChartValue::Text("[object Object]".into())
            ]
        );
    }

    #[test]
    fn report_creation_round_trips_the_display_fields_and_omits_empty_ticks() {
        let mut display = ChartConfig {
            chart_type: datazen_ui_api::ChartType::Area,
            sort_by: datazen_ui_api::ChartSortBy::YDesc,
            aggregation: datazen_ui_api::AggregationType::DistinctCount,
            x_axis: Some("date".into()),
            y_axes: vec!["amount".into()],
            group_by: Some("region".into()),
            time_domain: Some((1.0, 3.0)),
            ..ChartConfig::default()
        };
        assert!(new_chart_config(display.clone()).time_ticks.is_none());
        display.time_ticks = Some(Vec::new());
        assert!(new_chart_config(display.clone()).time_ticks.is_none());
        display.time_ticks = Some(vec![1.0, 2.0, 3.0]);
        let encoded = serde_json::to_value(new_chart_config(display.clone())).unwrap();
        assert_eq!(encoded["timeDomain"], serde_json::json!([1.0, 3.0]));
        assert_eq!(
            serde_json::from_value::<ChartConfig>(encoded).unwrap(),
            display
        );
    }

    #[test]
    fn changed_choice_keeps_dormant_time_encoding_and_same_choice_is_a_noop() {
        let mut current = ChartConfig::default();
        current.time_domain = Some((1.0, 2.0));
        current.time_ticks = Some(Vec::new());
        let mut next = current.clone();
        next.time_ticks = None;
        assert_eq!(config_update(&current, &next), None);
        next.color_scheme = "warm".into();
        let updated = config_update(&current, &next).expect("chart change");
        assert_eq!(updated.color_scheme, "warm");
        assert_eq!(updated.time_domain, current.time_domain);
        assert_eq!(updated.time_ticks, current.time_ticks);
        assert_eq!(config_update(&updated, &next), None);
    }
}
