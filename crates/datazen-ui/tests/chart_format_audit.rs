
use chrono::{Local, TimeZone};

use datazen_ui::support::chart_field_inference::ChartValue;
use datazen_ui::support::chart_format::{
    format_axis_tick, format_compact, format_epoch_ms, format_number, format_percent, is_epoch_ms,
    EPOCH_MS_MAX, EPOCH_MS_MIN,
};

#[test]
fn audit_format_number_matches_en_us_intl() {
    assert_eq!(format_number(Some(-0.0)), "-0");
    assert_eq!(
        format_number(Some(-1e21)),
        "-1,000,000,000,000,000,000,000"
    );
    assert_eq!(
        format_number(Some(1e22)),
        "10,000,000,000,000,000,000,000"
    );
    assert_eq!(format_number(Some(1.005)), "1.01");
    assert_eq!(format_number(Some(1.995)), "2");
    assert_eq!(format_number(Some(-1.995)), "-2");
    assert_eq!(format_number(Some(1000.004)), "1,000");
    assert_eq!(format_number(Some(1000.005)), "1,000.01");
    assert_eq!(format_number(Some(-1e-7)), "-0");
    assert_eq!(format_number(Some(0.1 + 0.2)), "0.3");
}

#[test]
fn audit_compact_threshold_is_1e4_and_percent_is_to_fixed() {
    assert_eq!(format_compact(Some(9999.0)), "9999");
    assert_eq!(format_compact(Some(10_000.0)), "10.0K");
    assert_eq!(format_compact(Some(-0.0)), "0");
    assert_eq!(format_compact(Some(1.005)), "1.0");
    assert_eq!(format_percent(Some(1.0 / 3.0)), "33.3%");
    assert_eq!(format_percent(Some(-0.256)), "-25.6%");
}

#[test]
fn audit_axis_clock_is_local_and_the_window_is_closed_on_both_ends() {
    let below = EPOCH_MS_MIN - 1.0;
    assert!(!is_epoch_ms(below));
    assert!(is_epoch_ms(EPOCH_MS_MIN));
    assert!(is_epoch_ms(EPOCH_MS_MAX));
    assert!(!is_epoch_ms(EPOCH_MS_MAX + 1.0));
    assert_eq!(format_axis_tick(&ChartValue::Number(below)), "946,684,799,999");
    let clock = Local
        .timestamp_millis_opt(EPOCH_MS_MAX as i64)
        .single()
        .map(|dt| dt.format("%H:%M:%S").to_string());
    assert_eq!(
        format_axis_tick(&ChartValue::Number(EPOCH_MS_MAX)),
        clock.expect("2100-01-01 fits in a local timestamp")
    );
    assert_eq!(format_epoch_ms(EPOCH_MS_MIN).len(), 8);
    assert_eq!(
        format_axis_tick(&ChartValue::String("abcdefghijklmnopqrstu".into())),
        "abcdefghijklmnopqr…"
    );
    assert_eq!(
        format_axis_tick(&ChartValue::String("abcdefghij".into())),
        "abcdefghij"
    );
}
