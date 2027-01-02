
mod parse;
mod zone;

pub use parse::{parse_unix_value, parse_wall_clock_text, parse_zoned_timestamp};
use std::cmp::Ordering;
pub use zone::{
    instant_to_wall_parts, is_valid_time_zone_name, resolve_zone, validate_instant_parts,
    wall_clock_to_instant,
};


pub const MIN_SUPPORTED_EPOCH_MS: i64 = -3_217_862_419_200_000;
pub const MAX_SUPPORTED_EPOCH_MS: i64 = 3_093_559_603_199_999;


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantParts {
    pub epoch_ms: i64,
    pub sub_second_nanos: u32,
    pub fraction_digits: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallTime {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub nanos: u32,
    pub fraction_digits: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallComponents {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub nanos: u32,
    pub fraction_digits: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnixValue<'a> {
    Number(f64),
    Text(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnixUnit {
    Seconds,
    Milliseconds,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporalParseError {
    EmptyInput,
    InvalidFormat,
    InvalidIntegerSyntax,
    NotSafeInteger,
    InvalidMonth,
    InvalidDay,
    InvalidHour,
    InvalidMinute,
    InvalidSecond,
    InvalidOffset,
    FractionDigitsOutOfRange,
    OutOfRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporalFormatError {
    InvalidInstant,
    InvalidTimeZone,
    InvalidLocale,
    OutOfRange,
}

impl TemporalParseError {
    pub fn as_kebab(&self) -> &'static str {
        match self {
            TemporalParseError::EmptyInput => "empty-input",
            TemporalParseError::InvalidFormat => "invalid-format",
            TemporalParseError::InvalidIntegerSyntax => "invalid-integer-syntax",
            TemporalParseError::NotSafeInteger => "not-safe-integer",
            TemporalParseError::InvalidMonth => "invalid-month",
            TemporalParseError::InvalidDay => "invalid-day",
            TemporalParseError::InvalidHour => "invalid-hour",
            TemporalParseError::InvalidMinute => "invalid-minute",
            TemporalParseError::InvalidSecond => "invalid-second",
            TemporalParseError::InvalidOffset => "invalid-offset",
            TemporalParseError::FractionDigitsOutOfRange => "fraction-digits-out-of-range",
            TemporalParseError::OutOfRange => "out-of-range",
        }
    }
}

impl WallToInstantError {
    pub fn as_kebab(&self) -> &'static str {
        match self {
            WallToInstantError::DstAmbiguous => "dst-ambiguous",
            WallToInstantError::DstInvalid => "dst-invalid",
            WallToInstantError::InvalidTimeZone => "invalid-time-zone",
            WallToInstantError::InvalidComponents => "invalid-components",
            WallToInstantError::OutOfRange => "out-of-range",
        }
    }
}

impl TemporalFormatError {
    pub fn as_kebab(&self) -> &'static str {
        match self {
            TemporalFormatError::InvalidInstant => "invalid-instant",
            TemporalFormatError::InvalidTimeZone => "invalid-time-zone",
            TemporalFormatError::InvalidLocale => "invalid-locale",
            TemporalFormatError::OutOfRange => "out-of-range",
        }
    }
}

pub type InstantParseResult = Result<InstantParts, TemporalParseError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallClockTextParse {
    Datetime(WallComponents),
    Date(WallDate),
    Time(WallTime),
    Err(TemporalParseError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallToInstantError {
    DstAmbiguous,
    DstInvalid,
    InvalidTimeZone,
    InvalidComponents,
    OutOfRange,
}

pub type WallToInstantResult = Result<InstantParts, WallToInstantError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstantToWallError {
    InvalidTimeZone,
    InvalidInstant,
    OutOfRange,
    ReadbackFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantToWall {
    pub wall: WallComponents,
    pub offset_seconds: i64,
    pub offset_minutes: i64,
}

pub type InstantToWallResult = Result<InstantToWall, InstantToWallError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstantValidationError {
    InvalidInstant,
    OutOfRange,
}


fn epoch_ms_from_utc_parts(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    millisecond: u32,
) -> Option<i64> {
    let naive = chrono::NaiveDate::from_ymd_opt(year, month, day)?.and_hms_milli_opt(
        hour,
        minute,
        second,
        millisecond,
    )?;
    Some(naive.and_utc().timestamp_millis())
}


pub fn format_offset_minutes(offset_minutes: f64) -> String {
    let truncated = offset_minutes.trunc();
    let sign = if truncated < 0.0 { '-' } else { '+' };
    let abs = truncated.abs() as i64;
    format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
}

pub fn format_offset_seconds(offset_seconds: f64) -> String {
    let truncated = offset_seconds.trunc();
    let sign = if truncated < 0.0 { '-' } else { '+' };
    let abs = truncated.abs() as i64;
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    let seconds = abs % 60;
    let head = format!("{sign}{hours:02}:{minutes:02}");
    if seconds == 0 {
        head
    } else {
        format!("{head}:{seconds:02}")
    }
}

pub fn compare_instants(a: &InstantParts, b: &InstantParts) -> Ordering {
    a.epoch_ms
        .cmp(&b.epoch_ms)
        .then(a.sub_second_nanos.cmp(&b.sub_second_nanos))
}
