use std::borrow::Cow;

use super::{
    chart_canvas::{ChartConfig, ChartField},
    chart_view::{
        ChartPipeline, ChartRecommendation, StatementCell, StatementResult, TransformResult,
    },
    transform::transform_data,
};
use crate::support::{chart_field_inference as inference, chart_recommend::recommend_chart};

pub(crate) struct NativeChartPipeline(Vec<ChartField>);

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
}

impl ChartPipeline for NativeChartPipeline {
    fn infer_fields(&self, _: &StatementResult) -> Cow<'_, [ChartField]> {
        Cow::Borrowed(&self.0)
    }

    fn recommend(&self, _: &[ChartField], row_count: usize) -> Option<ChartRecommendation> {
        recommend_chart(&self.0, row_count)
    }

    fn transform(&self, result: &StatementResult, config: &ChartConfig) -> TransformResult {
        transform_data(result, config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::chart::{chart_canvas::ChartValue, chart_view::ColumnInfo};

    #[test]
    fn native_pipeline_borrows_the_same_canonical_fields_and_samples() {
        let result = StatementResult {
            columns: vec![ColumnInfo {
                name: "n".into(),
                data_type: "integer".into(),
            }],
            rows: vec![vec![StatementCell::Number(3.0)], vec![StatementCell::Null]],
        };
        let pipeline = NativeChartPipeline::new(&result);
        let first = pipeline.infer_fields(&result);
        let second = pipeline.infer_fields(&result);
        assert!(matches!(&first, Cow::Borrowed(_)));
        assert!(matches!(&second, Cow::Borrowed(_)));
        assert!(std::ptr::eq(first.as_ptr(), second.as_ptr()));
        assert!(std::ptr::eq(
            first[0].sample_values.as_ptr(),
            second[0].sample_values.as_ptr()
        ));
        assert_eq!(first[0].distinct_count, Some(1));
        assert_eq!(first[0].sample_values, [ChartValue::Text("3".into())]);
        let empty = NativeChartPipeline::new(&StatementResult {
            columns: result.columns,
            rows: Vec::new(),
        });
        assert_eq!(
            empty.infer_fields(&StatementResult::default())[0].distinct_count,
            Some(0)
        );
    }
}
