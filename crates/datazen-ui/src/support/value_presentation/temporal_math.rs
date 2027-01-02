//! Port of `packages/frontend/src/lib/valuePresentation/temporalMath.ts`.
//!
//! The pure math core of the timestamp presentation: exact instants
//! (epoch-milliseconds **floored** plus an intra-millisecond nanosecond
//! remainder), strict text parsers for zoned / wall-clock / Unix inputs, and
//! the wall-clock ↔ instant conversions with DST ambiguity detection
//! (issue-32 design §8, T02). No state, no Store, no Rune tree.
//!
//! # What maps where
//!
//! - **Intl `DateTimeFormat(timeZone)` readback → `chrono-tz`.** React reads
//!   wall components out of `Intl.formatToParts` (with an explicit `era`
//!   part so "501 BC" becomes astronomical year -500). `chrono-tz`'s
//!   `DateTime<Tz>` carries astronomical years natively (negative for BC) and
//!   the same IANA transition table, including historical sub-minute LMT
//!   offsets (Asia/Shanghai 1850 → +08:05:43 = 29143 s). The era juggling is
//!   therefore unnecessary here.
//! - **`Date.UTC`'s 0–99-year quirk → nothing.** React corrects
//!   `Date.UTC(50, …) == 1950` by adding/subtracting 400 Gregorian years.
//!   `chrono`'s `NaiveDate::from_ymd_opt(50, …)` is already astronomical
//!   year 50, so [`epoch_ms_from_utc_parts`] needs no correction; the test
//!   that pins `0050-01-01` → first century still passes byte-identically.
//! - **`Date.UTC` overflow to NaN → `None`.** Six-digit garbage years
//!   (999999) exceed chrono's representable range
//!   (±262143 years); [`epoch_ms_from_utc_parts`] returns `None` and the
//!   callers report `OutOfRange`, exactly like React's NaN path.
//! - **BigInt seconds→milliseconds math → `i128`.** [`parse_unix_value`]
//!   multiplies in `i128` and range-checks against the support bounds before
//!   narrowing to `i64`; every in-range epoch ms is far inside `i64`.
//! - **The formatter cache (Map, 64-entry LRU) is elided.** It exists purely
//!   so `Intl.DateTimeFormat` construction is not repeated per cell;
//!   `chrono-tz`'s `Tz` is a `Copy` enum and `DateTime::from_timestamp_millis`
//!   has nothing to construct. Same input, same output — caching would only
//!   move the clock.
//! - **Intl's case-insensitive zone-name canonicalization** (ICU accepts
//!   `asia/shanghai`) is mirrored by [`resolve_zone`]: an exact
//!   `chrono-tz` parse first, then an ASCII case-insensitive scan of
//!   `TZ_VARIANTS`. Whitespace-padded and non-IANA names still fail.
//! - **Regexes → hand-rolled cursor parsers.** The three React regexes
//!   (`ZONED_TIMESTAMP_RE`, `DATE_ONLY_RE`, `TIME_ONLY_RE`,
//!   `WALL_DATETIME_RE`) are small enough to parse by hand, which also keeps
//!   the `regex` crate out of this crate's dependency graph. Acceptance is
//!   char-for-char the regex grammar, including the full-consumption
//!   requirement (trailing whitespace is `invalid-format`, not trimmed).
//!
//! # Known deltas (type-level guards)
//!
//! React guards against runtime garbage with `not-a-string` /
//! `not-a-number-or-string` / non-object wall input; those inputs are
//! unrepresentable against `&str` / [`UnixValue`] / [`WallComponents`], so
//! the error codes do not exist here. Every guard that survives typing is
//! kept: `sub_second_nanos > 999_999`, `fraction_digits > 9`, month/day/
//! hour/minute/second range, `nanos > 999_999_999` all report the same
//! stable codes as React. Negative and fractional field values that Rust
//! types cannot hold (`nanos: -1`, `nanos: 0.5`) are likewise type-level.
//!
//! # Precision invariants (from the React header, unchanged)
//!
//! - `epoch_ms` is the instant **floored** to whole milliseconds; for
//!   negative instants floor is one millisecond further from zero than
//!   truncation (`-1234.000567 ms → epoch_ms -1235`).
//! - `sub_second_nanos ∈ [0, 999_999]` is the intra-**millisecond** remainder
//!   (not intra-second); the decomposition is unique, so
//!   [`compare_instants`] is a strict total order by component comparison.
//! - Wall-second nanos = `positive_mod(epoch_ms, 1000) × 10⁶ +
//!   sub_second_nanos`; civil milliseconds carry, the remainder only adds.
//! - Support range: years [-100000, 100000] inclusive
//!   (`epoch_ms ∈ [MIN_SUPPORTED_EPOCH_MS, MAX_SUPPORTED_EPOCH_MS]`);
//!   outside is the stable `OutOfRange` code — no guessing, no clamping.

mod parse;
mod zone;

pub use parse::{parse_unix_value, parse_wall_clock_text, parse_zoned_timestamp};
use std::cmp::Ordering;
pub use zone::{
    instant_to_wall_parts, is_valid_time_zone_name, resolve_zone, validate_instant_parts,
    wall_clock_to_instant,
};

// ---------------------------------------------------------------------------
// Support-range constants
// ---------------------------------------------------------------------------

