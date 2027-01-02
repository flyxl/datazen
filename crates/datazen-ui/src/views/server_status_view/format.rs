
use crate::i18n::t;

use super::{StatusValue, TrendPointVm};

pub const AUTO_REFRESH_OPTIONS: [(u64, &str); 4] = [
    (0, "serverStatus.refreshOff"),
    (5000, "serverStatus.refresh5s"),
    (10000, "serverStatus.refresh10s"),
    (30000, "serverStatus.refresh30s"),
];

pub fn metric_label_key(key: &str) -> Option<&'static str> {
    match key {
        "version" => Some("serverStatus.version"),
        "database" => Some("serverStatus.database"),
        "uptimeSeconds" => Some("serverStatus.uptime"),
        "connections" => Some("serverStatus.connections"),
        "maxConnections" => Some("serverStatus.maxConnections"),
        "activeQueries" => Some("serverStatus.activeQueries"),
        "databaseSize" => Some("serverStatus.databaseSize"),
        "qps" => Some("common.queriesPerSec"),
        "slowQueries" => Some("serverStatus.slowQueries"),
        "networkIn" => Some("serverStatus.networkIn"),
        "networkOut" => Some("serverStatus.networkOut"),
        "deadlocks" => Some("serverStatus.deadlocks"),
        "tempFiles" => Some("serverStatus.tempFiles"),
        "tempBytes" => Some("serverStatus.tempBytes"),
        "walBytes" => Some("serverStatus.walRate"),
        "cacheHitRatio" => Some("serverStatus.cacheHitRatio"),
        "innodbHitRatio" => Some("serverStatus.innodbHitRatio"),
        "txsPerSec" => Some("common.queriesPerSec"),
        _ => None,
    }
}

pub fn label_for_key(key: &str) -> String {
    metric_label_key(key).map(t).unwrap_or(key).to_owned()
}

pub fn number_from(value: &StatusValue) -> Option<f64> {
    match value {
        StatusValue::Num(n) => Some(*n),
        StatusValue::Str(s) if !s.trim().is_empty() => {
            let parsed = s.trim().parse::<f64>().ok()?;
            parsed.is_finite().then_some(parsed)
        }
        _ => None,
    }
}

pub fn format_uptime(seconds: f64) -> String {
    let total = seconds.max(0.0) as i64;
    let days = total / 86400;
    let hours = (total % 86400) / 3600;
    let minutes = (total % 3600) / 60;
    if days > 0 {
        t("serverStatus.uptimeFormatDays")
            .replace("{days}", &days.to_string())
            .replace("{hours}", &hours.to_string())
            .replace("{minutes}", &minutes.to_string())
    } else {
        t("serverStatus.uptimeFormat")
            .replace("{hours}", &hours.to_string())
            .replace("{minutes}", &minutes.to_string())
            .replace("{seconds}", &seconds.to_string())
    }
}

pub fn format_value(key: &str, value: &StatusValue) -> String {
    if value.is_absent() {
        return "—".to_owned();
    }
    if key == "uptimeSeconds" {
        if let StatusValue::Num(seconds) = value {
            return format_uptime(*seconds);
        }
    }
    value.display()
}

pub fn format_clock(ts: i64) -> String {
    crate::support::chart_format::format_epoch_ms(ts as f64)
}

pub fn latest_series_value(series: Option<&[TrendPointVm]>) -> Option<f64> {
    series.and_then(|points| points.last()).map(|point| point.v)
}

pub fn format_rate(value: f64) -> String {
    if value < 10.0 {
        format!("{value:.2}")
    } else if value < 1000.0 {
        format!("{value:.1}")
    } else if value < 1_000_000.0 {
        format!("{:.1}K", value / 1000.0)
    } else {
        format!("{:.1}M", value / 1_000_000.0)
    }
}

pub fn card_rate_from_history(
    history: &std::collections::BTreeMap<String, Vec<TrendPointVm>>,
    chart_key: &str,
    fallback: &StatusValue,
) -> String {
    if let Some(rate) = latest_series_value(history.get(chart_key).map(Vec::as_slice)) {
        return format_rate(rate);
    }
    if fallback.is_absent() {
        "—".to_owned()
    } else {
        fallback.display()
    }
}

pub fn format_bytes(value: f64) -> String {
    if value < 1024.0 {
        format!("{value:.1} B")
    } else if value < 1024.0 * 1024.0 {
        format!("{:.1} KB", value / 1024.0)
    } else if value < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", value / 1024.0 / 1024.0)
    } else {
        format!("{:.1} GB", value / 1024.0 / 1024.0 / 1024.0)
    }
}

pub fn format_byte_rate(value: f64) -> String {
    format!("{}/s", format_bytes(value))
}

pub fn is_internal_detail_key(key: &str) -> bool {
    matches!(
        key,
        "questionsCounter"
            | "newSessionsCounter"
            | "bytesInCounter"
            | "bytesOutCounter"
            | "xactCommitCounter"
            | "xactRollbackCounter"
            | "blksReadCounter"
            | "blksHitCounter"
            | "tupFetchedCounter"
            | "tupReturnedCounter"
            | "tupInsertedCounter"
            | "tupUpdatedCounter"
            | "tupDeletedCounter"
            | "tempBytesCounter"
            | "walBytes"
            | "tempBytes"
            | "sessionTotal"
            | "sessionActive"
            | "sessionIdle"
            | "statementCounters"
            | "statusVariables"
    )
}

pub const DETAIL_ORDER: [&str; 16] = [
    "version",
    "database",
    "uptimeSeconds",
    "connections",
    "maxConnections",
    "activeQueries",
    "databaseSize",
    "qps",
    "txsPerSec",
    "slowQueries",
    "networkIn",
    "networkOut",
    "cacheHitRatio",
    "innodbHitRatio",
    "deadlocks",
    "tempFiles",
];

pub fn detail_keys(status: &std::collections::BTreeMap<String, StatusValue>) -> Vec<String> {
    let mut keys: Vec<String> = DETAIL_ORDER
        .iter()
        .filter(|key| status.contains_key(**key) && !is_internal_detail_key(key))
        .map(|key| (*key).to_owned())
        .collect();
    let mut rest: Vec<String> = status
        .keys()
        .filter(|key| !DETAIL_ORDER.contains(&key.as_str()) && !is_internal_detail_key(key))
        .cloned()
        .collect();
    rest.sort();
    keys.extend(rest);
    keys
}
