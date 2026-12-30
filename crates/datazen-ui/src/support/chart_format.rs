//! Number and axis formatting, ported from
//! `packages/frontend/src/lib/chart/format.ts`.
//!
//! ## Deviations
//!
//! * **`toLocaleString` is en-US, not the process locale.** React calls
//!   `toLocaleString()` with no locale. This port groups with `,` and a
//!   `.` decimal. Integers (including values past `2^53`, and `-0`) take
//!   the integer path. Other numbers are rounded half-away-from-zero on
//!   the shortest round-trip decimal to at most 2 fraction digits, which
//!   is what en-US `Intl` does for `1.005` → `1.01` (not `Number#toFixed`,
//!   which yields `1.00` for that input).
//! * **`formatCompact` / `formatPercent` use `Number#toFixed`.** The exact
//!   binary value is rounded to the requested fraction digits, ties away
//!   from zero — not `(x * 10^digits).round()`, which turns `9.95` into
//!   `10.0`. `|x| >= 1e21` follows `String(x)` (`1e+21`). That matches V8
//!   for `9.9`, `8.9`, `10.0K`, `1.3`, `0.13`, and `-25.6%`. Non-finite
//!   inputs still use the `formatNumber` words above.
//! * **Non-finite numbers.** `NaN` → `NaN`, `Infinity` → `∞`,
//!   `-Infinity` → `-∞` (en-US `toLocaleString`).
//! * **`formatEpochMs` uses the process local zone**, same as
//!   `Date#getHours`. The clock string is `HH:mm:ss`.
//! * **Axis truncation counts Unicode scalars, not UTF-16 code units.**
//!   An ASCII string past 20 characters keeps 18 and an ellipsis `…`.
//!   A string whose JS `.length` and scalar count disagree (emoji) can
//!   truncate at a different point.

use chrono::{Local, TimeZone};

use super::chart_field_inference::ChartValue;

/// `Date.UTC(2000, 0, 1)`.
pub const EPOCH_MS_MIN: f64 = 946_684_800_000.0;
/// `Date.UTC(2100, 0, 1)`.
pub const EPOCH_MS_MAX: f64 = 4_102_444_800_000.0;

/// `formatNumber`.
pub fn format_number(value: Option<f64>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "∞".to_owned()
        } else {
            "-∞".to_owned()
        };
    }
    let abs = value.abs();
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if abs.fract() == 0.0 {
        return format!("{sign}{}", group_thousands(&abs.to_string()));
    }
    // Intl rounds the shortest decimal, so 1.005 must become 1.01.
    // A non-integral f64 is below 2^52. Its hundredths fit in u64.
    let decimal = abs.to_string();
    let fraction = decimal.split_once('.').map_or("", |(_, text)| text);
    let millis = fraction
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .fold(0_u64, |acc, ch| acc * 10 + u64::from(ch - b'0'));
    let cents = abs.trunc() as u64 * 100 + (millis + 5) / 10;
    let whole = group_thousands(&(cents / 100).to_string());
    let fraction = cents % 100;
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let digits = format!("{fraction:02}");
    format!("{sign}{whole}.{}", digits.trim_end_matches('0'))
}

/// `formatCompact`.
pub fn format_compact(value: Option<f64>) -> String {
    value.map(|n| compact_with(n, to_fixed)).unwrap_or_default()
}

/// Unit thresholds are shared. Callers provide the rounding rule for their labels.
pub(crate) fn compact_with(value: f64, fixed: fn(f64, usize) -> String) -> String {
    let abs = value.abs();
    for (limit, divisor, unit) in [(1e9, 1e9, "B"), (1e6, 1e6, "M"), (1e4, 1e3, "K")] {
        if abs >= limit {
            return format!("{}{unit}", fixed(value / divisor, 1));
        }
    }
    if value.fract() == 0.0 {
        return (value as i32).to_string();
    }
    let digits = if abs >= 100.0 {
        0
    } else if abs >= 1.0 {
        1
    } else {
        2
    };
    fixed(value, digits)
}

/// `formatPercent`. `value` is a ratio: `0.5` → `50.0%`.
pub fn format_percent(value: Option<f64>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    format!("{}%", to_fixed(value * 100.0, 1))
}

/// `isEpochMs`: inclusive `[2000-01-01, 2100-01-01]` UTC.
pub fn is_epoch_ms(value: f64) -> bool {
    value >= EPOCH_MS_MIN && value <= EPOCH_MS_MAX
}

/// `formatEpochMs`: local `HH:mm:ss`.
pub fn format_epoch_ms(ts: f64) -> String {
    let millis = ts.trunc() as i64;
    match Local.timestamp_millis_opt(millis).single() {
        Some(dt) => dt.format("%H:%M:%S").to_string(),
        None => String::new(),
    }
}

/// `formatAxisTick`.
pub fn format_axis_tick(value: &ChartValue) -> String {
    match value {
        ChartValue::Null => String::new(),
        ChartValue::Number(number) => {
            if is_epoch_ms(*number) {
                format_epoch_ms(*number)
            } else {
                format_number(Some(*number))
            }
        }
        other => axis_label(&super::chart_field_inference::js_string(other)),
    }
}

pub(crate) fn axis_label(label: &str) -> String {
    if label.chars().nth(20).is_some() {
        let prefix: String = label.chars().take(18).collect();
        format!("{prefix}…")
    } else {
        label.to_owned()
    }
}

fn group_thousands(digits: &str) -> String {
    let mut out = String::new();
    for (index, ch) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// `Number#toFixed`. The exact value is rounded to `digits` fraction
/// digits, ties away from zero. `|x| >= 1e21` is `String(x)` (exponential,
/// exponent signed with `+`). Non-finite values share [`format_number`]'s
/// words (`∞`, not `Infinity`).
fn to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return format_number(Some(value));
    }
    let negative = value.is_sign_negative() && value != 0.0;
    let abs = value.abs();
    if abs >= 1e21 {
        let text = super::chart_field_inference::js_number_text(abs);
        return if negative { format!("-{text}") } else { text };
    }
    // JS toFixed rounds the exact binary value, including halfway cases.
    // We request at most two digits and handle values >= 1e21 above.
    // A scaled 53-bit significand and the rounded result both fit in u128.
    debug_assert!(digits <= 2);
    let scale = 10_u128.pow(digits as u32);
    let bits = abs.to_bits();
    let biased = (bits >> 52) as i32;
    let fraction = bits & ((1_u64 << 52) - 1);
    let significand = if biased == 0 {
        fraction
    } else {
        fraction | (1_u64 << 52)
    };
    let scaled = u128::from(significand) * scale;
    let exponent = biased.max(1) - 1023 - 52;
    let rounded = if exponent >= 0 {
        scaled << exponent
    } else if exponent <= -128 {
        0
    } else {
        let halfway = 1_u128 << (-exponent - 1);
        (scaled + halfway) >> -exponent
    };
    let sign = if negative { "-" } else { "" };
    if digits == 0 {
        return format!("{sign}{rounded}");
    }
    format!("{sign}{}.{:0digits$}", rounded / scale, rounded % scale)
}
