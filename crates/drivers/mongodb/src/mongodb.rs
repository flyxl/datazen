//! MongoDB driver — native `mongodb` crate.
//!
//! The query editor accepts JSON command bodies:
//! - aggregation: `{"collection":"orders","pipeline":[{"$match":{"status":"paid"}},{"$limit":20}]}`
//! - find:        `{"collection":"orders","filter":{"amount":{"$gt":1000}},"limit":20}`
//! - insert:      `{"collection":"orders","insert":[{...}]}`
//! - update:      `{"collection":"orders","update":{"filter":{...},"update":{"$set":{...}}}}`
//! - delete:      `{"collection":"orders","delete":{"filter":{...}}}`

use ::mongodb::bson::{doc, Bson, Document};
use ::mongodb::options::{ClientOptions, Credential};
use ::mongodb::{Client, Collection};
use async_trait::async_trait;
use datazen_driver_api::*;
use futures_util::TryStreamExt;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

#[path = "document_commands.rs"]
mod document_commands;

struct MongoClientPool {
    client: Client,
    database: Option<String>,
    read_only: bool,
}

pub struct MongodbDriver {
    clients: RwLock<HashMap<String, MongoClientPool>>,
}

const TEST_CONNECTION_TIMEOUT_GRACE: Duration = Duration::from_secs(5);

impl MongodbDriver {
    pub fn new() -> Self {
        Self {
            clients: RwLock::new(HashMap::new()),
        }
    }

