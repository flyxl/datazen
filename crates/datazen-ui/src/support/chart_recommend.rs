
use crate::support::chart_field_inference::{ChartField, InferredFieldType};
use datazen_ui_api::{AggregationType, ChartType};

pub use datazen_ui_api::ChartRecommendation;

pub fn recommend_chart(fields: &[ChartField], row_count: usize) -> Option<ChartRecommendation> {
    let matching = |kind| {
        fields
            .iter()
            .filter(move |field| field.inferred_type == kind)
    };
    let numerics: Vec<_> = matching(InferredFieldType::Numeric).take(3).collect();
    let first = numerics.first()?;
    let mut categories = matching(InferredFieldType::Categorical);
    let series = || numerics.iter().map(|field| field.name.clone()).collect();

    if let Some(time) = matching(InferredFieldType::Datetime).next() {
        return Some(ChartRecommendation {
            chart_type: ChartType::Line,
            x_axis: Some(time.name.clone()),
            y_axes: series(),
            group_by: None,
            aggregation: AggregationType::None,
            confidence: 0.9,
            reason: "chart.recommend.timeSeries".to_owned(),
        });
    }

    if let Some(cat) = categories.next() {
        let distinct_ratio = cat
            .distinct_count
            .map(|count| count as f64 / row_count as f64);

        if cat.distinct_count.is_some_and(|count| count <= 8) && row_count <= 20 {
            return Some(ChartRecommendation {
                chart_type: ChartType::Pie,
                x_axis: Some(cat.name.clone()),
                y_axes: vec![first.name.clone()],
                group_by: None,
                aggregation: AggregationType::None,
                confidence: 0.8,
                reason: "chart.recommend.distribution".to_owned(),
            });
        }

        return Some(ChartRecommendation {
            chart_type: ChartType::Bar,
            x_axis: Some(cat.name.clone()),
            y_axes: series(),
            group_by: categories.next().map(|f| f.name.clone()),
            aggregation: if distinct_ratio.is_some_and(|ratio| ratio < 0.5) {
                AggregationType::Sum
            } else {
                AggregationType::None
            },
            confidence: 0.85,
            reason: "chart.recommend.comparison".to_owned(),
        });
    }

    if let Some(second) = numerics.get(1) {
        return Some(ChartRecommendation {
            chart_type: ChartType::Scatter,
            x_axis: Some(first.name.clone()),
            y_axes: vec![second.name.clone()],
            group_by: None,
            aggregation: AggregationType::None,
            confidence: 0.7,
            reason: "chart.recommend.correlation".to_owned(),
        });
    }

    if row_count > 5 {
        return Some(ChartRecommendation {
            chart_type: ChartType::Area,
            x_axis: None,
            y_axes: vec![first.name.clone()],
            group_by: None,
            aggregation: AggregationType::None,
            confidence: 0.5,
            reason: "chart.recommend.trend".to_owned(),
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::chart_field_inference::ChartColumn;

    fn field(name: &str, kind: InferredFieldType, distinct: usize) -> ChartField {
        ChartField {
            name: name.to_owned(),
            data_type: "text".to_owned(),
            inferred_type: kind,
            distinct_count: Some(distinct as u64),
            sample_values: Vec::new(),
        }
    }

    fn numeric_column() -> ChartColumn {
        ChartColumn {
            name: "amount".to_owned(),
            data_type: "float".to_owned(),
        }
    }

    #[test]
    fn a_datetime_axis_with_a_numeric_answers_a_line_time_series() {
        let fields = vec![
            field("day", InferredFieldType::Datetime, 30),
            field("amount", InferredFieldType::Numeric, 25),
        ];
        let rec = recommend_chart(&fields, 30).unwrap_or_else(|| panic!("a rule fired"));
        assert_eq!(rec.chart_type, ChartType::Line);
        assert_eq!(rec.x_axis.as_deref(), Some("day"));
        assert_eq!(rec.y_axes, ["amount"]);
        assert_eq!(rec.group_by, None);
        assert_eq!(rec.aggregation, AggregationType::None);
        assert_eq!(rec.confidence, 0.9);
        assert_eq!(rec.reason, "chart.recommend.timeSeries");
        let mixed = vec![
            field("day", InferredFieldType::Datetime, 30),
            field("amount", InferredFieldType::Numeric, 25),
            field("kind", InferredFieldType::Categorical, 3),
        ];
        assert_eq!(
            recommend_chart(&mixed, 30).unwrap().chart_type,
            ChartType::Line
        );
    }

    #[test]
    fn the_time_series_takes_at_most_three_numerics() {
        let fields = vec![
            field("day", InferredFieldType::Datetime, 30),
            field("a", InferredFieldType::Numeric, 25),
            field("b", InferredFieldType::Numeric, 25),
            field("c", InferredFieldType::Numeric, 25),
            field("d", InferredFieldType::Numeric, 25),
        ];
        let rec = recommend_chart(&fields, 30).unwrap();
        assert_eq!(rec.y_axes, ["a", "b", "c"]);
    }

    #[test]
    fn a_small_categorical_grid_answers_a_pie() {
        let fields = vec![
            field("kind", InferredFieldType::Categorical, 3),
            field("amount", InferredFieldType::Numeric, 25),
        ];
        let rec = recommend_chart(&fields, 10).unwrap();
        assert_eq!(rec.chart_type, ChartType::Pie);
        assert_eq!(rec.x_axis.as_deref(), Some("kind"));
        assert_eq!(rec.y_axes, ["amount"]);
        assert_eq!(rec.confidence, 0.8);
        assert_eq!(rec.reason, "chart.recommend.distribution");
    }

    #[test]
    fn a_dense_categorical_answers_a_summed_grouped_bar() {
        let fields = vec![
            field("region", InferredFieldType::Categorical, 40),
            field("sector", InferredFieldType::Categorical, 5),
            field("amount", InferredFieldType::Numeric, 200),
        ];
        let rec = recommend_chart(&fields, 200).unwrap();
        assert_eq!(rec.chart_type, ChartType::Bar);
        assert_eq!(rec.group_by.as_deref(), Some("sector"));
        assert_eq!(rec.aggregation, AggregationType::Sum);
        assert_eq!(rec.confidence, 0.85);
        assert_eq!(rec.reason, "chart.recommend.comparison");

        let fields = vec![
            field("region", InferredFieldType::Categorical, 10),
            field("amount", InferredFieldType::Numeric, 20),
        ];
        let rec = recommend_chart(&fields, 20).unwrap();
        assert_eq!(rec.aggregation, AggregationType::None);
        assert_eq!(rec.group_by, None);
    }

    #[test]
    fn unknown_cardinality_is_not_zero_or_low_diversity() {
        let mut fields = vec![
            field("category", InferredFieldType::Categorical, 0),
            field("amount", InferredFieldType::Numeric, 30),
        ];
        let known = recommend_chart(&fields, 20).unwrap();
        assert_eq!(known.chart_type, ChartType::Pie);
        fields[0].distinct_count = None;
        let unknown = recommend_chart(&fields, 20).unwrap();
        assert_eq!(unknown.chart_type, ChartType::Bar);
        assert_eq!(unknown.aggregation, AggregationType::None);
        fields[0].distinct_count = Some(0);
        assert_eq!(recommend_chart(&fields, 30).unwrap().aggregation, AggregationType::Sum);
        fields[0].distinct_count = None;
        assert_eq!(recommend_chart(&fields, 30).unwrap().aggregation, AggregationType::None);
    }

    #[test]
    fn two_lonely_numerics_answer_a_scatter() {
        let fields = vec![
            field("x", InferredFieldType::Numeric, 25),
            field("y", InferredFieldType::Numeric, 25),
        ];
        let rec = recommend_chart(&fields, 30).unwrap();
        assert_eq!(rec.chart_type, ChartType::Scatter);
        assert_eq!(rec.x_axis.as_deref(), Some("x"));
        assert_eq!(rec.y_axes, ["y"]);
        assert_eq!(rec.confidence, 0.7);
        assert_eq!(rec.reason, "chart.recommend.correlation");
    }

    #[test]
    fn one_numeric_over_five_rows_answers_a_trend_area() {
        let fields = vec![field("amount", InferredFieldType::Numeric, 25)];
        let rec = recommend_chart(&fields, 6).unwrap();
        assert_eq!(rec.chart_type, ChartType::Area);
        assert_eq!(rec.x_axis, None);
        assert_eq!(rec.y_axes, ["amount"]);
        assert_eq!(rec.confidence, 0.5);
        assert_eq!(rec.reason, "chart.recommend.trend");
        assert_eq!(recommend_chart(&fields, 5), None);
    }

    #[test]
    fn nothing_matches_when_no_rule_fires() {
        let fields = vec![field("kind", InferredFieldType::Categorical, 5)];
        assert_eq!(recommend_chart(&fields, 100), None);
        assert_eq!(recommend_chart(&[], 0), None);
    }

    #[test]
    fn the_inference_slice_types_compose_with_the_recommendation() {
        let columns = vec![numeric_column()];
        let inferred = crate::support::chart_field_inference::infer_all_fields(
            &crate::support::chart_field_inference::ChartResult {
                columns,
                rows: Vec::new(),
            },
        );
        assert_eq!(recommend_chart(&inferred, 0), None);
    }
}
