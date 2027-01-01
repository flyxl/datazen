use std::collections::HashMap;

use serde_json::Value;

use super::time_axis::{
    align_timestamp, DEFAULT_REFRESH_PERIOD_MS, HISTORY_MAX, HISTORY_WINDOW_MS,
};
use super::types::{
    StatusRecord, TrendKind, TrendPoint, TrendPrevSample, TrendSeries, TrendUpdateInput,
    TrendUpdateResult, COMMAND_KEYS, TREND_SERIES,
};

const COUNTER_KEYS: [&str; 14] = [
    "questionsCounter",
    "xactCommitCounter",
    "xactRollbackCounter",
    "newSessionsCounter",
    "bytesInCounter",
    "bytesOutCounter",
    "blksReadCounter",
    "blksHitCounter",
    "tupFetchedCounter",
    "tupReturnedCounter",
    "tupInsertedCounter",
    "tupUpdatedCounter",
    "tupDeletedCounter",
    "tempBytesCounter",
];

pub fn number_from(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(number)) => number.as_f64().filter(|value| value.is_finite()),
        Some(Value::String(text)) if !text.trim().is_empty() => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite()),
        _ => None,
    }
}

fn append_point(series: Option<&TrendSeries>, now: i64, value: f64) -> TrendSeries {
    let mut next: TrendSeries = series
        .unwrap_or(&Vec::new())
        .iter()
        .copied()
        .filter(|point| point.t >= now - HISTORY_WINDOW_MS)
        .collect();
    next.push(TrendPoint { t: now, v: value });
    let excess = next.len().saturating_sub(HISTORY_MAX);
    next.into_iter().skip(excess).collect()
}

fn rate_for(
    counter_key: &str,
    record: &StatusRecord,
    prev: &TrendPrevSample,
    dt_sec: f64,
    uptime: Option<f64>,
) -> Option<f64> {
    let current = number_from(record.get(counter_key))?;
    if dt_sec > 0.0 {
        if let Some(previous) = prev.values.get(counter_key).copied().flatten() {
            let delta = current - previous;
            return Some(if delta < 0.0 { 0.0 } else { delta / dt_sec });
        }
    }
    if let Some(uptime) = uptime {
        if uptime > 0.0 {
            return Some(current / uptime);
        }
    }
    None
}

fn command_rate(
    current: f64,
    previous: Option<f64>,
    dt_sec: f64,
    uptime: Option<f64>,
) -> Option<f64> {
    if dt_sec > 0.0 {
        if let Some(previous) = previous {
            let delta = current - previous;
            return Some(if delta < 0.0 { 0.0 } else { delta / dt_sec });
        }
    }
    if let Some(uptime) = uptime {
        if uptime > 0.0 {
            return Some(current / uptime);
        }
    }
    None
}

pub fn update_trend_history(input: &TrendUpdateInput) -> TrendUpdateResult {
    let period_ms = input.period_ms.unwrap_or(DEFAULT_REFRESH_PERIOD_MS);
    let now = align_timestamp(input.now, period_ms);
    let dt_sec = if input.prev.ts > 0 {
        (now - input.prev.ts) as f64 / 1_000.0
    } else {
        0.0
    };
    let uptime = number_from(input.record.get("uptimeSeconds"));

    let mut history = HashMap::new();
    for (key, series) in &input.history {
        let kept: TrendSeries = series
            .iter()
            .copied()
            .filter(|point| point.t >= now - HISTORY_WINDOW_MS)
            .collect();
        let excess = kept.len().saturating_sub(HISTORY_MAX);
        let trimmed: TrendSeries = kept.into_iter().skip(excess).collect();
        if !trimmed.is_empty() {
            history.insert(key.clone(), trimmed);
        }
    }

    let mut prev_values = input.prev.values.clone();

    for (series_key, definition) in TREND_SERIES.iter() {
        if definition.kind != TrendKind::Rate {
            continue;
        }
        let counter = match definition.counter {
            Some(counter) => counter,
            None => continue,
        };
        if let Some(rate) = rate_for(counter, &input.record, &input.prev, dt_sec, uptime) {
            history.insert(
                (*series_key).to_owned(),
                append_point(history.get(*series_key), now, rate),
            );
        }
    }

    for (series_key, definition) in TREND_SERIES.iter() {
        if definition.kind != TrendKind::Gauge {
            continue;
        }
        let field = match definition.field {
            Some(field) => field,
            None => continue,
        };
        if let Some(value) = number_from(input.record.get(field)) {
            if value >= 0.0 {
                history.insert(
                    (*series_key).to_owned(),
                    append_point(history.get(*series_key), now, value),
                );
            }
        }
    }

    if let Some(Value::Object(statements)) = input.statements.as_ref() {
        for command in COMMAND_KEYS.iter() {
            let key = command.as_str();
            let current = match number_from(statements.get(key)) {
                Some(value) => value,
                None => continue,
            };
            let prev_key = format!("__stmt_{key}");
            let previous = input.prev.values.get(&prev_key).copied().flatten();
            if let Some(rate) = command_rate(current, previous, dt_sec, uptime) {
                let series_key = format!("cmd_{key}");
                history.insert(
                    series_key.clone(),
                    append_point(history.get(&series_key), now, rate),
                );
            }
            prev_values.insert(prev_key, Some(current));
        }
    }

    for key in COUNTER_KEYS.iter() {
        prev_values.insert((*key).to_owned(), number_from(input.record.get(*key)));
    }

    TrendUpdateResult {
        history,
        prev: TrendPrevSample {
            ts: now,
            values: prev_values,
        },
    }
}

#[cfg(test)]
mod tests;
