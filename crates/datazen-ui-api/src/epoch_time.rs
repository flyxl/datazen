/// `new Date(ms).toISOString()` — the pure half of React's clock usage.
///
/// Produces the UTC `YYYY-MM-DDTHH:MM:SS.sssZ` form for epoch milliseconds:
/// fractional input is truncated toward zero first (`TimeClip`), the day
/// split is floored (negative epochs land before 1970), and out-of-range
/// inputs (`|ms| > 8.64e15`) return `None` — the moment JS produces an
/// Invalid Date and `toISOString()` throws `RangeError: Invalid time value`.
/// Years beyond ±9999 use ECMAScript's extended-year spelling (`+275760-…`,
/// `-000001-…`).
pub fn iso_from_epoch_ms(ms: f64) -> Option<String> {
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        return None;
    }
    let clipped = ms.trunc();
    let days = (clipped / 86_400_000.0).floor();
    let millis_of_day = clipped - days * 86_400_000.0;
    let (year, month, day) = civil_from_days(days as i64);
    let millis_of_day = millis_of_day as i64;
    let hour = millis_of_day / 3_600_000;
    let minute = (millis_of_day / 60_000) % 60;
    let second = (millis_of_day / 1_000) % 60;
    let millis = millis_of_day % 1_000;
    let year = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else if year > 9999 {
        format!("+{year}")
    } else {
        format!("-{:06}", -year)
    };
    Some(format!(
        "{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    ))
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 → (y, m, d).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

#[cfg(test)]
mod tests {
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
}