/// -100000-01-01T00:00:00.000Z (chrono-verified: -3217862419200000).
pub const MIN_SUPPORTED_EPOCH_MS: i64 = -3_217_862_419_200_000;
/// 100000-12-31T23:59:59.999Z inclusive (chrono-verified: 3093559603199999).
pub const MAX_SUPPORTED_EPOCH_MS: i64 = 3_093_559_603_199_999;

const DAY_MS: i64 = 86_400_000;
// ---------------------------------------------------------------------------
// Value types
// ---------------------------------------------------------------------------

/// Exact instant: floored epoch milliseconds + intra-millisecond nanoseconds
/// + optional source fraction digits (0–9) for lossless iso re-output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantParts {
    /// The instant floored to whole milliseconds (negative instants floor
    /// away from zero relative to truncation).
    pub epoch_ms: i64,
    /// Intra-millisecond nanosecond remainder, [0, 999_999].
    pub sub_second_nanos: u32,
    /// Source fraction-digit count (0–9); `None` means "derive minimal
    /// precise digits at format time" (no invented zeros).
    pub fraction_digits: Option<u8>,
}

/// Wall date components (no zone semantics, Gregorian, month 1–12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// Wall time components (no zone semantics; nanos are within-second).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallTime {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub nanos: u32,
    pub fraction_digits: Option<u8>,
}

/// Full wall date-time components (date + time flattened, like React's
/// `WallComponents extends WallDate, WallTime`).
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

/// The input side of [`parse_unix_value`]: a JSON number or its string form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnixValue<'a> {
    Number(f64),
    Text(&'a str),
}

/// Unix timestamp unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnixUnit {
    Seconds,
    Milliseconds,
}

// ---------------------------------------------------------------------------
// Stable error codes (React's string-literal unions)
// ---------------------------------------------------------------------------

/// Parse-side error codes for the three text/number parsers.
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

/// Format-side error codes (React `TemporalFormatError`, consumed by
/// timestampFormat's `formatTimestampOutput`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporalFormatError {
    InvalidInstant,
    InvalidTimeZone,
    InvalidLocale,
    OutOfRange,
}

impl TemporalParseError {
    /// React's kebab-case stable reason string.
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
    /// React's kebab-case stable reason string.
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
    /// React's kebab-case stable reason string.
    pub fn as_kebab(&self) -> &'static str {
        match self {
            TemporalFormatError::InvalidInstant => "invalid-instant",
            TemporalFormatError::InvalidTimeZone => "invalid-time-zone",
            TemporalFormatError::InvalidLocale => "invalid-locale",
            TemporalFormatError::OutOfRange => "out-of-range",
        }
    }
}

/// `parse_zoned_timestamp` / `parse_unix_value` result.
pub type InstantParseResult = Result<InstantParts, TemporalParseError>;

/// `parse_wall_clock_text` result: three zone-free shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallClockTextParse {
    Datetime(WallComponents),
    Date(WallDate),
    Time(WallTime),
    Err(TemporalParseError),
}

/// `wall_clock_to_instant` failure codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallToInstantError {
    DstAmbiguous,
    DstInvalid,
    InvalidTimeZone,
    InvalidComponents,
    OutOfRange,
}

pub type WallToInstantResult = Result<InstantParts, WallToInstantError>;

/// `instant_to_wall_parts` failure codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstantToWallError {
    InvalidTimeZone,
    InvalidInstant,
    OutOfRange,
    /// Defensive: the readback produced no usable components (unreachable
    /// for validated inputs; kept as the stable upper-layer fallback code).
    ReadbackFailed,
}

/// A successful `instant_to_wall_parts`: wall components plus the zone's
/// actual UTC offset at that instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantToWall {
    pub wall: WallComponents,
    /// Exact offset in seconds (historical sub-minute LMT included).
    pub offset_seconds: i64,
    /// `offset_seconds / 60` truncated toward zero (convenience field).
    pub offset_minutes: i64,
}

pub type InstantToWallResult = Result<InstantToWall, InstantToWallError>;

/// `validate_instant_parts` failure codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstantValidationError {
    InvalidInstant,
    OutOfRange,
}

// ---------------------------------------------------------------------------
// Basic arithmetic (React's private helpers)
// ---------------------------------------------------------------------------

/// Wall components read as UTC → epoch milliseconds. `None` = outside
/// chrono's representable range (React's `Date.UTC` NaN path).
fn epoch_ms_from_utc_parts(
    year: i32,
    month: u32, // 1–12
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

// ---------------------------------------------------------------------------
// Text helpers + ordering
// ---------------------------------------------------------------------------

/// Offset minutes → `±HH:MM` (zero renders `+00:00`, never `Z`). Non-integer
/// inputs truncate toward zero — documented, no rounding.
pub fn format_offset_minutes(offset_minutes: f64) -> String {
    let truncated = offset_minutes.trunc(); // -0.5 → -0.0, and -0.0 < 0 is false
    let sign = if truncated < 0.0 { '-' } else { '+' };
    let abs = truncated.abs() as i64;
    format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
}

/// Offset seconds → `±HH:MM`, or `±HH:MM:SS` for sub-minute historical
/// offsets (29143 → `+08:05:43`).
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

/// Strict total order over instants: `epoch_ms` first, then
/// `sub_second_nanos` (the decomposition is unique, so component comparison
/// is exact equality too). Fraction digits never participate.
pub fn compare_instants(a: &InstantParts, b: &InstantParts) -> Ordering {
    a.epoch_ms
        .cmp(&b.epoch_ms)
        .then(a.sub_second_nanos.cmp(&b.sub_second_nanos))
}
