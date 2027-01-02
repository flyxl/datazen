
use chrono::{Datelike, Timelike};

use crate::support::value_presentation::temporal_math::{
    format_offset_seconds, instant_to_wall_parts, is_valid_time_zone_name, validate_instant_parts,
    InstantParts, InstantToWallError, InstantValidationError, TemporalFormatError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimestampOutputFormat {
    Iso,
    IsoTz,
    Locale,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TimeZoneSpec {
    Utc,
    Local,
    Iana { name: String },
}

#[derive(Clone, Debug)]
pub struct TimestampFormatOptions<'a> {
    pub format: TimestampOutputFormat,
    pub display_time_zone: &'a TimeZoneSpec,
    pub locale: &'a str,
}

pub type TimestampFormatResult = Result<String, TemporalFormatError>;


pub fn is_valid_iana_time_zone_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 100 {
        return false;
    }
    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'-' | b'/'))
}

fn local_time_zone_name() -> String {
    match iana_time_zone::get_timezone() {
        Ok(name) if !name.is_empty() => name,
        _ => "UTC".to_string(),
    }
}

pub fn resolve_time_zone_name(spec: &TimeZoneSpec) -> Result<String, TemporalFormatError> {
    match spec {
        TimeZoneSpec::Utc => Ok("UTC".to_string()),
        TimeZoneSpec::Local => Ok(local_time_zone_name()),
        TimeZoneSpec::Iana { name } => {
            if is_valid_iana_time_zone_name(name) {
                Ok(name.clone())
            } else {
                Err(TemporalFormatError::InvalidTimeZone)
            }
        }
    }
}


fn pad2(value: u32) -> String {
    format!("{value:02}")
}

fn format_iso_year(year: i32) -> String {
    if year < 0 {
        format!("-{:04}", -(year as i64))
    } else if year > 9999 {
        format!("+{year}")
    } else {
        format!("{year:04}")
    }
}

fn nanos_to_digits9(nanos: u32) -> String {
    format!("{nanos:09}")
}

fn resolve_fraction_digits(fraction_digits: Option<u8>, nanos: u32) -> usize {
    if let Some(explicit) = fraction_digits {
        return usize::from(explicit);
    }
    if nanos == 0 {
        return 0;
    }
    nanos_to_digits9(nanos).trim_end_matches('0').len()
}

fn format_iso_body(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    fraction_digits: Option<u8>,
    sub_second_nanos: u32,
) -> String {
    let use_digits = resolve_fraction_digits(fraction_digits, sub_second_nanos);
    let fraction = if use_digits == 0 {
        String::new()
    } else {
        format!(".{}", &nanos_to_digits9(sub_second_nanos)[..use_digits])
    };
    format!(
        "{}-{}-{}T{}:{}:{}{}",
        format_iso_year(year),
        pad2(month),
        pad2(day),
        pad2(hour),
        pad2(minute),
        pad2(second),
        fraction
    )
}

struct UtcWall {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    nanos: u32,
}

fn utc_wall_of(instant: &InstantParts) -> Option<UtcWall> {
    let dt = chrono::DateTime::from_timestamp_millis(instant.epoch_ms)?;
    Some(UtcWall {
        year: dt.year(),
        month: dt.month(),
        day: dt.day(),
        hour: dt.hour(),
        minute: dt.minute(),
        second: dt.second(),
        nanos: dt.timestamp_subsec_millis() * 1_000_000 + instant.sub_second_nanos,
    })
}

fn format_iso_utc(instant: &InstantParts) -> TimestampFormatResult {
    let wall = utc_wall_of(instant).ok_or(TemporalFormatError::InvalidInstant)?;
    Ok(format!(
        "{}Z",
        format_iso_body(
            wall.year,
            wall.month,
            wall.day,
            wall.hour,
            wall.minute,
            wall.second,
            instant.fraction_digits,
            wall.nanos
        )
    ))
}

fn format_iso_tz(instant: &InstantParts, time_zone_name: &str) -> TimestampFormatResult {
    let converted =
        instant_to_wall_parts(instant, time_zone_name).map_err(|reason| match reason {
            InstantToWallError::ReadbackFailed => TemporalFormatError::InvalidInstant,
            InstantToWallError::InvalidTimeZone => TemporalFormatError::InvalidTimeZone,
            InstantToWallError::InvalidInstant => TemporalFormatError::InvalidInstant,
            InstantToWallError::OutOfRange => TemporalFormatError::OutOfRange,
        })?;
    let body = format_iso_body(
        converted.wall.year,
        converted.wall.month,
        converted.wall.day,
        converted.wall.hour,
        converted.wall.minute,
        converted.wall.second,
        instant.fraction_digits,
        converted.wall.nanos,
    );
    Ok(format!(
        "{body}{}",
        format_offset_seconds(converted.offset_seconds as f64)
    ))
}