    fn get<'a>(
        map: &'a HashMap<String, MongoClientPool>,
        handle: &ConnectionHandle,
    ) -> Result<&'a MongoClientPool, DriverError> {
        map.get(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Connection pool not found".into()))
    }

    fn uri(config: &ConnectionConfig) -> Result<String, DriverError> {
        let host = config
            .host
            .clone()
            .ok_or_else(|| DriverError::InvalidConfig("host is required".into()))?;
        let port = config
            .port
            .ok_or_else(|| DriverError::InvalidConfig("port is required".into()))?;
        // Never embed credentials in the URI — they go through `Credential` below so
        // connection errors cannot echo `user:password@` into logs.
        let mut uri = format!("mongodb://{host}:{port}/?directConnection=true");
        let tls = matches!(
            config.ssl_mode,
            SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull
        );
        if tls {
            uri.push_str("&tls=true");
        }
        Ok(uri)
    }

    async fn client(config: &ConnectionConfig) -> Result<Client, DriverError> {
        let uri = Self::uri(config)?;
        let mut options = ClientOptions::parse(&uri)
            .await
            .map_err(|e| DriverError::ConnectionFailed(format!("MongoDB URI parse failed: {e}")))?;
        options.app_name = Some("DataZen".to_string());
        if let (Some(u), Some(p)) = (&config.username, &config.password) {
            if !u.is_empty() {
                options.credential = Some(
                    Credential::builder()
                        .username(u.clone())
                        .password(p.clone())
                        .build(),
                );
            }
        }
        Client::with_options(options)
            .map_err(|e| DriverError::ConnectionFailed(format!("MongoDB client failed: {e}")))
    }

    fn doc_to_value(doc: &Document) -> serde_json::Value {
        serde_json::to_value(doc).unwrap_or(serde_json::Value::Null)
    }

    fn bson_type_name(v: &Bson) -> String {
        match v {
            Bson::Null => "null".to_string(),
            Bson::Boolean(_) => "bool".to_string(),
            Bson::Int32(_) | Bson::Int64(_) => "int".to_string(),
            Bson::Double(_) | Bson::Decimal128(_) => "double".to_string(),
            Bson::String(_) => "string".to_string(),
            Bson::Array(_) => "array".to_string(),
            Bson::Document(_) => "object".to_string(),
            Bson::Binary(_) => "binary".to_string(),
            Bson::ObjectId(_) => "objectId".to_string(),
            Bson::DateTime(_) => "date".to_string(),
            Bson::Timestamp(_) => "timestamp".to_string(),
            _ => "other".to_string(),
        }
    }

    fn collection(client: &Client, database: &str, name: &str) -> Collection<Document> {
        client.database(database).collection(name)
    }

    /// Database a metadata read targets.
    ///
    /// The explicit `database` argument is authoritative. Only when it is blank
    /// does the read fall back to the database this handle was connected to —
    /// the pre-contract behavior, minus the mutable "current database" state
    /// that `use_database` used to write back into the pool entry.
    fn resolve_database(explicit: &str, remembered: Option<&str>) -> String {
        let explicit = explicit.trim();
        if !explicit.is_empty() {
            return explicit.to_string();
        }
        remembered
            .map(str::trim)
            .filter(|db| !db.is_empty())
            .unwrap_or("test")
            .to_string()
    }

    /// The collection a single-relation metadata read resolves against.
    ///
    /// Splitting this out keeps the "which database?" decision pure and
    /// testable: the relation is located from the explicit argument (falling
    /// back to the remembered connection database only when it is blank), never
    /// from mutable session state.
    fn target_collection(
        client: &Client,
        table: &str,
        database: &str,
        remembered: Option<&str>,
    ) -> Collection<Document> {
        Self::collection(client, &Self::resolve_database(database, remembered), table)
    }

    fn parse_command(sql: &str) -> Result<(String, serde_json::Value), DriverError> {
        let cmd: serde_json::Value = serde_json::from_str(sql.trim()).map_err(|_| {
            DriverError::QueryFailed(
                "MongoDB queries are JSON commands, e.g. {\"collection\":\"orders\",\"pipeline\":[]}".into(),
            )
        })?;
        let collection = cmd
            .get("collection")
            .and_then(|c| c.as_str())
            .ok_or_else(|| {
                DriverError::QueryFailed("JSON command requires a \"collection\" field".into())
            })?
            .to_string();
        Ok((collection, cmd))
    }

    fn collect_keys(docs: &[serde_json::Value]) -> Vec<String> {
        let mut columns = Vec::new();
        for row in docs {
            if let Some(obj) = row.as_object() {
                for k in obj.keys() {
                    if !columns.contains(k) {
                        columns.push(k.clone());
                    }
                }
            }
        }
        columns.sort();
        columns
    }

    fn row_from_doc(doc: &serde_json::Value, columns: &[String]) -> Vec<Option<Value>> {
        columns
            .iter()
            .map(|c| doc.get(c).map(json_to_value).unwrap_or(Some(Value::Null)))
            .collect()
    }

    fn column_infos(columns: &[String]) -> Vec<ColumnInfo> {
        columns
            .iter()
            .map(|name| ColumnInfo {
                name: name.clone(),
                data_type: "bson".to_string(),
                nullable: true,
            })
            .collect()
    }

    async fn stream_cursor<S>(
        mut cursor: S,
        host_limit: Option<u32>,
        sql: &str,
        on_event: &QueryStreamCallback,
        start: Instant,
    ) -> Result<(), DriverError>
    where
        S: futures_util::Stream<Item = Result<Document, mongodb::error::Error>> + Unpin,
    {
        let mut peek = Vec::with_capacity(QUERY_STREAM_BATCH_SIZE);
        while peek.len() < QUERY_STREAM_BATCH_SIZE {
            match cursor
                .try_next()
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB cursor read failed: {e}")))?
            {
                Some(d) => peek.push(Self::doc_to_value(&d)),
                None => break,
            }
        }
        let columns = Self::collect_keys(&peek);
        let mut batcher =
            QueryRowBatcher::new(Arc::clone(on_event), 0, sql.to_string(), host_limit);
        batcher.start(Self::column_infos(&columns));
        for doc in peek {
            if !batcher.push(Self::row_from_doc(&doc, &columns)) {
                batcher.finish(start.elapsed().as_millis() as u64, None);
                on_event(QueryStreamEvent::Done {
                    total_time_ms: start.elapsed().as_millis() as u64,
                });
                return Ok(());
            }
        }
        while let Some(d) = cursor
            .try_next()
            .await
            .map_err(|e| DriverError::QueryFailed(format!("MongoDB cursor read failed: {e}")))?
        {
            let doc = Self::doc_to_value(&d);
            if !batcher.push(Self::row_from_doc(&doc, &columns)) {
                break;
            }
        }
        let ms = start.elapsed().as_millis() as u64;
        batcher.finish(ms, None);
        on_event(QueryStreamEvent::Done { total_time_ms: ms });
        Ok(())
    }

    async fn test_connection_inner(
        &self,
        config: &ConnectionConfig,
    ) -> Result<ServerInfo, DriverError> {
        let client = Self::client(config).await?;
        let _ = client
            .list_database_names()
            .await
            .map_err(|e| DriverError::ConnectionFailed(format!("MongoDB ping failed: {e}")))?;
        Ok(ServerInfo {
            server_version: String::new(),
            server_type: "mongodb".to_string(),
        })
    }
}

