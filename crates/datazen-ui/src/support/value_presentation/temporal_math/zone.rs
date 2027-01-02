use super::{
    epoch_ms_from_utc_parts, InstantParts, InstantToWall, InstantToWallError, InstantToWallResult,
    InstantValidationError, WallComponents, WallToInstantError, WallToInstantResult,
    MAX_SUPPORTED_EPOCH_MS, MIN_SUPPORTED_EPOCH_MS,
};
use crate::support::formatters::days_in_month;
use chrono::{Datelike, Offset, Timelike};
use chrono_tz::{Tz, TZ_VARIANTS};

const DAY_MS: i64 = 86_400_000;

pub(super) fn positive_mod(value: i64, modulus: i64) -> i64 {
    ((value % modulus) + modulus) % modulus
}


pub fn resolve_zone(name: &str) -> Option<Tz> {
    if let Ok(tz) = name.parse::<Tz>() {
        return Some(tz);
    }
    TZ_VARIANTS
        .iter()
        .find(|variant| variant.name().eq_ignore_ascii_case(name))
        .copied()
}

pub fn is_valid_time_zone_name(name: &str) -> bool {
    resolve_zone(name).is_some()
}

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

fn read_offset_seconds_at(epoch_ms: i64, zone: Tz) -> Option<i64> {
    let dt = chrono::DateTime::from_timestamp_millis(epoch_ms)?.with_timezone(&zone);
    Some(i64::from(dt.offset().fix().local_minus_utc()))
}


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
        offset_minutes: offset_seconds / 60,
    })
}