fn short_offset_marker(offset_seconds: i64) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    let seconds = abs % 60;
    if minutes == 0 && seconds == 0 {
        format!("GMT{sign}{hours}")
    } else if seconds == 0 {
        format!("GMT{sign}{hours}:{minutes:02}")
    } else {
        format!("GMT{sign}{hours}:{minutes:02}:{seconds:02}")
    }
}

struct LocaleShape {
    twelve_hour: bool,
    date: fn(u32, u32, i32) -> String,
    date_time_sep: &'static str,
    fraction_sep: char,
}

fn date_en(month: u32, day: u32, year: i32) -> String {
    format!("{}/{}/{}", pad2(month), pad2(day), year)
}

fn date_de(month: u32, day: u32, year: i32) -> String {
    format!("{:02}.{:02}.{year}", day, month)
}

fn date_zh(month: u32, day: u32, year: i32) -> String {
    format!("{year}/{}/{:02}", pad2(month), day)
}

fn locale_shape(locale: &str) -> LocaleShape {
    let lowered = locale.to_ascii_lowercase();
    let (twelve_hour, date, date_time_sep, fraction_sep) = if lowered.starts_with("de") {
        (false, date_de as fn(u32, u32, i32) -> String, ", ", ',')
    } else if lowered.starts_with("zh") {
        (false, date_zh as fn(u32, u32, i32) -> String, " ", '.')
    } else {
        (true, date_en as fn(u32, u32, i32) -> String, ", ", '.')
    };
    LocaleShape {
        twelve_hour,
        date,
        date_time_sep,
        fraction_sep,
    }
}

fn format_locale(
    instant: &InstantParts,
    locale: &str,
    time_zone_name: &str,
) -> TimestampFormatResult {
    if locale.is_empty() {
        return Err(TemporalFormatError::InvalidLocale);
    }
    let utc_wall = utc_wall_of(instant).ok_or(TemporalFormatError::InvalidInstant)?;
    let show_fraction = utc_wall.nanos > 0;
    let converted = instant_to_wall_parts(instant, time_zone_name)
        .map_err(|_| TemporalFormatError::InvalidInstant)?;
    let wall = converted.wall;

    let shape = locale_shape(locale);
    let date = (shape.date)(wall.month, wall.day, wall.year);

    let (time, meridiem) = if shape.twelve_hour {
        let hour12 = match wall.hour % 12 {
            0 => 12,
            other => other,
        };
        (
            format!("{:02}:{:02}:{:02}", hour12, wall.minute, wall.second),
            if wall.hour < 12 { "AM" } else { "PM" },
        )
    } else {
        (
            format!(
                "{}:{}:{}",
                pad2(wall.hour),
                pad2(wall.minute),
                pad2(wall.second)
            ),
            "",
        )
    };
    let time = if show_fraction {
        format!("{time}{}{:03}", shape.fraction_sep, wall.nanos / 1_000_000)
    } else {
        time
    };

    let marker = short_offset_marker(converted.offset_seconds);
    let meridiem_part = if meridiem.is_empty() {
        String::new()
    } else {
        format!(" {meridiem}")
    };
    Ok(format!(
        "{date}{}{time}{meridiem_part} {marker}",
        shape.date_time_sep
    ))
}


pub fn format_timestamp_output(
    instant: &InstantParts,
    opts: &TimestampFormatOptions<'_>,
) -> TimestampFormatResult {
    match validate_instant_parts(instant) {
        Some(InstantValidationError::InvalidInstant) => {
            return Err(TemporalFormatError::InvalidInstant);
        }
        Some(InstantValidationError::OutOfRange) => {
            return Err(TemporalFormatError::OutOfRange);
        }
        None => {}
    }
    let zone_name = resolve_time_zone_name(opts.display_time_zone)?;
    if !is_valid_time_zone_name(&zone_name) {
        return Err(TemporalFormatError::InvalidTimeZone);
    }
    match opts.format {
        TimestampOutputFormat::Iso => format_iso_utc(instant),
        TimestampOutputFormat::IsoTz => format_iso_tz(instant, &zone_name),
        TimestampOutputFormat::Locale => format_locale(instant, opts.locale, &zone_name),
    }
}
