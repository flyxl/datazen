use crate::components::data_table::column_stats_dialog::{
    ColumnStats, ColumnStatsState, ColumnStatsStatus, StatsValue,
};

pub use datazen_ui_api::native_column_stats::{
    build_column_stats_sql, is_averagable_type, ColumnStatsTable, AVERAGABLE_TYPES,
};

fn to_count(value: Option<&serde_json::Value>) -> Option<i64> {
    match value {
        Some(serde_json::Value::Number(number)) => {
            if let Some(count) = number.as_i64() {
                return Some(count);
            }
            let parsed = number.as_f64()?;
            if parsed.is_finite() {
                Some(parsed as i64)
            } else {
                None
            }
        }
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }
            trimmed.parse::<i64>().ok().or_else(|| {
                trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(|n| n as i64)
            })
        }
        _ => None,
    }
}

fn to_stats_value(value: Option<&serde_json::Value>) -> StatsValue {
    match value {
        None | Some(serde_json::Value::Null) => StatsValue::Null,
        Some(serde_json::Value::String(text)) => StatsValue::Text(text.clone()),
        Some(serde_json::Value::Number(number)) => {
            StatsValue::Number(number.as_f64().unwrap_or(f64::NAN))
        }
        Some(serde_json::Value::Bool(flag)) => StatsValue::Bool(*flag),
        Some(other @ (serde_json::Value::Object(_) | serde_json::Value::Array(_))) => {
            StatsValue::Text(other.to_string())
        }
    }
}

pub fn parse_column_stats_row(row: Option<&[serde_json::Value]>, include_avg: bool) -> ColumnStats {
    let cells = row.unwrap_or_default();
    let row_count = to_count(cells.first());
    let non_null_count = to_count(cells.get(1));
    ColumnStats {
        row_count,
        non_null_count,
        null_count: match (row_count, non_null_count) {
            (Some(rows), Some(non_null)) => Some((rows - non_null).max(0)),
            _ => None,
        },
        distinct_count: to_count(cells.get(2)),
        min: to_stats_value(cells.get(3)),
        max: to_stats_value(cells.get(4)),
        avg: if include_avg {
            to_stats_value(cells.get(5))
        } else {
            StatsValue::Null
        },
        supports_avg: include_avg,
    }
}

#[derive(Default)]
pub struct ColumnStatsHook {
    state: ColumnStatsState,
    revision: u64,
}

impl ColumnStatsHook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &ColumnStatsState {
        &self.state
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn begin(&mut self, column: &str) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.state = ColumnStatsState {
            status: ColumnStatsStatus::Loading,
            column: Some(column.to_owned()),
            stats: None,
            error: None,
        };
        self.revision
    }

    pub(crate) fn finish_native(
        &mut self,
        revision: u64,
        result: Result<datazen_ui_api::native_column_stats::NativeColumnStats, String>,
    ) {
        if revision != self.revision {
            return;
        }
        let (status, stats, error) = match result {
            Ok(delivery) => (
                ColumnStatsStatus::Ready,
                Some(parse_column_stats_row(
                    Some(&delivery.row),
                    delivery.include_avg,
                )),
                None,
            ),
            Err(message) => (ColumnStatsStatus::Error, None, Some(message)),
        };
        self.state = ColumnStatsState {
            status,
            stats,
            error,
            column: self.state.column.clone(),
        };
    }

    pub fn dismiss(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.state = ColumnStatsState::default();
    }
}

#[cfg(test)]
mod native_delivery_tests {
    use super::*;
    use datazen_ui_api::native_column_stats::NativeColumnStats;
    use serde_json::json;

    fn numeric() -> NativeColumnStats {
        NativeColumnStats {
            row: vec![
                json!(1_000_000),
                json!(999_994),
                json!(7),
                json!("a"),
                json!("z"),
                json!(19.5),
            ],
            include_avg: true,
        }
    }

    fn text() -> NativeColumnStats {
        NativeColumnStats {
            row: vec![json!(5), json!(4), json!(2), json!("x"), json!("z")],
            include_avg: false,
        }
    }

