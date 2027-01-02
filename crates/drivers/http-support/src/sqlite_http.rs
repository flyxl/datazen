use crate::{base_url, build_http_client, explain_result_from_query};
use async_trait::async_trait;
use datazen_driver_api::sqlite_structure as sqlite_struct;
use datazen_driver_api::*;
use std::{collections::HashMap, future::Future, marker::PhantomData, time::Instant};
use tokio::sync::RwLock;

pub trait SqliteHttpProtocol: Send + Sync + 'static {
    const DRIVER_ID: &'static str;
    fn query_json(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> impl Future<Output = Result<serde_json::Value, DriverError>> + Send;
    fn execute_statement(
        client: &reqwest::Client,
        base: &str,
        sql: &str,
    ) -> impl Future<Output = Result<u64, DriverError>> + Send;
    fn server_version(response: &serde_json::Value) -> String;
    fn result_from_json(response: &serde_json::Value) -> QueryResult;
    fn list_tables_from_json(response: &serde_json::Value) -> Vec<TableInfo>;
    fn schema_columns_from_json(response: &serde_json::Value) -> Vec<ColumnSchema>;
    fn cancel_refusal() -> &'static str;
}

pub struct SqliteHttpDriver<P> {
    clients: RwLock<HashMap<String, (reqwest::Client, String)>>,
    protocol: PhantomData<P>,
}

impl<P: SqliteHttpProtocol> SqliteHttpDriver<P> {
    pub fn new() -> Self {
        Self {
            clients: RwLock::new(HashMap::new()),
            protocol: PhantomData,
        }
    }

    fn get<'a>(
        map: &'a HashMap<String, (reqwest::Client, String)>,
        handle: &ConnectionHandle,
    ) -> Result<&'a (reqwest::Client, String), DriverError> {
        map.get(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Connection pool not found".into()))
    }
}

pub fn table_info(name: String) -> TableInfo {
    TableInfo {
        name,
        schema: None,
        table_type: TableType::Table,
        row_count: None,
    }
}

fn effective_database(database: &str) -> &str {
    let database = database.trim();
    if database.is_empty() {
        "main"
    } else {
        database
    }
}

fn quote_schema(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn list_tables_sql(database: &str) -> String {
    format!(
        "SELECT name FROM {}.sqlite_master WHERE type IN ('table','view') \
         AND name NOT LIKE 'sqlite_%' ORDER BY name",
        quote_schema(effective_database(database))
    )
}

fn table_info_sql(database: &str, table: &str) -> String {
    format!(
        "PRAGMA {}.table_info('{}')",
        quote_schema(effective_database(database)),
        table.replace('\'', "''")
    )
}

#[async_trait]
impl<P: SqliteHttpProtocol> DatabaseDriver for SqliteHttpDriver<P> {
    fn sql_literal_dialect(&self) -> Option<SqlLiteralDialect> {
        Some(SqlLiteralDialect::Sqlite)
    }

    fn max_bound_parameters(&self) -> usize {
        0
    }

    fn driver_type(&self) -> DatabaseType {
        P::DRIVER_ID.to_string()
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
        let v = P::query_json(&client, &base, "SELECT 1").await?;
        Ok(ServerInfo {
            server_version: P::server_version(&v),
            server_type: P::DRIVER_ID.to_string(),
        })
    }

    async fn connect(&self, config: &ConnectionConfig) -> Result<ConnectionHandle, DriverError> {
        let client = build_http_client(
            config.connection_timeout,
            config.username.as_deref(),
            config.password.as_deref(),
        )?;
        let base = base_url(config)?;
        let pool_id = format!("{}_{}", P::DRIVER_ID, uuid::Uuid::new_v4());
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
        validate_schema_target(self, database, schema, SchemaScope::AnySchema)?;
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
        let v = P::query_json(client, base, &list_tables_sql(database)).await?;
        Ok(P::list_tables_from_json(&v))
    }

    async fn get_table_schema(
        &self,
        handle: &ConnectionHandle,
        table: &str,
        database: &str,
        schema: Option<&str>,
    ) -> Result<TableSchema, DriverError> {
        validate_schema_target(self, database, schema, SchemaScope::ExactSchema)?;
        let map = self.clients.read().await;
        let (client, base) = Self::get(&map, handle)?;
        let v = P::query_json(client, base, &table_info_sql(database, table)).await?;
        Ok(TableSchema {
            table_name: table.to_string(),
            columns: P::schema_columns_from_json(&v),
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
        let v = P::query_json(client, base, sql).await?;
        let mut result = P::result_from_json(&v);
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
        let v = P::query_json(client, base, &effective).await?;
        let mut result = P::result_from_json(&v);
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
        P::execute_statement(client, base, sql).await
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

    async fn cancel_query(&self, _handle: &ConnectionHandle) -> Result<(), DriverError> {
        Err(DriverError::Unsupported(P::cancel_refusal().into()))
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

    #[test]
    fn metadata_sql_pins_the_explicit_attached_database() {
        // Explicit argument wins: the read must target that attached database.
        let sql = list_tables_sql("aux");
        assert!(sql.contains("\"aux\".sqlite_master"), "{sql}");
        let sql = table_info_sql("aux", "items");
        assert!(sql.contains("PRAGMA \"aux\".table_info('items')"), "{sql}");

        // Blank keeps the previous behavior (`main`).
        let sql = list_tables_sql("");
        assert!(sql.contains("\"main\".sqlite_master"), "{sql}");
        let sql = table_info_sql("   ", "items");
        assert!(sql.contains("PRAGMA \"main\".table_info('items')"), "{sql}");

        // Quoting survives a hostile alias / table name.
        let sql = table_info_sql("au\"x", "it's");
        assert!(
            sql.contains("PRAGMA \"au\"\"x\".table_info('it''s')"),
            "{sql}"
        );
    }
}
