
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


pub struct ColumnStatsRequest<'a> {
    pub table: ColumnStatsTable<'a>,
    pub db_session_id: &'a str,
    pub database: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnStatsStream {
    pub sql: String,
    pub include_avg: bool,
    pub db_session_id: String,
    pub database: String,
    pub schema: Option<String>,
    pub record_history: bool,
    pub apply_result_limit: bool,
}

#[derive(Default)]
pub struct ColumnStatsHook {
    state: ColumnStatsState,
    revision: u64,
    include_avg: bool,
    resolved: bool,
}

impl ColumnStatsHook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &ColumnStatsState {
        &self.state
    }

    pub fn open(
        &mut self,
        request: &ColumnStatsRequest<'_>,
        column: &str,
        column_type: Option<&str>,
    ) -> ColumnStatsStream {
        let include_avg = is_averagable_type(column_type);
        let sql = build_column_stats_sql(&request.table, column, include_avg);
        self.begin(column);
        self.include_avg = include_avg;
        ColumnStatsStream {
            sql,
            include_avg,
            db_session_id: request.db_session_id.to_owned(),
            database: request.database.to_owned(),
            schema: request.table.schema.map(str::to_owned),
            record_history: false,
            apply_result_limit: false,
        }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn begin(&mut self, column: &str) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.resolved = false;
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
        match result {
            Ok(stats) => {
                self.include_avg = stats.include_avg;
                self.on_rows(revision, &[stats.row]);
            }
            Err(error) => self.on_stream_error(revision, &error),
        }
    }

    pub fn on_rows(&mut self, revision: u64, rows: &[Vec<serde_json::Value>]) {
        if revision != self.revision {
            return;
        }
        let Some(first_row) = rows.first() else {
            return;
        };
        self.state = ColumnStatsState {
            status: ColumnStatsStatus::Ready,
            stats: Some(parse_column_stats_row(Some(first_row), self.include_avg)),
            error: None,
            column: self.state.column.clone(),
        };
        self.resolved = true;
    }

    pub fn on_stream_done(&mut self, revision: u64) {
        if revision != self.revision {
            return;
        }
        if self.resolved {
            return;
        }
        self.state = ColumnStatsState {
            status: ColumnStatsStatus::Error,
            column: self.state.column.clone(),
            stats: None,
            error: Some("empty aggregate result".to_owned()),
        };
    }

    pub fn on_stream_error(&mut self, revision: u64, message: &str) {
        if revision != self.revision {
            return;
        }
        self.state = ColumnStatsState {
            status: ColumnStatsStatus::Error,
            column: self.state.column.clone(),
            stats: None,
            error: Some(message.to_owned()),
        };
    }

    pub fn dismiss(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.resolved = false;
        self.state = ColumnStatsState::default();
    }
}
