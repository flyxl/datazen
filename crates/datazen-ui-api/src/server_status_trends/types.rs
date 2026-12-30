use std::collections::HashMap;

use serde_json::Value;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TrendKind {
        Rate => "rate",
        Gauge => "gauge",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrendSeriesDef {
    pub kind: TrendKind,
    pub counter: Option<&'static str>,
    pub field: Option<&'static str>,
}

// Counter changes are sampled as rates. A gauge is read directly by its own key.
const fn rate(key: &'static str, counter: &'static str) -> (&'static str, TrendSeriesDef) {
    (
        key,
        TrendSeriesDef {
            kind: TrendKind::Rate,
            counter: Some(counter),
            field: None,
        },
    )
}

const fn gauge(field: &'static str) -> (&'static str, TrendSeriesDef) {
    (
        field,
        TrendSeriesDef {
            kind: TrendKind::Gauge,
            counter: None,
            field: Some(field),
        },
    )
}

pub const TREND_SERIES: [(&str, TrendSeriesDef); 17] = [
    rate("qps", "questionsCounter"),
    rate("commits", "xactCommitCounter"),
    rate("rollbacks", "xactRollbackCounter"),
    rate("sessions", "newSessionsCounter"),
    rate("netIn", "bytesInCounter"),
    rate("netOut", "bytesOutCounter"),
    rate("blksRead", "blksReadCounter"),
    rate("blksHit", "blksHitCounter"),
    rate("tupFetched", "tupFetchedCounter"),
    rate("tupReturned", "tupReturnedCounter"),
    rate("tupInserted", "tupInsertedCounter"),
    rate("tupUpdated", "tupUpdatedCounter"),
    rate("tupDeleted", "tupDeletedCounter"),
    rate("tempBytes", "tempBytesCounter"),
    gauge("sessionTotal"),
    gauge("sessionActive"),
    gauge("sessionIdle"),
];

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CommandKey {
        Select => "select",
        Insert => "insert",
        Update => "update",
        Delete => "delete",
    }
}

pub const COMMAND_KEYS: [CommandKey; 4] = [
    CommandKey::Select,
    CommandKey::Insert,
    CommandKey::Update,
    CommandKey::Delete,
];

pub type StatusRecord = HashMap<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrendPoint {
    pub t: i64,
    pub v: f64,
}

pub type TrendSeries = Vec<TrendPoint>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrendTimeAxis {
    pub domain: (i64, i64),
    pub ticks: Vec<i64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TrendAxisOptions {
    pub min_window_ms: Option<i64>,
    pub max_window_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrendPrevSample {
    pub ts: i64,
    pub values: HashMap<String, Option<f64>>,
}

#[derive(Clone, Debug, Default)]
pub struct TrendUpdateInput {
    pub record: StatusRecord,
    pub now: i64,
    pub period_ms: Option<i64>,
    pub prev: TrendPrevSample,
    pub history: HashMap<String, TrendSeries>,
    pub statements: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrendUpdateResult {
    pub history: HashMap<String, TrendSeries>,
    pub prev: TrendPrevSample,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_shape_is_pinned() {
        assert_eq!(TREND_SERIES.len(), 17);
        assert_eq!(TREND_SERIES[0].0, "qps");
        assert_eq!(TREND_SERIES[0].1.kind, TrendKind::Rate);
        assert_eq!(TREND_SERIES[0].1.counter, Some("questionsCounter"));
        assert_eq!(TREND_SERIES[14].0, "sessionTotal");
        assert_eq!(TREND_SERIES[14].1.kind, TrendKind::Gauge);
        assert_eq!(TREND_SERIES[14].1.field, Some("sessionTotal"));
        assert_eq!(
            COMMAND_KEYS.map(|key| key.as_str()),
            ["select", "insert", "update", "delete"]
        );
        assert_eq!(TrendKind::Rate.as_str(), "rate");
        assert_eq!(TrendKind::Gauge.as_str(), "gauge");
    }
}
