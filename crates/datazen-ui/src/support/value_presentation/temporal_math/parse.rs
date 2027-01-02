//! Exact ASCII cursor parsing for zoned, UNIX and civil wall-clock values.
use super::zone::positive_mod;
use super::{
    epoch_ms_from_utc_parts, InstantParseResult, InstantParts, TemporalParseError, UnixUnit,
    UnixValue, WallClockTextParse, WallComponents, WallDate, WallTime, MAX_SUPPORTED_EPOCH_MS,
    MIN_SUPPORTED_EPOCH_MS,
};
use crate::support::formatters::days_in_month;

/// JavaScript's `Number.MAX_SAFE_INTEGER` — the boundary of the `f64` input
/// path in [`parse_unix_value`].
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0; // 2^53 - 1

// ---------------------------------------------------------------------------
// Hand-rolled cursor parsing (the React regex grammars, char for char)
// ---------------------------------------------------------------------------

fn is_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

/// Read exactly `n` ASCII digits at `i`; `None` if fewer are available.
fn digits(bytes: &[u8], i: &mut usize, n: usize) -> Option<u32> {
    if *i + n > bytes.len() || !bytes[*i..*i + n].iter().all(|&b| is_digit(b)) {
        return None;
    }
    let mut value: u32 = 0;
    for _ in 0..n {
        value = value * 10 + u32::from(bytes[*i] - b'0');
        *i += 1;
    }
    Some(value)
}

/// `[+-]?\d{4,6}` — the extended-year field (sign optional, 4–6 digits).
struct YearField {
    year: i32,
}

fn parse_extended_year(bytes: &[u8], i: &mut usize) -> Option<YearField> {
    let mut sign = 1i32;
    if *i < bytes.len() && (bytes[*i] == b'+' || bytes[*i] == b'-') {
        if bytes[*i] == b'-' {
            sign = -1;
        }
        *i += 1;
    }
    let start = *i;
    while *i < bytes.len() && is_digit(bytes[*i]) {
        *i += 1;
    }
    let count = *i - start;
    if !(4..=6).contains(&count) {
        return None;
    }
    let mut value: i32 = 0;
    for &b in &bytes[start..*i] {
        value = value * 10 + i32::from(b - b'0');
    }
    Some(YearField { year: sign * value })
}

/// Fractional seconds `\.\d+` → (digit count, nanos-within-second). The
/// digit run may exceed 9 — the caller reports `FractionDigitsOutOfRange`,
/// mirroring the regex `\d+` plus the length check. Only the first 9 digits
/// feed the nanosecond value, so overlong runs never overflow the parse.
fn parse_fraction(bytes: &[u8], i: &mut usize) -> Option<(usize, u32)> {
    debug_assert_eq!(bytes[*i], b'.');
    *i += 1;
    let start = *i;
    while *i < bytes.len() && is_digit(bytes[*i]) {
        *i += 1;
    }
    if *i == start {
        return None; // `\d+` needs at least one digit
    }
    let text = std::str::from_utf8(&bytes[start..*i]).ok()?;
    let mut padded = text[..text.len().min(9)].to_owned();
    while padded.len() < 9 {
        padded.push('0');
    }
    let nanos: u32 = padded.parse().ok()?;
    Some((text.len(), nanos))
}

/// One of the three wall-clock shapes the wall parser accepts:
/// `HH:MM`, `HH:MM:SS`, `HH:MM:SS.f…`.
struct TimeField {
    hour: u32,
    minute: u32,
    second: u32,
    fraction_digits: usize,
    nanos: u32,
}

