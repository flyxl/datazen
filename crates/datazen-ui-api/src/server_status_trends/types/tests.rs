use super::*;

#[test]
fn catalog_shape_is_pinned() {
    assert_eq!(TREND_SERIES.len(), 17);
    assert_eq!(TREND_SERIES[0].0, "qps");
    assert_eq!(TREND_SERIES[0].1.kind, TrendKind::Rate);
    assert_eq!(TREND_SERIES[0].1.counter, Some("questionsCounter"));
    assert_eq!(TREND_SERIES[14].0, "sessionTotal");
    assert_eq!(TREND_SERIES[14].1.kind, TrendKind::Gauge);
    assert_eq!(TREND_SERIES[14].1.field, Some("sessionTotal"));
    assert_eq!(
        COMMAND_KEYS.map(|key| key.as_str()),
        ["select", "insert", "update", "delete"]
    );
    assert_eq!(TrendKind::Rate.as_str(), "rate");
    assert_eq!(TrendKind::Gauge.as_str(), "gauge");
}
