//! IANA zone resolution, DST validity/ambiguity and civil/instant conversion.
use super::{
    epoch_ms_from_utc_parts, InstantParts, InstantToWall, InstantToWallError, InstantToWallResult,
    InstantValidationError, WallComponents, WallToInstantError, WallToInstantResult,
    MAX_SUPPORTED_EPOCH_MS, MIN_SUPPORTED_EPOCH_MS,
};
use crate::support::formatters::days_in_month;
use chrono::{Datelike, Offset, Timelike};
use chrono_tz::{Tz, TZ_VARIANTS};

const DAY_MS: i64 = 86_400_000;

/// Mathematical modulo, always non-negative: `positive_mod(-1235, 1000) == 765`.
pub(super) fn positive_mod(value: i64, modulus: i64) -> i64 {
    ((value % modulus) + modulus) % modulus
}

// ---------------------------------------------------------------------------
// Zone resolution + Intl readback (chrono-tz)
// ---------------------------------------------------------------------------

/// Resolve an IANA zone name. Exact `chrono-tz` parse first, then an
/// ASCII case-insensitive scan over the variant table — ICU accepts and
/// canonicalizes lowercase zone ids (`asia/shanghai`), and this mirrors that
/// locked Node behavior. Whitespace-padded / non-IANA names resolve to None.
pub fn resolve_zone(name: &str) -> Option<Tz> {
    if let Ok(tz) = name.parse::<Tz>() {
        return Some(tz);
    }
    TZ_VARIANTS
        .iter()
        .find(|variant| variant.name().eq_ignore_ascii_case(name))
        .copied()
}

/// Whether the name is a usable IANA zone (React `isValidTimeZoneName`).
pub fn is_valid_time_zone_name(name: &str) -> bool {
    resolve_zone(name).is_some()
}

/// Readback wall components of an instant in a zone (civil milliseconds are
/// `positive_mod(epoch_ms, 1000)` — offsets are whole seconds, so they never
/// disturb the millisecond field).
#[derive(Clone, Copy, Debug)]
struct ReadbackWall {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    millisecond: i64,
}

fn read_wall_parts(epoch_ms: i64, zone: Tz) -> Option<ReadbackWall> {
    let dt = chrono::DateTime::from_timestamp_millis(epoch_ms)?.with_timezone(&zone);
    Some(ReadbackWall {
        year: dt.year(),
        month: dt.month(),
        day: dt.day(),
        hour: dt.hour(),
        minute: dt.minute(),
        second: dt.second(),
        millisecond: positive_mod(epoch_ms, 1000),
    })
}

/// The zone's actual UTC offset (seconds) at an instant.
fn read_offset_seconds_at(epoch_ms: i64, zone: Tz) -> Option<i64> {
    let dt = chrono::DateTime::from_timestamp_millis(epoch_ms)?.with_timezone(&zone);
    Some(i64::from(dt.offset().fix().local_minus_utc()))
}

// ---------------------------------------------------------------------------
// Wall clock + zone → instant (DST double-check)
// ---------------------------------------------------------------------------

/// Runtime guard over [`WallComponents`] (React `checkWallComponents`).
fn check_wall_components(wall: &WallComponents) -> Option<WallToInstantError> {
    if !(1..=12).contains(&wall.month) {
        return Some(WallToInstantError::InvalidComponents);
    }
    if wall.day < 1 || wall.day > days_in_month(wall.year, wall.month) {
        return Some(WallToInstantError::InvalidComponents);
    }
    if wall.hour > 23 || wall.minute > 59 || wall.second > 59 {
        return Some(WallToInstantError::InvalidComponents);
    }
    if wall.nanos > 999_999_999 {
        return Some(WallToInstantError::InvalidComponents);
    }
    if let Some(digits) = wall.fraction_digits {
        if digits > 9 {
            return Some(WallToInstantError::InvalidComponents);
        }
    }
    None
}