fn parse_time_field(bytes: &[u8], i: &mut usize) -> Option<TimeField> {
    let hour = digits(bytes, i, 2)?;
    if bytes.get(*i) != Some(&b':') {
        return None;
    }
    *i += 1;
    let minute = digits(bytes, i, 2)?;
    let mut second = 0;
    let mut fraction_digits = 0;
    let mut nanos = 0;
    if bytes.get(*i) == Some(&b':') {
        *i += 1;
        second = digits(bytes, i, 2)?;
        if bytes.get(*i) == Some(&b'.') {
            let (fd, n) = parse_fraction(bytes, i)?;
            fraction_digits = fd;
            nanos = n;
        }
    }
    Some(TimeField {
        hour,
        minute,
        second,
        fraction_digits,
        nanos,
    })
}

/// The parsed shape of a zoned timestamp, before component validation.
struct ZonedShape {
    year: i32,
    month: u32,
    day: u32,
    time: TimeField,
    offset_hour: u32,
    offset_minute: u32,
    offset_ms: i64,
}

/// `[+-]?\d{4,6}-\d{2}-\d{2}[Tt ]HH:MM(:SS(.f+)?)?(Z|z|[+-]\d{2}(:?\d{2})?)`
/// consumed to the very end of the input. `None` = `invalid-format`.
fn match_zoned_shape(text: &str) -> Option<ZonedShape> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let year = parse_extended_year(bytes, &mut i)?.year;
    if bytes.get(i) != Some(&b'-') {
        return None;
    }
    i += 1;
    let month = digits(bytes, &mut i, 2)?;
    if bytes.get(i) != Some(&b'-') {
        return None;
    }
    i += 1;
    let day = digits(bytes, &mut i, 2)?;
    match bytes.get(i) {
        Some(b'T') | Some(b't') | Some(b' ') => i += 1,
        _ => return None,
    }
    let time = parse_time_field(bytes, &mut i)?;
    let zone = &bytes[i..];
    let (offset_hour, offset_minute, offset_ms) = if zone == b"Z" || zone == b"z" {
        (0, 0, 0)
    } else if zone.first() == Some(&b'+') || zone.first() == Some(&b'-') {
        let sign: i64 = if zone[0] == b'-' { -1 } else { 1 };
        let mut j = 1;
        let offset_hour = digits(zone, &mut j, 2)?;
        let offset_minute = if zone.len() > 3 {
            // `:?\d{2}` — exactly two more digits, optional colon before.
            if zone[j] == b':' {
                j += 1;
            }
            digits(zone, &mut j, 2)?
        } else {
            0
        };
        if j != zone.len() {
            return None; // trailing garbage after the offset
        }
        (
            offset_hour,
            offset_minute,
            sign * (i64::from(offset_hour) * 3_600_000 + i64::from(offset_minute) * 60_000),
        )
    } else {
        return None;
    };
    Some(ZonedShape {
        year,
        month,
        day,
        time,
        offset_hour,
        offset_minute,
        offset_ms,
    })
}

/// Parse a zoned timestamp into an exact instant, keeping all fraction
/// precision. Error precedence is React's verbatim: shape → month → day →
/// hour → minute → second → fraction length → offset range → support range.
pub fn parse_zoned_timestamp(text: &str) -> InstantParseResult {
    if text.is_empty() {
        return Err(TemporalParseError::EmptyInput);
    }
    let Some(shape) = match_zoned_shape(text) else {
        return Err(TemporalParseError::InvalidFormat);
    };
    if !(1..=12).contains(&shape.month) {
        return Err(TemporalParseError::InvalidMonth);
    }
    if shape.day < 1 || shape.day > days_in_month(shape.year, shape.month) {
        return Err(TemporalParseError::InvalidDay);
    }
    if shape.time.hour > 23 {
        return Err(TemporalParseError::InvalidHour);
    }
    if shape.time.minute > 59 {
        return Err(TemporalParseError::InvalidMinute);
    }
    if shape.time.second > 59 {
        return Err(TemporalParseError::InvalidSecond);
    }
    if shape.time.fraction_digits > 9 {
        return Err(TemporalParseError::FractionDigitsOutOfRange);
    }
    // The offset's own range (React checks the parsed fields, so `+05:60`
    // is invalid even though it combines to a whole hour).
    if shape.offset_hour > 23 || shape.offset_minute > 59 {
        return Err(TemporalParseError::InvalidOffset);
    }
    let nanos_within_second = u64::from(shape.time.nanos);
    let epoch_ms = match epoch_ms_from_utc_parts(
        shape.year,
        shape.month,
        shape.day,
        shape.time.hour,
        shape.time.minute,
        shape.time.second,
        (nanos_within_second / 1_000_000) as u32,
    ) {
        Some(ms) => ms - shape.offset_ms,
        // Six-digit garbage years beyond chrono's range — React's NaN path.
        None => return Err(TemporalParseError::OutOfRange),
    };
    if !(MIN_SUPPORTED_EPOCH_MS..=MAX_SUPPORTED_EPOCH_MS).contains(&epoch_ms) {
        return Err(TemporalParseError::OutOfRange);
    }
    // Split invariant: first 3 fraction digits go into epoch_ms (already
    // there via the millisecond field), the last 6 are sub_second_nanos.
    // Offsets are whole seconds, so the millisecond alignment survives.
    Ok(InstantParts {
        epoch_ms,
        sub_second_nanos: (nanos_within_second % 1_000_000) as u32,
        fraction_digits: Some(shape.time.fraction_digits as u8),
    })
}