#[async_trait]
impl DatabaseDriver for MongodbDriver {
    fn has_multi_database(&self) -> bool {
        true
    }

    fn driver_type(&self) -> DatabaseType {
        "mongodb".to_string()
    }

    fn driver_category(&self) -> DriverCategory {
        DriverCategory::Document
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<ServerInfo, DriverError> {
        let timeout = Duration::from_secs(config.connection_timeout.max(1) as u64)
            .saturating_add(TEST_CONNECTION_TIMEOUT_GRACE);
        tokio::time::timeout(timeout, self.test_connection_inner(config))
            .await
            .map_err(|_| {
                DriverError::ConnectionFailed(format!(
                    "MongoDB test connection timed out after {timeout:?}"
                ))
            })?
    }

    async fn connect(&self, config: &ConnectionConfig) -> Result<ConnectionHandle, DriverError> {
        let client = Self::client(config).await?;
        let pool_id = format!("mongodb_{}", uuid::Uuid::new_v4());
        self.clients.write().await.insert(
            pool_id.clone(),
            MongoClientPool {
                client,
                database: config.database.clone(),
                read_only: config.read_only,
            },
        );
        Ok(ConnectionHandle {
            id: pool_id.clone(),
            pool_id,
        })
    }

    async fn disconnect(&self, handle: ConnectionHandle) -> Result<(), DriverError> {
        self.clients.write().await.remove(&handle.pool_id);
        Ok(())
    }

    async fn get_databases(&self, handle: &ConnectionHandle) -> Result<Vec<String>, DriverError> {
        let map = self.clients.read().await;
        let MongoClientPool { client, .. } = Self::get(&map, handle)?;
        client
            .list_database_names()
            .await
            .map_err(|e| DriverError::QueryFailed(format!("MongoDB list databases failed: {e}")))
    }

    async fn get_tables(
        &self,
        handle: &ConnectionHandle,
        database: &str,
        schema: Option<&str>,
    ) -> Result<Vec<TableInfo>, DriverError> {
        // MongoDB has no schema level: the database *is* the namespace.
        validate_schema_target(self, database, schema, SchemaScope::AnySchema)?;
        let map = self.clients.read().await;
        let MongoClientPool { client, .. } = Self::get(&map, handle)?;
        let names = client
            .database(database)
            .list_collection_names()
            .await
            .map_err(|e| {
                DriverError::QueryFailed(format!("MongoDB list collections failed: {e}"))
            })?;
        Ok(names
            .into_iter()
            .map(|name| TableInfo {
                name,
                schema: Some(database.to_string()),
                table_type: TableType::Table,
                row_count: None,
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
        validate_schema_target(self, database, schema, SchemaScope::ExactSchema)?;
        // The explicit argument is the target database; no session/`use` state
        // is consulted (or written) to reach it.
        let collection = {
            let map = self.clients.read().await;
            let MongoClientPool {
                client,
                database: remembered,
                ..
            } = Self::get(&map, handle)?;
            Self::target_collection(client, table, database, remembered.as_deref())
        };
        let mut columns = Vec::new();
        if let Some(doc) = collection
            .find_one(doc! {})
            .await
            .map_err(|e| DriverError::QueryFailed(format!("MongoDB sample failed: {e}")))?
        {
            let mut keys: Vec<String> = doc.keys().cloned().collect();
            keys.sort();
            for k in keys {
                let t = doc
                    .get(&k)
                    .map(Self::bson_type_name)
                    .unwrap_or_else(|| "unknown".to_string());
                let is_pk = k == "_id";
                columns.push(ColumnSchema {
                    name: k,
                    data_type: t,
                    nullable: true,
                    default_value: None,
                    comment: None,
                    is_primary_key: is_pk,
                    is_auto_increment: false,
                });
            }
        }
        let primary_keys: Vec<String> = columns
            .iter()
            .filter(|c| c.is_primary_key)
            .map(|c| c.name.clone())
            .collect();
        Ok(TableSchema {
            table_name: table.to_string(),
            columns,
            primary_keys,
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
        let (collection, cmd) = Self::parse_command(sql)?;
        let map = self.clients.read().await;
        let MongoClientPool {
            client, database, ..
        } = Self::get(&map, handle)?;
        let db = cmd
            .get("database")
            .and_then(|d| d.as_str())
            .map(String::from)
            .or_else(|| database.clone())
            .unwrap_or_else(|| "test".to_string());
        let col = Self::collection(client, &db, &collection);
        let start = Instant::now();
        let mut rows_json: Vec<serde_json::Value> = Vec::new();
        if let Some(pipeline) = cmd.get("pipeline").and_then(|p| p.as_array()) {
            let bson_pipeline: Result<Vec<Document>, _> = pipeline
                .iter()
                .map(|stage| ::mongodb::bson::to_document(stage))
                .collect();
            let bson_pipeline = bson_pipeline.map_err(|e| {
                DriverError::QueryFailed(format!("MongoDB pipeline parse failed: {e}"))
            })?;
            let mut cursor = col
                .aggregate(bson_pipeline)
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB aggregate failed: {e}")))?;
            while let Some(d) = cursor.try_next().await.map_err(|e| {
                DriverError::QueryFailed(format!("MongoDB aggregate read failed: {e}"))
            })? {
                rows_json.push(Self::doc_to_value(&d));
            }
        } else {
            let filter = cmd
                .get("filter")
                .map(::mongodb::bson::to_document)
                .transpose()
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB filter parse failed: {e}")))?
                .unwrap_or_else(|| doc! {});
            let limit = cmd.get("limit").and_then(|l| l.as_u64()).unwrap_or(100);
            let mut cursor = col
                .find(filter)
                .limit(limit as i64)
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB find failed: {e}")))?;
            while let Some(d) = cursor
                .try_next()
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB find read failed: {e}")))?
            {
                rows_json.push(Self::doc_to_value(&d));
            }
        }
        let mut columns: Vec<String> = Vec::new();
        for row in &rows_json {
            if let Some(obj) = row.as_object() {
                for k in obj.keys() {
                    if !columns.contains(k) {
                        columns.push(k.clone());
                    }
                }
            }
        }
        columns.sort();
        let column_infos: Vec<ColumnInfo> = columns
            .iter()
            .map(|name| ColumnInfo {
                name: name.clone(),
                data_type: "bson".to_string(),
                nullable: true,
            })
            .collect();
        let rows: Vec<Vec<Option<Value>>> = rows_json
            .iter()
            .map(|row| {
                columns
                    .iter()
                    .map(|c| row.get(c).map(json_to_value).unwrap_or(Some(Value::Null)))
                    .collect()
            })
            .collect();
        Ok(QueryResult {
            columns: column_infos,
            rows,
            rows_affected: None,
            execution_time_ms: start.elapsed().as_millis() as u64,
        })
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
        let (collection, cmd) = Self::parse_command(sql)?;
        let map = self.clients.read().await;
        let MongoClientPool {
            client, database, ..
        } = Self::get(&map, handle)?;
        let client = client.clone();
        let database = database.clone();
        drop(map);
        let db = cmd
            .get("database")
            .and_then(|d| d.as_str())
            .map(String::from)
            .or(database)
            .unwrap_or_else(|| "test".to_string());
        let col = Self::collection(&client, &db, &collection);
        let start = Instant::now();
        if let Some(pipeline) = cmd.get("pipeline").and_then(|p| p.as_array()) {
            let bson_pipeline: Result<Vec<Document>, _> = pipeline
                .iter()
                .map(|stage| ::mongodb::bson::to_document(stage))
                .collect();
            let bson_pipeline = bson_pipeline.map_err(|e| {
                DriverError::QueryFailed(format!("MongoDB pipeline parse failed: {e}"))
            })?;
            let cursor = col
                .aggregate(bson_pipeline)
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB aggregate failed: {e}")))?;
            return Self::stream_cursor(cursor, limit, sql, &on_event, start).await;
        }
        let filter = cmd
            .get("filter")
            .map(::mongodb::bson::to_document)
            .transpose()
            .map_err(|e| DriverError::QueryFailed(format!("MongoDB filter parse failed: {e}")))?
            .unwrap_or_else(|| doc! {});
        let cmd_limit = cmd.get("limit").and_then(|l| l.as_u64());
        let find_limit = match (cmd_limit, limit) {
            (Some(c), Some(h)) => c.min(h as u64 + 1),
            (Some(c), None) => c,
            (None, Some(h)) => h as u64 + 1,
            (None, None) => 100,
        };
        let cursor = col
            .find(filter)
            .limit(find_limit as i64)
            .await
            .map_err(|e| DriverError::QueryFailed(format!("MongoDB find failed: {e}")))?;
        Self::stream_cursor(cursor, limit, sql, &on_event, start).await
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
        let (collection, cmd) = Self::parse_command(sql)?;
        let map = self.clients.read().await;
        let MongoClientPool {
            client, database, ..
        } = Self::get(&map, handle)?;
        let db = cmd
            .get("database")
            .and_then(|d| d.as_str())
            .map(String::from)
            .or_else(|| database.clone())
            .unwrap_or_else(|| "test".to_string());
        let col = Self::collection(client, &db, &collection);
        if let Some(docs) = cmd.get("insert").and_then(|d| d.as_array()) {
            let bson_docs: Result<Vec<Document>, _> =
                docs.iter().map(::mongodb::bson::to_document).collect();
            let bson_docs = bson_docs.map_err(|e| {
                DriverError::QueryFailed(format!("MongoDB insert parse failed: {e}"))
            })?;
            let res = col
                .insert_many(bson_docs)
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB insert failed: {e}")))?;
            return Ok(res.inserted_ids.len() as u64);
        }
        if let Some(upd) = cmd.get("update") {
            let filter = upd
                .get("filter")
                .map(::mongodb::bson::to_document)
                .transpose()
                .map_err(|e| {
                    DriverError::QueryFailed(format!("MongoDB update filter parse failed: {e}"))
                })?
                .unwrap_or_else(|| doc! {});
            let update = upd
                .get("update")
                .map(::mongodb::bson::to_document)
                .transpose()
                .map_err(|e| {
                    DriverError::QueryFailed(format!("MongoDB update doc parse failed: {e}"))
                })?
                .unwrap_or_else(|| doc! {});
            let res = col
                .update_many(filter, update)
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB update failed: {e}")))?;
            return Ok(res.modified_count);
        }
        if let Some(del) = cmd.get("delete") {
            let filter = del
                .get("filter")
                .map(::mongodb::bson::to_document)
                .transpose()
                .map_err(|e| {
                    DriverError::QueryFailed(format!("MongoDB delete filter parse failed: {e}"))
                })?
                .unwrap_or_else(|| doc! {});
            let res = col
                .delete_many(filter)
                .await
                .map_err(|e| DriverError::QueryFailed(format!("MongoDB delete failed: {e}")))?;
            return Ok(res.deleted_count);
        }
        Err(DriverError::QueryFailed(
            "MongoDB execute requires insert/update/delete in the JSON command".into(),
        ))
    }

    fn supports_explain(&self) -> bool {
        false
    }

    fn command_definitions(&self) -> Vec<DriverCommandDefinition> {
        let mut cmds = statement_command_definitions(
            "Run a MongoDB JSON command (find/aggregate)",
            "Run a MongoDB JSON write command (insert/update/delete)",
            "JSON command",
        );
        cmds.extend(document_commands::definitions());
        cmds.push(query_stream_command_definition());
        cmds.extend(schema_catalog_command_definitions());
        cmds
    }

    async fn execute_command(
        &self,
        handle: &ConnectionHandle,
        command: &str,
        input: serde_json::Value,
    ) -> Result<CommandResult, DriverError> {
        match command {
            "find_documents" => self.find_documents(handle, &input).await,
            "mutate_document" => self.mutate_document(handle, &input).await,
            "query_stream" => Err(DriverError::NotSupported(
                "query_stream is dispatched through the streaming IPC path, not execute_command"
                    .into(),
            )),
            _ => {
                match execute_standard_sql_command(self, handle, command, input.clone()).await {
                    Ok(result) => return Ok(result),
                    Err(DriverError::Unsupported(_)) => {}
                    Err(err) => return Err(err),
                }
                if let Some(result) =
                    try_execute_schema_catalog_command(self, handle, command, input).await?
                {
                    return Ok(result);
                }
                Err(DriverError::Unsupported(format!(
                    "unsupported driver command: {command}"
                )))
            }
        }
    }

    async fn cancel_query(&self, _handle: &ConnectionHandle) -> Result<(), DriverError> {
        // There is nothing to interrupt here: a MongoDB operation runs inside a
        // driver-side cursor that this crate never keeps a handle to, and no
        // execution id is registered against the pool entry. Returning `Ok(())`
        // would tell the caller a cancellation happened when nothing was
        // signalled — a fail-closed default must not stay broken. Say what is
        // true instead.
        Err(DriverError::Unsupported(
            "mongodb has no session-wide query cancellation; a cursor must be closed by the caller that owns it"
                .into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unknown_pool_handle() -> ConnectionHandle {
        ConnectionHandle {
            id: "mongodb-schema-contract".into(),
            pool_id: "mongodb-schema-contract".into(),
        }
    }

    async fn stub_client() -> Client {
        let options = ClientOptions::parse("mongodb://127.0.0.1:27017/?directConnection=true")
            .await
            .expect("URI parse must not need a server");
        Client::with_options(options).expect("client construction must not need a server")
    }

    /// Replaces the removed `use_database` coverage.
    ///
    /// The old test asserted that a session switch wrote the "current database"
    /// back into the pool entry. That state is gone: a metadata read now
    /// resolves its relation from the explicit `database` argument, and the
    /// remembered connection database is only a blank-argument fallback.
    #[tokio::test]
    async fn schema_read_resolves_against_explicit_database_argument() {
        let client = stub_client().await;

        let col = MongodbDriver::target_collection(&client, "users", "explicit_db", Some("rem"));
        assert_eq!(col.namespace().db, "explicit_db");
        assert_eq!(col.namespace().coll, "users");

        // Explicit wins even when whitespace-padded.
        let col = MongodbDriver::target_collection(&client, "users", "  explicit_db ", Some("rem"));
        assert_eq!(col.namespace().db, "explicit_db");

        // Blank argument keeps the pre-contract behavior.
        let col = MongodbDriver::target_collection(&client, "users", "   ", Some("rem"));
        assert_eq!(col.namespace().db, "rem");

        // Nothing to fall back to → MongoDB's default database.
        let col = MongodbDriver::target_collection(&client, "users", "", None);
        assert_eq!(col.namespace().db, "test");
    }

    #[test]
    fn resolve_database_ignores_blank_remembered_database() {
        assert_eq!(MongodbDriver::resolve_database("app", None), "app");
        assert_eq!(MongodbDriver::resolve_database("", Some("  ")), "test");
        assert_eq!(
            MongodbDriver::resolve_database("", Some("remembered")),
            "remembered"
        );
    }

    /// The validator is the first statement: a schema argument is rejected as
    /// `InvalidConfig` and never masked by a connection lookup failure.
    #[tokio::test]
    async fn get_tables_rejects_schema_argument_first() {
        let driver = MongodbDriver::new();
        let err = driver
            .get_tables(&unknown_pool_handle(), "app", Some("public"))
            .await
            .expect_err("schema-less driver must reject a schema argument");
        assert!(matches!(err, DriverError::InvalidConfig(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn get_table_schema_rejects_schema_argument_first() {
        let driver = MongodbDriver::new();
        let err = driver
            .get_table_schema(&unknown_pool_handle(), "users", "app", Some("public"))
            .await
            .expect_err("schema-less driver must reject a schema argument");
        assert!(matches!(err, DriverError::InvalidConfig(_)), "got {err:?}");
    }

    /// The connection lookup still guards metadata reads, and a blank database
    /// falls back rather than failing validation.
    #[tokio::test]
    async fn get_table_schema_unknown_pool_still_fails() {
        let driver = MongodbDriver::new();
        let err = driver
            .get_table_schema(&unknown_pool_handle(), "users", "", None)
            .await
            .expect_err("unknown pool must fail");
        assert!(
            matches!(err, DriverError::ConnectionFailed(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn command_definitions_describe_json_commands() {
        let ids: Vec<_> = MongodbDriver::new()
            .command_definitions()
            .into_iter()
            .map(|d| d.id)
            .collect();
        assert!(ids.contains(&"query".to_string()));
        assert!(ids.contains(&"execute".to_string()));
        assert!(ids.contains(&"query_stream".to_string()));
        assert!(ids.contains(&"list_databases".to_string()));
        assert!(ids.contains(&"list_tables".to_string()));
        assert!(ids.contains(&"get_table_schema".to_string()));
        let query = MongodbDriver::new()
            .command_definitions()
            .into_iter()
            .find(|d| d.id == "query")
            .unwrap();
        assert!(query.description.unwrap().contains("JSON"));
        assert_eq!(
            query.input_schema["properties"]["sql"]["title"],
            "JSON command"
        );
    }

    #[test]
    fn collect_keys_unions_and_sorts() {
        let docs = vec![
            serde_json::json!({"b": 1, "a": 2}),
            serde_json::json!({"c": 3, "a": 4}),
        ];
        assert_eq!(
            MongodbDriver::collect_keys(&docs),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
    }

    #[test]
    fn row_from_doc_fills_missing_keys() {
        let columns = vec!["a".into(), "b".into()];
        let row = MongodbDriver::row_from_doc(&serde_json::json!({"a": 1}), &columns);
        assert!(matches!(row[0], Some(Value::Integer(1))));
        assert!(matches!(row[1], Some(Value::Null)));
    }

    fn collect_events() -> (
        QueryStreamCallback,
        std::sync::Arc<std::sync::Mutex<Vec<QueryStreamEvent>>>,
    ) {
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let events_cb = std::sync::Arc::clone(&events);
        (
            std::sync::Arc::new(move |ev| {
                events_cb.lock().unwrap().push(ev);
            }),
            events,
        )
    }

    #[tokio::test]
    async fn stream_cursor_uses_peek_keys_and_host_limit() {
        let docs = vec![
            Ok(doc! { "a": 1, "c": 3 }),
            Ok(doc! { "b": 2 }),
            Ok(doc! { "a": 4 }),
        ];
        let cursor = futures_util::stream::iter(docs);
        let (cb, events) = collect_events();
        MongodbDriver::stream_cursor(
            cursor,
            Some(2),
            r#"{"collection":"t"}"#,
            &cb,
            Instant::now(),
        )
        .await
        .unwrap();
        let events = events.lock().unwrap();
        let rows: usize = events
            .iter()
            .filter_map(|e| match e {
                QueryStreamEvent::Rows { rows, .. } => Some(rows.len()),
                _ => None,
            })
            .sum();
        assert_eq!(rows, 2);
        assert!(events.iter().any(|e| matches!(
            e,
            QueryStreamEvent::StatementEnd {
                truncated: true,
                ..
            }
        )));
        assert!(matches!(events.last(), Some(QueryStreamEvent::Done { .. })));
        if let QueryStreamEvent::StatementStart { columns, .. } = &events[0] {
            let names: Vec<_> = columns.iter().map(|c| c.name.as_str()).collect();
            assert_eq!(names, vec!["a", "b", "c"]);
        } else {
            panic!("expected statementStart");
        }
    }

    #[test]
    fn uri_omits_credentials() {
        let config = ConnectionConfig {
            id: "m".into(),
            name: "mongo".into(),
            database_type: "mongodb".into(),
            host: Some("127.0.0.1".into()),
            port: Some(27017),
            database: Some("app".into()),
            schema: None,
            username: Some("alice".into()),
            password: Some("s3cret".into()),
            ssl_mode: SslMode::Disable,
            connection_timeout: 5,
            max_pool_size: 5,
            ssh_tunnel: None,
            tunnel_kind: None,
            tunnel_id: None,
            http_proxy_tunnel: None,
            websocket_tunnel: None,
            color_tag: None,
            group: None,
            last_connected_at: None,
            server_version: None,
            options: None,
            read_only: false,
            pinned: false,
        };
        let uri = MongodbDriver::uri(&config).unwrap();
        assert!(!uri.contains("s3cret"), "{uri}");
        assert!(!uri.contains("alice"), "{uri}");
        assert!(uri.starts_with("mongodb://127.0.0.1:27017/"), "{uri}");
    }

    /// Contract test: every command advertised by `command_definitions()` must
    /// have a corresponding dispatch branch in `execute_command()`. Unknown
    /// commands must NOT silently succeed — they must return a clear error.
    #[tokio::test]
    async fn every_definition_has_execute_dispatch() {
        let driver = MongodbDriver::new();
        let handle = ConnectionHandle {
            id: "test".into(),
            pool_id: "test".into(),
        };
        let definitions = driver.command_definitions();
        assert!(!definitions.is_empty(), "must have at least one command");
        for def in &definitions {
            let result = driver
                .execute_command(&handle, &def.id, serde_json::json!({}))
                .await;
            match def.id.as_str() {
                // query_stream goes through the streaming IPC path, not execute_command.
                "query_stream" => {
                    assert!(
                        matches!(result, Err(DriverError::NotSupported(_))),
                        "query_stream via execute_command must return NotSupported, got: {result:?}"
                    );
                }
                // query/execute/catalog need live connections — ConnectionFailed is expected.
                "query" | "execute" | "list_databases" | "list_tables" | "get_table_schema" => {
                    assert!(
                        !matches!(result, Err(DriverError::Unsupported(_))),
                        "command '{}' is defined but execute_command returns Unsupported (no dispatch branch)",
                        def.id
                    );
                }
                "find_documents" | "mutate_document" => {
                    assert!(
                        matches!(result, Err(DriverError::InvalidConfig(_))),
                        "document command '{}' must reject missing fields, got: {result:?}",
                        def.id
                    );
                }
                other => {
                    panic!("command '{other}' is defined but has no contract test expectation");
                }
            }
        }
    }
}

fn json_to_value(v: &serde_json::Value) -> Option<Value> {
    match v {
        serde_json::Value::Null => Some(Value::Null),
        serde_json::Value::Bool(b) => Some(Value::Bool(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(Value::Integer(i))
            } else {
                n.as_f64().map(Value::Float)
            }
        }
        serde_json::Value::String(s) => Some(Value::String(s.clone())),
        other => Some(Value::Json(other.clone())),
    }
}