/// Wall components + IANA zone → exact instant, refusing to guess at DST:
/// spring-forward gaps are `DstInvalid`, fall-back repeats are
/// `DstAmbiguous`. The candidate-offset probes at ±24 h cover every current
/// tzdata zone (including whole-day jumps like 2011 Pacific/Apia).
///
/// Precision passthrough: `wall.nanos`' millisecond digits join `epoch_ms`,
/// the remainder becomes `sub_second_nanos`, and `fraction_digits` passes
/// through untouched (`None` stays `None` — no invented zeros).
pub fn wall_clock_to_instant(wall: &WallComponents, time_zone: &str) -> WallToInstantResult {
    if let Some(error) = check_wall_components(wall) {
        return Err(error);
    }
    let Some(zone) = resolve_zone(time_zone) else {
        return Err(WallToInstantError::InvalidTimeZone);
    };
    let as_utc = match epoch_ms_from_utc_parts(
        wall.year,
        wall.month,
        wall.day,
        wall.hour,
        wall.minute,
        wall.second,
        wall.nanos / 1_000_000,
    ) {
        Some(ms) => ms,
        None => return Err(WallToInstantError::OutOfRange),
    };
    // Probes may go one day out of range; the final instant is tightened
    // against the support bounds below.
    if !(MIN_SUPPORTED_EPOCH_MS - DAY_MS..=MAX_SUPPORTED_EPOCH_MS + DAY_MS).contains(&as_utc) {
        return Err(WallToInstantError::OutOfRange);
    }

    let mut candidate_offsets: Vec<i64> = Vec::new();
    for probe in [as_utc - DAY_MS, as_utc, as_utc + DAY_MS] {
        if let Some(offset) = read_offset_seconds_at(probe, zone) {
            if !candidate_offsets.contains(&offset) {
                candidate_offsets.push(offset);
            }
        }
    }

    let wall_ms_part = i64::from(wall.nanos / 1_000_000);
    let mut matches: Vec<i64> = Vec::new();
    for offset_seconds in candidate_offsets {
        let candidate_ms = as_utc - offset_seconds * 1000;
        let Some(rb) = read_wall_parts(candidate_ms, zone) else {
            continue;
        };
        if rb.year == wall.year
            && rb.month == wall.month
            && rb.day == wall.day
            && rb.hour == wall.hour
            && rb.minute == wall.minute
            && rb.second == wall.second
            && rb.millisecond == wall_ms_part
        {
            matches.push(candidate_ms);
        }
    }

    match matches.len() {
        0 => Err(WallToInstantError::DstInvalid),
        1 => {
            let epoch_ms = matches[0];
            if !(MIN_SUPPORTED_EPOCH_MS..=MAX_SUPPORTED_EPOCH_MS).contains(&epoch_ms) {
                return Err(WallToInstantError::OutOfRange);
            }
            Ok(InstantParts {
                epoch_ms,
                sub_second_nanos: wall.nanos % 1_000_000,
                fraction_digits: wall.fraction_digits,
            })
        }
        _ => Err(WallToInstantError::DstAmbiguous),
    }
}

// ---------------------------------------------------------------------------
// Instant → wall components
// ---------------------------------------------------------------------------

/// Runtime guard over [`InstantParts`] (React `validateInstantParts`):
/// `None` = valid. The JS non-object / non-integer guards are type-level
/// here (`i64`/`u32`/`Option<u8>` cannot carry them).
pub fn validate_instant_parts(instant: &InstantParts) -> Option<InstantValidationError> {
    if instant.sub_second_nanos > 999_999 {
        return Some(InstantValidationError::InvalidInstant);
    }
    if let Some(digits) = instant.fraction_digits {
        if digits > 9 {
            return Some(InstantValidationError::InvalidInstant);
        }
    }
    if !(MIN_SUPPORTED_EPOCH_MS..=MAX_SUPPORTED_EPOCH_MS).contains(&instant.epoch_ms) {
        return Some(InstantValidationError::OutOfRange);
    }
    None
}

/// Instant → wall components in a zone + the zone's actual offset.
/// `sub_second_nanos` is carried into `wall.nanos` (civil milliseconds × 10⁶
/// + remainder — never a borrow); `fraction_digits` passes through.
pub fn instant_to_wall_parts(instant: &InstantParts, time_zone: &str) -> InstantToWallResult {
    match validate_instant_parts(instant) {
        Some(InstantValidationError::InvalidInstant) => {
            return Err(InstantToWallError::InvalidInstant);
        }
        Some(InstantValidationError::OutOfRange) => return Err(InstantToWallError::OutOfRange),
        None => {}
    }
    let Some(zone) = resolve_zone(time_zone) else {
        return Err(InstantToWallError::InvalidTimeZone);
    };
    let Some(rb) = read_wall_parts(instant.epoch_ms, zone) else {
        return Err(InstantToWallError::ReadbackFailed);
    };
    let Some(as_utc) = epoch_ms_from_utc_parts(
        rb.year,
        rb.month,
        rb.day,
        rb.hour,
        rb.minute,
        rb.second,
        rb.millisecond as u32,
    ) else {
        return Err(InstantToWallError::ReadbackFailed);
    };
    let offset_seconds = (as_utc - instant.epoch_ms) / 1000;
    Ok(InstantToWall {
        wall: WallComponents {
            year: rb.year,
            month: rb.month,
            day: rb.day,
            hour: rb.hour,
            minute: rb.minute,
            second: rb.second,
            nanos: (rb.millisecond as u32) * 1_000_000 + instant.sub_second_nanos,
            fraction_digits: instant.fraction_digits,
        },
        offset_seconds,
        // i64 division truncates toward zero — Math.trunc's exact behavior.
        offset_minutes: offset_seconds / 60,
    })
}
