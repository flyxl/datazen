//! RQLite driver — distributed SQLite via HTTP JSON API.

use async_trait::async_trait;
use datazen_driver_api::*;
use datazen_driver_http_support::{
    http_error, json_to_value,
    sqlite_http::{table_info, SqliteHttpDriver, SqliteHttpProtocol},
    status_error,
};

pub struct RqliteProtocol;
pub type RqliteDriver = SqliteHttpDriver<RqliteProtocol>;

#[async_trait]
impl SqliteHttpProtocol for RqliteProtocol {
    const DRIVER_ID: &'static str = "rqlite";

    async fn query_json(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> Result<serde_json::Value, DriverError> {
        let resp = client
            .post(format!("{base}/db/query?level=strong"))
            .json(&serde_json::json!({ "q": sql }))
            .send()
            .await
            .map_err(|e| http_error("RQLite query request failed", e))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| http_error("RQLite read response failed", e))?;
        if !status.is_success() {
            return Err(status_error("RQLite query failed", status, &text));
        }
        serde_json::from_str(&text)
            .map_err(|e| DriverError::QueryFailed(format!("RQLite JSON parse failed: {e}")))
    }

    fn server_version(v: &serde_json::Value) -> String {
        v.get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("values"))
            .and_then(|v2| v2.as_array())
            .and_then(|a| a.first())
            .map(|row| row.to_string())
            .unwrap_or_default()
    }

    fn result_from_json(v: &serde_json::Value) -> QueryResult {
        let first = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first());
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        if let Some(r) = first {
            if let Some(names) = r.get("columns").and_then(|c| c.as_array()) {
                let types = r
                    .get("types")
                    .and_then(|t| t.as_array())
                    .cloned()
                    .unwrap_or_default();
                columns = names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| ColumnInfo {
                        name: n.as_str().unwrap_or("").to_string(),
                        data_type: types
                            .get(i)
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string(),
                        nullable: true,
                    })
                    .collect();
            }
            if let Some(values) = r.get("values").and_then(|v2| v2.as_array()) {
                rows = values
                    .iter()
                    .map(|row| {
                        row.as_array()
                            .map(|arr| arr.iter().map(json_to_value).collect())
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
        let rows = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("values"))
            .and_then(|v2| v2.as_array())
            .cloned()
            .unwrap_or_default();
        rows.into_iter()
            .filter_map(|row| Some(table_info(row.get(0)?.as_str()?.to_string())))
            .collect()
    }

    fn schema_columns_from_json(v: &serde_json::Value) -> Vec<ColumnSchema> {
        let rows = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("values"))
            .and_then(|v2| v2.as_array())
            .cloned()
            .unwrap_or_default();
        rows.into_iter()
            .filter_map(|row| {
                let arr = row.as_array()?;
                Some(ColumnSchema {
                    name: arr.get(1)?.as_str()?.to_string(),
                    data_type: arr.get(2)?.as_str()?.to_string(),
                    nullable: arr.get(3)?.as_i64().map(|v| v == 0).unwrap_or(true),
                    default_value: arr.get(4)?.as_str().map(String::from),
                    comment: None,
                    is_primary_key: arr.get(5)?.as_i64().unwrap_or(0) > 0,
                    is_auto_increment: false,
                })
            })
            .collect()
    }

    async fn execute_statement(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> Result<u64, DriverError> {
        let resp = client
            .post(format!("{base}/db/execute?level=strong"))
            .json(&serde_json::json!({ "q": sql }))
            .send()
            .await
            .map_err(|e| http_error("RQLite execute request failed", e))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| http_error("RQLite read response failed", e))?;
        if !status.is_success() {
            return Err(status_error("RQLite execute failed", status, &text));
        }
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
        Ok(v.get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("rows_affected"))
            .and_then(|n| n.as_u64())
            .unwrap_or(0))
    }

    fn cancel_refusal() -> &'static str {
        "rqlite has no per-execution cancellation; the legacy session-wide cancel does nothing"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn truncate_uses_delete_with_quoted_identifiers() {
        let driver = RqliteDriver::new();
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
                "columns": ["id"],
                "types": ["integer"],
                "values": [[1], [2], [3], [4]]
            }]
        });
        let mut result = RqliteProtocol::result_from_json(&v);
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
            Some(3),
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
        assert_eq!(rows, 3);
        assert!(events.iter().any(|e| matches!(
            e,
            QueryStreamEvent::StatementEnd {
                truncated: true,
                ..
            }
        )));
    }

    #[test]
    fn metadata_reads_reject_a_schema_argument() {
        let driver = RqliteDriver::new();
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
