
use chrono::{Local, TimeZone};

use super::chart_field_inference::ChartValue;

pub const EPOCH_MS_MIN: f64 = 946_684_800_000.0;
pub const EPOCH_MS_MAX: f64 = 4_102_444_800_000.0;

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

pub fn format_compact(value: Option<f64>) -> String {
    value.map(|n| compact_with(n, to_fixed)).unwrap_or_default()
}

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

pub fn format_percent(value: Option<f64>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    format!("{}%", to_fixed(value * 100.0, 1))
}

pub fn is_epoch_ms(value: f64) -> bool {
    value >= EPOCH_MS_MIN && value <= EPOCH_MS_MAX
}

pub fn format_epoch_ms(ts: f64) -> String {
    let millis = ts.trunc() as i64;
    match Local.timestamp_millis_opt(millis).single() {
        Some(dt) => dt.format("%H:%M:%S").to_string(),
        None => String::new(),
    }
}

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
