//! Shared field inference, recommendations and transforms for native result charts.
use super::{
    axis_configurator::AxisRecommendation,
    chart_canvas::{ChartConfig, ChartField, ChartValue, InferredFieldType},
    chart_view::{
        ChartPipeline, ChartRecommendation, StatementCell, StatementResult, TransformResult,
    },
    transform::transform_data,
};
use crate::support::{chart_field_inference as inference, chart_recommend::recommend_chart};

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

pub(crate) struct NativeChartPipeline(Vec<inference::ChartField>);

impl NativeChartPipeline {
    pub(crate) fn is_chartable(result: &StatementResult) -> bool {
        inference::is_chartable_result(&inference_input(result))
    }

    pub(crate) fn new(result: &StatementResult) -> Self {
        Self(inference::infer_all_fields(&inference_input(result)))
    }

    pub(crate) fn axis_recommendation(&self, row_count: usize) -> Option<AxisRecommendation> {
        recommend_chart(&self.0, row_count).map(|recommendation| AxisRecommendation {
            reason: recommendation.reason.to_owned(),
        })
    }
}

impl ChartPipeline for NativeChartPipeline {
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