/// Parse a Unix timestamp. `f64` inputs must be safe integers (the JSON
/// number path); strings go through `i128` so seconds→milliseconds never
/// loses precision (React's BigInt domain).
pub fn parse_unix_value(value: UnixValue, unit: UnixUnit) -> InstantParseResult {
    let multiplier: i128 = match unit {
        UnixUnit::Seconds => 1000,
        UnixUnit::Milliseconds => 1,
    };
    let ms_big: i128 = match value {
        UnixValue::Number(number) => {
            // NaN / ±Infinity / fractional / beyond 2^53-1 are all rejected
            // with the same code as Number.isSafeInteger.
            if !number.is_finite() || number.fract() != 0.0 || number.abs() > MAX_SAFE_INTEGER {
                return Err(TemporalParseError::NotSafeInteger);
            }
            (number as i128)
                .checked_mul(multiplier)
                .ok_or(TemporalParseError::OutOfRange)?
        }
        UnixValue::Text(text) => {
            let bytes = text.as_bytes();
            let mut j = 0;
            if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
                j += 1;
            }
            let digit_start = j;
            while j < bytes.len() && is_digit(bytes[j]) {
                j += 1;
            }
            if j != bytes.len() || j == digit_start {
                return Err(TemporalParseError::InvalidIntegerSyntax);
            }
            // Syntax is pre-validated, so a parse failure can only be an
            // i128 overflow — far beyond the support bounds either way
            // (React's BigInt path reports the same out-of-range).
            let parsed: i128 = text.parse().map_err(|_| TemporalParseError::OutOfRange)?;
            parsed
                .checked_mul(multiplier)
                .ok_or(TemporalParseError::OutOfRange)?
        }
    };
    if ms_big < i128::from(MIN_SUPPORTED_EPOCH_MS) || ms_big > i128::from(MAX_SUPPORTED_EPOCH_MS) {
        return Err(TemporalParseError::OutOfRange);
    }
    let epoch_ms = ms_big as i64;
    // BUG-003: a nonzero millisecond remainder must report 3 fraction
    // digits or the iso/iso-tz output silently drops it; negative epochs
    // take the positive-modulo path (−1 ms → civil 999 ms → 3 digits).
    let fraction_digits = if positive_mod(epoch_ms, 1000) == 0 {
        0
    } else {
        3
    };
    Ok(InstantParts {
        epoch_ms,
        sub_second_nanos: 0,
        fraction_digits: Some(fraction_digits),
    })
}

