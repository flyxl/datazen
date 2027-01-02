use super::*;

#[test]
fn actual_renderer_points_keep_dynamic_key_order_and_missing_distinct_from_null() {
    let point = ChartDataPoint::new()
        .with("y", ChartValue::Number(7.5))
        .with("x", ChartValue::Text("q1".into()))
        .with("z", ChartValue::Null);
    let same = ChartDataPoint::new()
        .with("z", ChartValue::Null)
        .with("x", ChartValue::Text("q1".into()))
        .with("y", ChartValue::Number(7.5));
    assert_eq!(point, same);
    assert_eq!(
        point.values.keys().map(String::as_str).collect::<Vec<_>>(),
        ["x", "y", "z"]
    );
    assert_eq!(point.get("z"), Some(&ChartValue::Null));
    assert_eq!(point.get("missing"), None);
}
