//! RQLite driver — distributed SQLite via HTTP JSON API.

use async_trait::async_trait;
use datazen_driver_api::sqlite_structure as sqlite_struct;
use datazen_driver_api::*;
use datazen_driver_http_support::*;
use std::collections::HashMap;
use std::time::Instant;
use tokio::sync::RwLock;

pub struct RqliteDriver {
    clients: RwLock<HashMap<String, (reqwest::Client, String)>>,
}

impl RqliteDriver {
    pub fn new() -> Self {
        Self {
            clients: RwLock::new(HashMap::new()),
        }
    }

    fn get<'a>(
        map: &'a HashMap<String, (reqwest::Client, String)>,
        handle: &ConnectionHandle,
    ) -> Result<&'a (reqwest::Client, String), DriverError> {
        map.get(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Connection pool not found".into()))
    }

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

    /// Resolve the attached-database name a metadata read targets.
    ///
    /// rqlite speaks SQLite: a relation is addressed as `alias.table` with
    /// `main`, `temp`, or an `ATTACH` alias. The explicit `database` argument
    /// is authoritative; blank keeps the previous behavior (`main`).
    fn effective_database(database: &str) -> &str {
        let database = database.trim();
        if database.is_empty() {
            "main"
        } else {
            database
        }
    }

    /// Quote an attached-database name for use as a SQLite schema qualifier
    /// (`"aux".sqlite_master`, `PRAGMA "aux".table_info(...)`).
    fn quote_schema(name: &str) -> String {
        format!("\"{}\"", name.replace('"', "\"\""))
    }

    /// SQLite-family catalog listing for one explicit attached database.
    fn list_tables_sql(database: &str) -> String {
        format!(
            "SELECT name FROM {}.sqlite_master WHERE type IN ('table','view') \
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
            Self::quote_schema(Self::effective_database(database))
        )
    }

    /// `PRAGMA table_info` pinned to one explicit attached database.
    fn table_info_sql(database: &str, table: &str) -> String {
        format!(
            "PRAGMA {}.table_info('{}')",
            Self::quote_schema(Self::effective_database(database)),
            table.replace('\'', "''")
        )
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
}

#[async_trait]
impl DatabaseDriver for RqliteDriver {
    fn sql_literal_dialect(&self) -> Option<SqlLiteralDialect> {
        Some(SqlLiteralDialect::Sqlite)
    }

    // This HTTP driver has no parameterized DML implementation. Zero makes
    // migration consumers reject an active projection before any target write.
    fn max_bound_parameters(&self) -> usize {
        0
    }

    fn driver_type(&self) -> DatabaseType {
        "rqlite".to_string()
    }

    fn sync_family(&self) -> String {
        "sqlite".into()
    }

    fn truncate_table_sql(&self, schema: &str, table: &str) -> String {
        format!(
            "DELETE FROM {}.{}",
            self.quote_ident(schema),
            self.quote_ident(table)
        )
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<ServerInfo, DriverError> {
        let client = build_http_client(
            config.connection_timeout,
            config.username.as_deref(),
            config.password.as_deref(),
        )?;
        let base = base_url(config)?;
        let v = Self::query_json(&client, &base, "SELECT 1").await?;
        let version = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("values"))
            .and_then(|v2| v2.as_array())
            .and_then(|a| a.first())
            .map(|row| row.to_string())
            .unwrap_or_default();
        Ok(ServerInfo {
            server_version: version,
            server_type: "rqlite".to_string(),
        })
    }

    async fn connect(&self, config: &ConnectionConfig) -> Result<ConnectionHandle, DriverError> {
        let client = build_http_client(
            config.connection_timeout,
            config.username.as_deref(),
            config.password.as_deref(),
        )?;
        let base = base_url(config)?;
        let pool_id = format!("rqlite_{}", uuid::Uuid::new_v4());
        self.clients
            .write()
            .await
            .insert(pool_id.clone(), (client, base));
        Ok(ConnectionHandle {
            id: pool_id.clone(),
            pool_id,
        })
    }

    async fn disconnect(&self, handle: ConnectionHandle) -> Result<(), DriverError> {
        self.clients.write().await.remove(&handle.pool_id);
        Ok(())
    }

    async fn get_databases(&self, _handle: &ConnectionHandle) -> Result<Vec<String>, DriverError> {
        Ok(vec!["main".to_string()])
    }