/// Parse zone-free text into wall components — three shapes (datetime /
/// date / time), never any zone interpretation. Zone-bearing text is
/// `invalid-format` here; it belongs to [`parse_zoned_timestamp`].
pub fn parse_wall_clock_text(text: &str) -> WallClockTextParse {
    if text.is_empty() {
        return WallClockTextParse::Err(TemporalParseError::EmptyInput);
    }
    let bytes = text.as_bytes();

    // datetime: date + [Tt ] + time, consumed to the end.
    let mut i = 0;
    if let Some(year_field) = parse_extended_year(bytes, &mut i) {
        if bytes.get(i) == Some(&b'-') {
            i += 1;
            if let Some(month) = digits(bytes, &mut i, 2) {
                if bytes.get(i) == Some(&b'-') {
                    i += 1;
                    if let Some(day) = digits(bytes, &mut i, 2) {
                        if matches!(bytes.get(i), Some(b'T') | Some(b't') | Some(b' ')) {
                            i += 1;
                            if let Some(time) = parse_time_field(bytes, &mut i) {
                                if i == bytes.len() {
                                    return wall_components_or_err(
                                        year_field.year,
                                        month,
                                        day,
                                        time,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // date-only.
    let mut i = 0;
    if let Some(year_field) = parse_extended_year(bytes, &mut i) {
        if bytes.get(i) == Some(&b'-') {
            i += 1;
            if let Some(month) = digits(bytes, &mut i, 2) {
                if bytes.get(i) == Some(&b'-') {
                    i += 1;
                    if let Some(day) = digits(bytes, &mut i, 2) {
                        if i == bytes.len() {
                            if !(1..=12).contains(&month) {
                                return WallClockTextParse::Err(TemporalParseError::InvalidMonth);
                            }
                            if day < 1 || day > days_in_month(year_field.year, month) {
                                return WallClockTextParse::Err(TemporalParseError::InvalidDay);
                            }
                            return WallClockTextParse::Date(WallDate {
                                year: year_field.year,
                                month,
                                day,
                            });
                        }
                    }
                }
            }
        }
    }

    // time-only.
    let mut i = 0;
    if let Some(time) = parse_time_field(bytes, &mut i) {
        if i == bytes.len() {
            if time.hour > 23 {
                return WallClockTextParse::Err(TemporalParseError::InvalidHour);
            }
            if time.minute > 59 {
                return WallClockTextParse::Err(TemporalParseError::InvalidMinute);
            }
            if time.second > 59 {
                return WallClockTextParse::Err(TemporalParseError::InvalidSecond);
            }
            if time.fraction_digits > 9 {
                return WallClockTextParse::Err(TemporalParseError::FractionDigitsOutOfRange);
            }
            return WallClockTextParse::Time(WallTime {
                hour: time.hour,
                minute: time.minute,
                second: time.second,
                nanos: time.nanos,
                fraction_digits: Some(time.fraction_digits as u8),
            });
        }
    }

    WallClockTextParse::Err(TemporalParseError::InvalidFormat)
}

/// datetime shape → validated components (React's `buildWallComponents`).
fn wall_components_or_err(year: i32, month: u32, day: u32, time: TimeField) -> WallClockTextParse {
    if !(1..=12).contains(&month) {
        return WallClockTextParse::Err(TemporalParseError::InvalidMonth);
    }
    if day < 1 || day > days_in_month(year, month) {
        return WallClockTextParse::Err(TemporalParseError::InvalidDay);
    }
    if time.hour > 23 {
        return WallClockTextParse::Err(TemporalParseError::InvalidHour);
    }
    if time.minute > 59 {
        return WallClockTextParse::Err(TemporalParseError::InvalidMinute);
    }
    if time.second > 59 {
        return WallClockTextParse::Err(TemporalParseError::InvalidSecond);
    }
    if time.fraction_digits > 9 {
        return WallClockTextParse::Err(TemporalParseError::FractionDigitsOutOfRange);
    }
    WallClockTextParse::Datetime(WallComponents {
        year,
        month,
        day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
        nanos: time.nanos,
        fraction_digits: Some(time.fraction_digits as u8),
    })
}
