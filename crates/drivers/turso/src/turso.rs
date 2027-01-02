//! Turso / libSQL driver — sqld HTTP `/v2/pipeline` interface.

use async_trait::async_trait;
use datazen_driver_api::*;
use datazen_driver_http_support::{
    http_error,
    sqlite_http::{table_info, SqliteHttpDriver, SqliteHttpProtocol},
    status_error,
};

pub struct TursoProtocol;
pub type TursoDriver = SqliteHttpDriver<TursoProtocol>;

impl TursoProtocol {
    async fn pipeline(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> Result<serde_json::Value, DriverError> {
        let resp = client
            .post(format!("{base}/v2/pipeline"))
            .json(&serde_json::json!({
                "requests": [{ "type": "execute", "stmt": { "sql": sql } }]
            }))
            .send()
            .await
            .map_err(|e| http_error("Turso pipeline request failed", e))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| http_error("Turso read response failed", e))?;
        if !status.is_success() {
            return Err(status_error("Turso query failed", status, &text));
        }
        serde_json::from_str(&text)
            .map_err(|e| DriverError::QueryFailed(format!("Turso JSON parse failed: {e}")))
    }
}

fn turso_cell(v: &serde_json::Value) -> Option<Value> {
    match v {
        serde_json::Value::Null => Some(Value::Null),
        serde_json::Value::String(s) => Some(Value::String(s.clone())),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(Value::Integer(i))
            } else {
                n.as_f64().map(Value::Float)
            }
        }
        serde_json::Value::Bool(b) => Some(Value::Bool(*b)),
        other => Some(Value::Json(other.clone())),
    }
}

fn turso_str(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Null => None,
        other => Some(other.to_string()),
    }
}

fn turso_int(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

#[async_trait]
impl SqliteHttpProtocol for TursoProtocol {
    const DRIVER_ID: &'static str = "turso";

    async fn query_json(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> Result<serde_json::Value, DriverError> {
        Self::pipeline(client, base, sql).await
    }

    fn server_version(_: &serde_json::Value) -> String {
        "libSQL".to_string()
    }

    fn result_from_json(v: &serde_json::Value) -> QueryResult {
        let first = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("response"))
            .and_then(|r| r.get("result"));
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        if let Some(result) = first {
            if let Some(cols) = result.get("cols").and_then(|c| c.as_array()) {
                columns = cols
                    .iter()
                    .filter_map(|c| {
                        Some(ColumnInfo {
                            name: c.get("name")?.as_str()?.to_string(),
                            data_type: c
                                .get("decltype")
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .to_string(),
                            nullable: true,
                        })
                    })
                    .collect();
            }
            if let Some(rows_arr) = result.get("rows").and_then(|r| r.as_array()) {
                rows = rows_arr
                    .iter()
                    .map(|row| {
                        row.as_array()
                            .map(|arr| arr.iter().map(turso_cell).collect())
                            .unwrap_or_default()
                    })
                    .collect();
            }
        }
        QueryResult {
            columns,
            rows,
            rows_affected: None,
            execution_time_ms: 0,
        }
    }

    fn list_tables_from_json(v: &serde_json::Value) -> Vec<TableInfo> {
        let result = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("response"))
            .and_then(|r| r.get("result"));
        let mut tables = Vec::new();
        if let Some(r) = result {
            if let Some(rows) = r.get("rows").and_then(|v2| v2.as_array()) {
                for row in rows {
                    if let Some(name) = row.as_array().and_then(|a| a.first()).and_then(turso_str) {
                        tables.push(table_info(name));
                    }
                }
            }
        }
        tables
    }

    fn schema_columns_from_json(v: &serde_json::Value) -> Vec<ColumnSchema> {
        let result = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("response"))
            .and_then(|r| r.get("result"));
        let mut columns = Vec::new();
        if let Some(r) = result {
            if let Some(rows) = r.get("rows").and_then(|v2| v2.as_array()) {
                for row in rows {
                    let Some(arr) = row.as_array() else {
                        continue;
                    };
                    if arr.len() < 6 {
                        continue;
                    }
                    columns.push(ColumnSchema {
                        name: turso_str(&arr[1]).unwrap_or_default(),
                        data_type: turso_str(&arr[2]).unwrap_or_default(),
                        nullable: turso_int(&arr[3]).map(|v| v == 0).unwrap_or(true),
                        default_value: turso_str(&arr[4]),
                        comment: None,
                        is_primary_key: turso_int(&arr[5]).unwrap_or(0) > 0,
                        is_auto_increment: false,
                    });
                }
            }
        }
        columns
    }

    async fn execute_statement(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> Result<u64, DriverError> {
        let v = Self::pipeline(client, base, sql).await?;
        let first = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("response"))
            .and_then(|r| r.get("result"));
        Ok(first
            .and_then(|r| r.get("rows_written"))
            .and_then(|n| n.as_u64())
            .unwrap_or(0))
    }

    fn cancel_refusal() -> &'static str {
        "Turso has no per-execution cancellation; the legacy session-wide cancel does nothing"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn truncate_uses_delete_with_quoted_identifiers() {
        let driver = TursoDriver::new();
        assert_eq!(
            driver.truncate_table_sql("public", "orders"),
            "DELETE FROM \"public\".\"orders\""
        );
        assert_eq!(
            driver.truncate_table_sql("tenant.name", "a\"b"),
            "DELETE FROM \"tenant.name\".\"a\"\"b\""
        );
    }

    #[test]
    fn result_from_json_then_stream_decoded_rows_honors_limit() {
        let v = serde_json::json!({
            "results": [{
                "response": {
                    "result": {
                        "cols": [{"name": "id", "decltype": "INTEGER"}],
                        "rows": [[1], [2], [3]]
                    }
                }
            }]
        });
        let mut result = TursoProtocol::result_from_json(&v);
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_cb = Arc::clone(&events);
        let cb: QueryStreamCallback = Arc::new(move |ev| {
            events_cb.lock().unwrap().push(ev);
        });
        stream_decoded_rows(
            &cb,
            0,
            "SELECT 1".into(),
            result.columns,
            std::mem::take(&mut result.rows),
            Some(2),
            1,
            None,
        );
        let events = events.lock().unwrap();
        let rows: usize = events
            .iter()
            .filter_map(|e| match e {
                QueryStreamEvent::Rows { rows, .. } => Some(rows.len()),
                _ => None,
            })
            .sum();
        assert_eq!(rows, 2);
    }

    #[test]
    fn metadata_reads_reject_a_schema_argument() {
        let driver = TursoDriver::new();
        assert!(matches!(
            validate_schema_target(&driver, "main", Some("public"), SchemaScope::AnySchema),
            Err(DriverError::InvalidConfig(_))
        ));
        assert!(matches!(
            validate_schema_target(&driver, "main", Some("public"), SchemaScope::ExactSchema),
            Err(DriverError::InvalidConfig(_))
        ));
        assert!(validate_schema_target(&driver, "main", None, SchemaScope::ExactSchema).is_ok());
        assert!(validate_schema_target(&driver, "", Some("  "), SchemaScope::AnySchema).is_ok());
    }
}
