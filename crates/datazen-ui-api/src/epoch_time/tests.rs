use super::iso_from_epoch_ms;

#[test]
fn iso_from_epoch_ms_formats_the_epoch_and_known_dates() {
    assert_eq!(
        iso_from_epoch_ms(0.0).as_deref(),
        Some("1970-01-01T00:00:00.000Z")
    );
    assert_eq!(
        iso_from_epoch_ms(1000.0).as_deref(),
        Some("1970-01-01T00:00:01.000Z")
    );
    // 2026-01-01T00:00:00Z.
    assert_eq!(
        iso_from_epoch_ms(1_767_225_600_000.0).as_deref(),
        Some("2026-01-01T00:00:00.000Z")
    );
}

#[test]
fn iso_from_epoch_ms_floors_negative_epochs_before_1970() {
    assert_eq!(
        iso_from_epoch_ms(-1.0).as_deref(),
        Some("1969-12-31T23:59:59.999Z")
    );
    assert_eq!(
        iso_from_epoch_ms(-1.5).as_deref(),
        Some("1969-12-31T23:59:59.999Z")
    );
}

#[test]
fn iso_from_epoch_ms_truncates_fractional_milliseconds() {
    // TimeClip truncates toward zero.
    assert_eq!(
        iso_from_epoch_ms(1000.7).as_deref(),
        Some("1970-01-01T00:00:01.000Z")
    );
    assert_eq!(
        iso_from_epoch_ms(-1000.7).as_deref(),
        Some("1969-12-31T23:59:59.000Z")
    );
}

#[test]
fn iso_from_epoch_ms_rejects_non_finite_and_out_of_range_inputs() {
    assert_eq!(iso_from_epoch_ms(f64::NAN), None);
    assert_eq!(iso_from_epoch_ms(f64::INFINITY), None);
    // Beyond Date's ±8.64e15 ms range → Invalid Date → toISOString throws.
    assert_eq!(iso_from_epoch_ms(8.64e15 + 1.0), None);
    assert_eq!(iso_from_epoch_ms(-8.64e15 - 1.0), None);
    assert_eq!(
        iso_from_epoch_ms(8.64e15).as_deref(),
        Some("+275760-09-13T00:00:00.000Z")
    );
}
