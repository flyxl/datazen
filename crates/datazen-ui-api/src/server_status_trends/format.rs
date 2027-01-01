use std::collections::HashMap;

use serde_json::Value;

use super::types::TrendSeries;

pub fn format_rate(value: f64) -> String {
    if value < 10.0 {
        format!("{value:.2}")
    } else if value < 1_000.0 {
        format!("{value:.1}")
    } else if value < 1_000_000.0 {
        format!("{:.1}K", value / 1_000.0)
    } else {
        format!("{:.1}M", value / 1_000_000.0)
    }
}

pub fn format_bytes(value: f64) -> String {
    if value < 1_024.0 {
        format!("{value:.1} B")
    } else if value < 1_024.0 * 1_024.0 {
        format!("{:.1} KB", value / 1_024.0)
    } else if value < 1_024.0 * 1_024.0 * 1_024.0 {
        format!("{:.1} MB", value / 1_024.0 / 1_024.0)
    } else {
        format!("{:.1} GB", value / 1_024.0 / 1_024.0 / 1_024.0)
    }
}

pub fn format_byte_rate(value: f64) -> String {
    format!("{}/s", format_bytes(value))
}

pub fn latest_series_value(series: Option<&TrendSeries>) -> Option<f64> {
    series.and_then(|points| points.last()).map(|point| point.v)
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(_) | Value::Object(_) => "[object Object]".to_owned(),
    }
}

pub fn card_rate_from_history(
    history: &HashMap<String, TrendSeries>,
    chart_key: &str,
    fallback: Option<&Value>,
) -> String {
    if let Some(value) = latest_series_value(history.get(chart_key)) {
        return format_rate(value);
    }
    match fallback {
        None => "—".to_owned(),
        Some(Value::Null) => "—".to_owned(),
        Some(Value::String(text)) if text.is_empty() => "—".to_owned(),
        Some(value) => js_string(value),
    }
}

#[cfg(test)]
mod tests;
