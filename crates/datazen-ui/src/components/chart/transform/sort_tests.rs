use super::*;

#[test]
fn x_sort_keeps_stable_lexical_display_order_even_for_mixed_values() {
    let values = [
        Some(ChartValue::Text("10".into())),
        Some(ChartValue::Number(2.0)),
        Some(ChartValue::Text("2".into())),
        Some(ChartValue::Null),
        None,
        Some(ChartValue::Text(String::new())),
        Some(ChartValue::Number(-0.0)),
        Some(ChartValue::Number(f64::INFINITY)),
        Some(ChartValue::Number(f64::NEG_INFINITY)),
        Some(ChartValue::Number(f64::NAN)),
        Some(ChartValue::Text("羊".into())),
        Some(ChartValue::Text("ä".into())),
        Some(ChartValue::Number(10.0)),
        Some(ChartValue::Text("  ".into())),
        Some(ChartValue::Number(0.0)),
    ];
    let rows: Vec<_> = values
        .into_iter()
        .enumerate()
        .map(|(i, value)| {
            let mut point = ChartDataPoint::new().with("ordinal", ChartValue::Number(i as f64));
            if let Some(value) = value {
                point.insert("x", value);
            }
            point
        })
        .collect();
    let mut cfg = ChartConfig {
        x_axis: Some("x".into()),
        y_axes: vec!["ordinal".into()],
        ..Default::default()
    };
    let ordinals = |points: Vec<ChartDataPoint>| {
        points
            .iter()
            .map(|p| match p.get("ordinal").unwrap() {
                ChartValue::Number(n) => *n as usize,
                _ => panic!(),
            })
            .collect::<Vec<_>>()
    };
    cfg.sort_by = ChartSort::XAsc;
    assert_eq!(
        ordinals(sort_data(rows.clone(), &cfg)),
        [3, 4, 5, 13, 8, 6, 14, 0, 12, 1, 2, 7, 9, 11, 10]
    );
    cfg.sort_by = ChartSort::XDesc;
    assert_eq!(
        ordinals(sort_data(rows.clone(), &cfg)),
        [10, 11, 9, 7, 1, 2, 0, 12, 6, 14, 8, 13, 3, 4, 5]
    );
    cfg.sort_by = ChartSort::YDesc;
    assert_eq!(
        ordinals(sort_data(rows.clone(), &cfg)),
        (0..15).rev().collect::<Vec<_>>()
    );
    cfg.y_axes.clear();
    cfg.sort_by = ChartSort::XAsc;
    assert_eq!(ordinals(sort_data(rows, &cfg)), (0..15).collect::<Vec<_>>());
}
