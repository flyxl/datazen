
use datazen_ui::support::chart_field_inference::{
    infer_all_fields, infer_field_type, is_chartable_result, ChartColumn, ChartResult, ChartValue,
    InferredFieldType, PlotValue,
};

fn col(name: &str, data_type: &str) -> ChartColumn {
    ChartColumn {
        name: name.into(),
        data_type: data_type.into(),
    }
}

fn s(text: &str) -> ChartValue {
    ChartValue::String(text.into())
}

#[test]
fn audit_type_name_branch_uses_substring_not_the_samples() {
    assert_eq!(
        infer_field_type(&col("n", "smallint"), &[s("nope")]),
        InferredFieldType::Numeric
    );
    assert_eq!(
        infer_field_type(&col("n", "float8"), &[s("nope")]),
        InferredFieldType::Numeric
    );
    assert_eq!(
        infer_field_type(&col("t", "timestamptz"), &[s("nope")]),
        InferredFieldType::Datetime
    );
    assert_eq!(
        infer_field_type(
            &col("b", "BOOLEAN"),
            &[ChartValue::Number(1.0), s("nope")]
        ),
        InferredFieldType::Boolean
    );
}

#[test]
fn audit_js_number_and_date_parse_deviations() {
    let text = col("label", "text");
    assert_eq!(
        infer_field_type(&text, &[s("0x10")]),
        InferredFieldType::Categorical,
        "JS Number(\"0x10\") is 16; this port must not treat it as numeric"
    );
    assert_eq!(
        infer_field_type(&text, &[s("infinity"), s("NaN")]),
        InferredFieldType::Categorical
    );
    assert_eq!(
        infer_field_type(&text, &[s("Infinity"), s("1e999")]),
        InferredFieldType::Numeric
    );
    assert_eq!(
        infer_field_type(&text, &[s("2024-13-99")]),
        InferredFieldType::Datetime
    );
    assert_eq!(
        infer_field_type(&text, &[s("Jan 1, 2020")]),
        InferredFieldType::Categorical
    );
}

#[test]
fn audit_distinct_set_is_first_seen_string_forms_and_chartable_needs_a_number() {
    let mut rows = Vec::new();
    for i in 0..55 {
        rows.push(vec![
            if i == 3 {
                ChartValue::Null
            } else {
                s(&format!("k{i}"))
            },
            s("1"),
        ]);
    }
    let result = ChartResult {
        columns: vec![col("label", "text"), col("qty", "text")],
        rows,
    };
    let fields = infer_all_fields(&result);
    assert_eq!(fields[0].distinct_count, Some(49));
    assert_eq!(
        fields[0].sample_values,
        vec![PlotValue::Text("k0".into()), PlotValue::Text("k1".into()), PlotValue::Text("k2".into()), PlotValue::Text("k4".into()), PlotValue::Text("k5".into())]
    );
    assert_eq!(fields[1].inferred_type, InferredFieldType::Numeric);
    assert_eq!(fields[1].distinct_count, Some(1));
    assert_eq!(fields[1].sample_values, vec![PlotValue::Text("1".into())]);
    assert!(is_chartable_result(&result));

    let only_infinity = ChartResult {
        columns: vec![col("label", "text")],
        rows: vec![vec![s("infinity")]],
    };
    assert!(!is_chartable_result(&only_infinity));
}
