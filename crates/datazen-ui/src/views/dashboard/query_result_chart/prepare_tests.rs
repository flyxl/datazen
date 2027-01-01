use super::*;
use datazen_ui_api::{
    dashboard_types::NativeWorkflowDashboardColumn, AggregationType, ChartSortBy,
};
use serde_json::{json, Value};

fn table(names: &[&str], rows: Vec<Vec<Value>>) -> NativeWorkflowDashboardTable {
    NativeWorkflowDashboardTable {
        columns: names
            .iter()
            .map(|name| NativeWorkflowDashboardColumn {
                name: (*name).to_owned(),
                data_type: "recorded".to_owned(),
                nullable: true,
            })
            .collect(),
        rows,
        truncated: false,
    }
}

fn config() -> ChartConfig {
    ChartConfig {
        x_axis: Some("label".to_owned()),
        y_axes: vec!["quantity".to_owned()],
        ..ChartConfig::default()
    }
}

#[test]
fn retained_chart_admits_true_empty_but_not_ambiguous_or_non_inferable_series() {
    let config = config();
    let available = table(&["label", "quantity"], Vec::new());
    let empty = prepare_history_chart(&available, &config).expect("a real empty chart");
    assert_eq!(empty, TransformResult::default());
    let missing = table(&["label"], Vec::new());
    let duplicate = table(&["label", "quantity", "quantity"], Vec::new());
    for unsupported in [missing, duplicate] {
        assert!(prepare_history_chart(&unsupported, &config).is_none());
    }
    let mut repeated = config.clone();
    repeated.y_axes.push("quantity".to_owned());
    assert!(prepare_history_chart(&available, &repeated).is_none());

    let not_numeric = table(
        &["label", "quantity"],
        vec![
            vec![json!("null"), Value::Null],
            vec![json!("text"), json!("not numeric")],
            vec![json!("scalar"), json!(true)],
            vec![json!("nested"), json!({"a": 4})],
            vec![json!("short")],
        ],
    );
    assert!(prepare_history_chart(&not_numeric, &config).is_none());
    let mut count = config.clone();
    count.aggregation = AggregationType::Count;
    assert!(
        prepare_history_chart(&not_numeric, &count).is_some(),
        "the actual configured transform, not a raw numeric-column guess, admits Count"
    );
}

#[test]
fn retained_chart_reuses_the_exact_normal_plot_and_keeps_old_sampling_boundary() {
    let mut config = config();
    config.group_by = Some("team".to_owned());
    config.sort_by = ChartSortBy::XDesc;
    config.time_ticks = Some(Vec::new());
    let capped: Vec<Vec<Value>> = (0..MAX_CHART_ROWS)
        .map(|n| vec![json!(format!("标签 {n}")), json!(n.to_string()), json!("a")])
        .collect();
    let mut rows = capped.clone();
    rows.push(vec![json!("outside-sample"), json!(40000), json!("b")]);
    let expected = table(&["label", "quantity", "team"], capped);
    let actual = table(&["label", "quantity", "team"], rows);
    let before = actual.rows.as_ptr();
    let old = prepare_plot(&expected, &config);
    let reused = prepare_history_chart(&actual, &config).expect("real numeric rows");
    assert_eq!(reused, old);
    assert_eq!(reused.series_keys, ["a"]);
    assert_eq!(reused.data.len(), MAX_CHART_ROWS);
    assert_eq!(reused.data[0].get("a"), Some(&ChartValue::Number(999.0)));
    assert_eq!(actual.rows.as_ptr(), before);
    assert_eq!(actual.rows.last().unwrap()[0], json!("outside-sample"));
    assert_eq!(config.time_ticks, Some(Vec::new()));
}