    async fn get_tables(
        &self,
        handle: &ConnectionHandle,
        database: &str,
        schema: Option<&str>,
    ) -> Result<Vec<TableInfo>, DriverError> {
        // rqlite has no schema level: any schema argument is a caller bug.
        validate_schema_target(self, database, schema, SchemaScope::AnySchema)?;
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
        let v = Self::query_json(client, base, &Self::list_tables_sql(database)).await?;
        let rows = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("values"))
            .and_then(|v2| v2.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                Some(TableInfo {
                    name: row.get(0)?.as_str()?.to_string(),
                    schema: None,
                    table_type: TableType::Table,
                    row_count: None,
                })
            })
            .collect())
    }

    async fn get_table_schema(
        &self,
        handle: &ConnectionHandle,
        table: &str,
        database: &str,
        schema: Option<&str>,
    ) -> Result<TableSchema, DriverError> {
        // rqlite has no schema level: a single-table read must pin no schema.
        validate_schema_target(self, database, schema, SchemaScope::ExactSchema)?;
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
        let v = Self::query_json(client, base, &Self::table_info_sql(database, table)).await?;
        let rows = v
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("values"))
            .and_then(|v2| v2.as_array())
            .cloned()
            .unwrap_or_default();
        let columns = rows
            .into_iter()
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
            .collect();
        Ok(TableSchema {
            table_name: table.to_string(),
            columns,
            primary_keys: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            check_constraints: Vec::new(),
            table_options: TableOptions::default(),
        })
    }

    async fn query(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
    ) -> Result<QueryResult, DriverError> {
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
        let start = Instant::now();
        let v = Self::query_json(client, base, sql).await?;
        let mut result = Self::result_from_json(&v);
        result.execution_time_ms = start.elapsed().as_millis() as u64;
        Ok(result)
    }

    async fn query_multi(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        _limit: Option<u32>,
    ) -> Result<MultiQueryResult, DriverError> {
        Ok(MultiQueryResult::single_statement(
            sql,
            self.query(handle, sql).await?,
        ))
    }

    async fn query_stream(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        limit: Option<u32>,
        on_event: QueryStreamCallback,
    ) -> Result<(), DriverError> {
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
        let start = Instant::now();
        let (effective, applied) = append_select_limit(sql, limit);
        let v = Self::query_json(client, base, &effective).await?;
        let mut result = Self::result_from_json(&v);
        let ms = start.elapsed().as_millis() as u64;
        stream_decoded_rows(
            &on_event,
            0,
            sql.to_string(),
            result.columns,
            std::mem::take(&mut result.rows),
            applied,
            ms,
            result.rows_affected,
        );
        on_event(QueryStreamEvent::Done { total_time_ms: ms });
        Ok(())
    }

    async fn query_with_params(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        _params: &[Value],
    ) -> Result<QueryResult, DriverError> {
        self.query(handle, sql).await
    }

    async fn execute(&self, handle: &ConnectionHandle, sql: &str) -> Result<u64, DriverError> {
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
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

    fn supports_explain(&self) -> bool {
        true
    }

    async fn explain(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
    ) -> Result<ExplainResult, DriverError> {
        let result = self
            .query(handle, &format!("EXPLAIN QUERY PLAN {sql}"))
            .await?;
        Ok(explain_result_from_query(result))
    }

    /// rqlite speaks the SQLite wire protocol over HTTP and has no
    /// per-execution cancel, so this refuses by name. It used to answer
    /// `Ok(())`, which reported a cancellation that had never been sent to the
    /// node.
    async fn cancel_query(&self, _handle: &ConnectionHandle) -> Result<(), DriverError> {
        Err(DriverError::Unsupported(
            "rqlite has no per-execution cancellation; the legacy session-wide cancel does nothing"
                .into(),
        ))
    }

    fn command_definitions(&self) -> Vec<DriverCommandDefinition> {
        let mut cmds = vec![
            query_command_definition(),
            execute_command_definition(),
            query_stream_command_definition(),
        ];
        cmds.extend(schema_catalog_command_definitions());
        cmds.extend(schema_object_command_definitions());
        cmds
    }

    async fn execute_command(
        &self,
        handle: &ConnectionHandle,
        command: &str,
        input: serde_json::Value,
    ) -> Result<CommandResult, DriverError> {
        if let Some(result) =
            try_execute_schema_catalog_command(self, handle, command, input.clone()).await?
        {
            return Ok(result);
        }
        if is_schema_object_command(command) {
            return execute_schema_object_command(
                self,
                &self.driver_type(),
                handle,
                command,
                input,
            )
            .await;
        }
        execute_standard_sql_command(self, handle, command, input).await
    }

    async fn structure_capabilities(
        &self,
        _handle: &ConnectionHandle,
    ) -> Result<StructureCapabilities, DriverError> {
        Ok(sqlite_struct::capabilities(&self.driver_type()))
    }

    async fn plan_structure_changes(
        &self,
        _handle: &ConnectionHandle,
        request: &StructureChangeRequest,
    ) -> Result<StructureChangePlan, DriverError> {
        let caps = sqlite_struct::capabilities(&self.driver_type());
        sqlite_struct::plan_changes(request, &caps)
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
        let mut result = RqliteDriver::result_from_json(&v);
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
    fn metadata_sql_pins_the_explicit_attached_database() {
        // Explicit argument wins: the read must target that attached database.
        let sql = RqliteDriver::list_tables_sql("aux");
        assert!(sql.contains("\"aux\".sqlite_master"), "{sql}");
        let sql = RqliteDriver::table_info_sql("aux", "items");
        assert!(sql.contains("PRAGMA \"aux\".table_info('items')"), "{sql}");

        // Blank keeps the previous behavior (`main`).
        let sql = RqliteDriver::list_tables_sql("");
        assert!(sql.contains("\"main\".sqlite_master"), "{sql}");
        let sql = RqliteDriver::table_info_sql("   ", "items");
        assert!(sql.contains("PRAGMA \"main\".table_info('items')"), "{sql}");

        // Quoting survives a hostile alias / table name.
        let sql = RqliteDriver::table_info_sql("au\"x", "it's");
        assert!(
            sql.contains("PRAGMA \"au\"\"x\".table_info('it''s')"),
            "{sql}"
        );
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
