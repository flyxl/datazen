//! Shared field inference, recommendations and transforms for native result charts.
use super::{
    axis_configurator::AxisRecommendation,
    chart_canvas::{ChartConfig, ChartField, ChartValue},
    chart_view::{
        ChartPipeline, ChartRecommendation, StatementCell, StatementResult, TransformResult,
    },
    transform::transform_data,
};
use crate::support::{chart_field_inference as inference, chart_recommend::recommend_chart};

impl From<inference::ChartField> for ChartField {
    fn from(field: inference::ChartField) -> Self {
        Self {
            name: field.name,
            data_type: field.data_type,
            inferred_type: field.inferred_type,
            distinct_count: Some(field.distinct_count as u64),
            sample_values: field
                .sample_values
                .into_iter()
                .map(ChartValue::Text)
                .collect(),
        }
    }
}

pub(crate) struct NativeChartPipeline(Vec<inference::ChartField>);

impl NativeChartPipeline {
    pub(crate) fn is_chartable(result: &StatementResult) -> bool {
        !result.rows.is_empty() && inference::has_numeric_field(&Self::new(result).0)
    }

    pub(crate) fn new(result: &StatementResult) -> Self {
        Self(inference::infer_rows(
            &result.columns,
            &result.rows,
            |cell| match cell {
                StatementCell::Text(value) => inference::ChartValue::String(value.clone()),
                StatementCell::Number(value) => inference::ChartValue::Number(*value),
                StatementCell::Bool(value) => inference::ChartValue::Bool(*value),
                StatementCell::Null => inference::ChartValue::Null,
                StatementCell::NonScalar => inference::ChartValue::Object,
            },
        ))
    }

    pub(crate) fn axis_recommendation(&self, row_count: usize) -> Option<AxisRecommendation> {
        recommend_chart(&self.0, row_count).map(|recommendation| AxisRecommendation {
            reason: recommendation.reason.to_owned(),
        })
    }
}

impl ChartPipeline for NativeChartPipeline {
    fn infer_fields(&self, _: &StatementResult) -> Vec<ChartField> {
        self.0.iter().cloned().map(ChartField::from).collect()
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
