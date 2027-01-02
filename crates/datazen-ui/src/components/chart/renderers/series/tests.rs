use super::*;

#[test]
fn plain_tooltip_keeps_raw_slots_and_exact_display_spelling() {
    for (value, expected) in [
        (ChartValue::Text("原样 α".into()), "原样 α"),
        (ChartValue::Text("".into()), ""),
        (ChartValue::Number(-0.0), "0"),
        (ChartValue::Number(3.25), "3.25"),
        (ChartValue::Number(f64::NAN), "NaN"),
        (ChartValue::Number(f64::INFINITY), "Infinity"),
        (ChartValue::Number(f64::NEG_INFINITY), "-Infinity"),
        (ChartValue::Null, ""),
    ] {
        let point = ChartDataPoint::new().with("value", value);
        assert_eq!(slot_display(&point, "value"), expected);
        assert_eq!(slot_display(&point, "missing"), "");
        assert_eq!(entry_line("", slot_display(&point, "value")), expected);
        assert_eq!(
            entry_line("series", slot_display(&point, "value")),
            format!("series : {expected}")
        );
    }
}