    #[test]
    fn native_delivery_reports_loading_and_ready_aggregate() {
        let mut hook = ColumnStatsHook::new();
        assert_eq!(hook.state().status, ColumnStatsStatus::Idle);
        let revision = hook.begin("price");
        assert_eq!(hook.state().status, ColumnStatsStatus::Loading);
        assert_eq!(hook.state().column.as_deref(), Some("price"));
        hook.finish_native(revision, Ok(numeric()));
        assert_eq!(hook.state().status, ColumnStatsStatus::Ready);
        let stats = hook
            .state()
            .stats
            .as_ref()
            .expect("the actual delivered aggregates");
        assert_eq!(stats.row_count, Some(1_000_000));
        assert_eq!(stats.non_null_count, Some(999_994));
        assert_eq!(stats.null_count, Some(6));
        assert_eq!(stats.distinct_count, Some(7));
        assert_eq!(stats.avg, StatsValue::Number(19.5));
        assert!(stats.supports_avg);
    }

    #[test]
    fn native_text_delivery_omits_avg() {
        let mut hook = ColumnStatsHook::new();
        let revision = hook.begin("note");
        hook.finish_native(revision, Ok(text()));
        let stats = hook.state().stats.as_ref().unwrap();
        assert!(!stats.supports_avg);
        assert_eq!(stats.avg, StatsValue::Null);
        assert_eq!(stats.row_count, Some(5));
        assert_eq!(stats.null_count, Some(1));
        assert_eq!(stats.min, StatsValue::Text("x".into()));
        assert_eq!(stats.max, StatsValue::Text("z".into()));
    }

    #[test]
    fn a_rejected_native_delivery_reports_the_error() {
        let mut hook = ColumnStatsHook::new();
        let revision = hook.begin("note");
        hook.finish_native(revision, Err("avg(text) does not exist".into()));
        assert_eq!(hook.state().status, ColumnStatsStatus::Error);
        assert_eq!(
            hook.state().error.as_deref(),
            Some("avg(text) does not exist")
        );
        assert_eq!(hook.state().column.as_deref(), Some("note"));
        assert!(hook.state().stats.is_none());
    }

    #[test]
    fn a_superseded_native_delivery_lands_nowhere() {
        let mut hook = ColumnStatsHook::new();
        let first = hook.begin("price");
        let second = hook.begin("note");
        assert_ne!(first, second);
        hook.finish_native(first, Ok(numeric()));
        assert_eq!(hook.state().status, ColumnStatsStatus::Loading);
        assert_eq!(hook.state().column.as_deref(), Some("note"));
        hook.finish_native(second, Ok(text()));
        let expected = hook.state().clone();
        hook.finish_native(first, Ok(numeric()));
        hook.finish_native(first, Err("late error".into()));
        assert_eq!(hook.state(), &expected);
        assert_eq!(hook.state().status, ColumnStatsStatus::Ready);
    }

    #[test]
    fn dismiss_forgets_and_late_native_deliveries_reopen_nothing() {
        let mut hook = ColumnStatsHook::new();
        let revision = hook.begin("price");
        hook.dismiss();
        assert_eq!(hook.state().status, ColumnStatsStatus::Idle);
        assert!(hook.state().column.is_none());
        hook.finish_native(revision, Ok(numeric()));
        hook.finish_native(revision, Err("late error".into()));
        assert_eq!(hook.state(), &ColumnStatsState::default());
    }

    #[test]
    fn missing_native_aggregate_is_an_error_not_a_zero_row_count() {
        let mut hook = ColumnStatsHook::new();
        let failed = hook.begin("price");
        assert_eq!(hook.state().status, ColumnStatsStatus::Loading);
        hook.finish_native(failed, Err("The column stats query failed.".into()));
        assert_eq!(hook.state().status, ColumnStatsStatus::Error);
        assert!(hook.state().stats.is_none());
        let empty_table = hook.begin("price");
        hook.finish_native(
            empty_table,
            Ok(NativeColumnStats {
                row: vec![
                    json!(0),
                    json!(0),
                    json!(0),
                    json!(null),
                    json!(null),
                    json!(null),
                ],
                include_avg: true,
            }),
        );
        let stats = hook.state().stats.as_ref().unwrap();
        assert_eq!(stats.row_count, Some(0));
        assert_eq!(stats.non_null_count, Some(0));
        assert_eq!(stats.null_count, Some(0));
        assert_eq!(stats.distinct_count, Some(0));
        assert_eq!(stats.min, StatsValue::Null);
        assert_eq!(stats.max, StatsValue::Null);
        assert_eq!(stats.avg, StatsValue::Null);
    }
}
