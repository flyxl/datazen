//! SQLite driver backed by sqlx SqlitePool.

use crate::structure;

mod backup_ddl;
mod backup_stream;
mod csv_import;
mod er_catalog;
#[cfg(test)]
mod held_relation_proof_tests;
#[path = "parameter_limit.rs"]
mod parameter_limit;
mod read_executor;
#[cfg(any(
    feature = "retained-main-projection",
    feature = "test-retained-read",
    feature = "test-retained-main-plan"
))]
mod retained_main_connection;
#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
mod retained_projection;
#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
mod retained_projection_identity;
#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
mod retained_report;
mod verified_table_read;
#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
pub use retained_projection::{
    preflight_retained_main_integer_column, preflight_retained_main_integer_projection,
    read_retained_main_integer_column, read_retained_main_integer_projection, RetainedIntegerRow,
};
#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
pub use retained_projection_identity::ProjectionMainProof;
#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
pub use retained_report::{open_retained_report, SqliteRetainedReport};
#[cfg(feature = "test-retained-main-plan")]
mod retained_main_plan;
#[cfg(feature = "test-retained-main-plan")]
#[doc(hidden)]
pub use retained_main_plan::{
    SqliteRetainedMainPage, SqliteRetainedMainRead, SqliteRetainedTemporalCell,
    SqliteRetainedTemporalDeclaration,
};
#[cfg(feature = "test-retained-read")]
mod retained_read_fixture;
#[cfg(feature = "test-retained-read")]
#[doc(hidden)]
pub use retained_read_fixture::RetainedReadFixture;
#[cfg(test)]
mod read_executor_tests;
mod schema;
mod statement_ranges;
use async_trait::async_trait;
pub use csv_import::{CsvImportTarget, ImportExecution, ImportFailure, ImportOutcome};
use datazen_driver_api::*;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Column, Executor, Row, Sqlite, SqlitePool, Statement, TypeInfo, ValueRef};
pub use statement_ranges::sqlite_statement_ranges;
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

pub struct SqliteDriver {
    pools: RwLock<HashMap<String, SqlitePool>>,
    parameter_limit: usize,
}

impl SqliteDriver {
    pub fn new() -> Self {
        Self {
            pools: RwLock::new(HashMap::new()),
            parameter_limit: parameter_limit::linked_runtime_limit(),
        }
    }

    fn get_pool<'a>(
        pools: &'a HashMap<String, SqlitePool>,
        handle: &ConnectionHandle,
    ) -> Result<&'a SqlitePool, DriverError> {
        pools
            .get(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Connection pool not found".into()))
    }

    /// Read the actual transaction state on the connection acquired from the owned pool.
    pub(crate) async fn observe_transaction_state(
        &self,
        handle: &ConnectionHandle,
    ) -> Option<(session::TransactionState, bool)> {
        let pool = {
            let pools = self.pools.read().await;
            Self::get_pool(&pools, handle).ok()?.clone()
        };
        let mut connection = pool.acquire().await.ok()?;
        let mut locked = connection.lock_handle().await.ok()?;
        let raw = locked.as_raw_handle().as_ptr();
        // The SQLx handle lock keeps the connection live and its worker idle
        // while SQLite's inspection functions read the connection state.
        let (autocommit, transaction) = unsafe {
            (
                libsqlite3_sys::sqlite3_get_autocommit(raw) != 0,
                libsqlite3_sys::sqlite3_txn_state(raw, std::ptr::null()),
            )
        };
        let state = if autocommit && transaction == libsqlite3_sys::SQLITE_TXN_NONE {
            session::TransactionState::Idle
        } else {
            session::TransactionState::Active
        };
        Some((state, autocommit))
    }

    /// Execute the existing qualified statement verbatim. Fetch rows
    /// incrementally and retain only the publication budget, while still
    /// observing terminal driver errors. This is not a server work limit.
    pub(crate) async fn query_for_publication(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        max_rows: usize,
        target: SqlTarget<'_>,
    ) -> Result<MultiQueryResult, DriverError> {
        use futures_util::TryStreamExt;

        let sql = self.qualified_sql(sql, target);
        let ranges = sqlite_statement_ranges(&sql)?;
        let [range] = ranges.as_slice() else {
            return Err(DriverError::InvalidConfig(
                "Bounded publication requires exactly one SQLite statement".into(),
            ));
        };
        let stmt = sql[range.clone()].trim();
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;
        let start = Instant::now();
        let mut query = sqlx::query(stmt).fetch(pool);
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        let mut truncated = false;
        while let Some(row) = query
            .try_next()
            .await
            .map_err(|error| DriverError::QueryFailed(error.to_string()))?
        {
            if rows.len() >= max_rows {
                truncated = true;
                continue;
            }
            let (metadata, mut decoded) = Self::decode_rows(std::slice::from_ref(&row));
            if columns.is_empty() {
                columns = metadata;
            }
            rows.append(&mut decoded);
        }
        let elapsed = start.elapsed().as_millis() as u64;
        Ok(MultiQueryResult {
            results: vec![StatementResult {
                sql: stmt.to_owned(),
                columns,
                rows,
                rows_affected: None,
                execution_time_ms: elapsed,
                truncated,
            }],
            total_time_ms: elapsed,
        })
    }

    /// Bind `Value` params into a sqlx SQLite query (`?` placeholders).
    fn bind_values<'q>(
        mut query: sqlx::query::Query<'q, Sqlite, sqlx::sqlite::SqliteArguments<'q>>,
        params: &'q [Value],
    ) -> sqlx::query::Query<'q, Sqlite, sqlx::sqlite::SqliteArguments<'q>> {
        for p in params {
            query = match p {
                Value::Null => query.bind(Option::<String>::None),
                Value::Bool(b) => query.bind(*b),
                Value::Integer(i) => query.bind(*i),
                Value::Float(f) => query.bind(*f),
                Value::String(s) | Value::Timestamp(s) => query.bind(s.as_str()),
                Value::Bytes(b) => query.bind(b.as_slice()),
                Value::Json(j) => query.bind(j),
            };
        }
        query
    }

    async fn stream_statement_on(
        connection: &mut sqlx::SqliteConnection,
        stmt: &str,
        limit: Option<u32>,
        index: usize,
        on_event: &QueryStreamCallback,
        track_null: bool,
        cancelled: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(), DriverError> {
        use futures_util::TryStreamExt;
        let (effective_sql, applied_limit) = apply_sqlite_select_limit(stmt, limit);
        let stmt_start = Instant::now();
        let mut stream = sqlx::query(&effective_sql).fetch(&mut *connection);
        let mut batcher = QueryRowBatcher::new(
            Arc::clone(&on_event),
            index,
            stmt.to_string(),
            applied_limit,
        );
        while let Some(row) = stream
            .try_next()
            .await
            .map_err(|e| DriverError::QueryFailed(format!("[{stmt}] {e}")))?
        {
            if cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(DriverError::QueryCancelled);
            }
            if !batcher.started() {
                batcher.start(Self::columns_of_row(&row));
            }
            let decoded = if track_null {
                verified_table_read::decode_physical_row(&row)
            } else {
                Self::decode_rows(std::slice::from_ref(&row))
                    .1
                    .pop()
                    .unwrap_or_default()
            };
            if !batcher.push(decoded) {
                break;
            }
        }
        drop(stream);
        if !batcher.started()
            && stmt
                .trim_start()
                .get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("SELECT"))
        {
            let described = (&mut *connection)
                .describe(&effective_sql)
                .await
                .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
            batcher.start(Self::column_info(described.columns()));
        }
        batcher.finish(stmt_start.elapsed().as_millis() as u64, None);
        Ok(())
    }

    fn columns_of_row(row: &sqlx::sqlite::SqliteRow) -> Vec<ColumnInfo> {
        Self::column_info(row.columns())
    }

    fn column_info(columns: &[sqlx::sqlite::SqliteColumn]) -> Vec<ColumnInfo> {
        columns
            .iter()
            .map(|c| ColumnInfo {
                name: c.name().to_string(),
                data_type: c.type_info().to_string(),
                nullable: true,
            })
            .collect()
    }

    fn decode_rows(rows: &[sqlx::sqlite::SqliteRow]) -> (Vec<ColumnInfo>, Vec<Vec<Option<Value>>>) {
        Self::decode_rows_with_null_provenance(rows, false)
    }

    fn decode_rows_with_null_provenance(
        rows: &[sqlx::sqlite::SqliteRow],
        track: bool,
    ) -> (Vec<ColumnInfo>, Vec<Vec<Option<Value>>>) {
        let columns: Vec<ColumnInfo> = rows.first().map(Self::columns_of_row).unwrap_or_default();

        let result_rows: Vec<Vec<Option<Value>>> =
            rows.iter()
                .map(|row| {
                    row.columns()
                        .iter()
                        .enumerate()
                        .map(|(i, col)| {
                            // A concrete SQLx decoder may yield its zero/empty
                            // value for SQLite NULL. Preserve SQL nullability
                            // before checking the declared or runtime type.
                            let raw = row.try_get_raw(i).ok()?;
                            if raw.is_null() {
                                return track.then_some(Value::Null);
                            }
                            // Untyped projections can carry BLOB values even when
                            // SQLite exposes no declared type for the column.
                            if raw.type_info().name() == "BLOB" {
                                return row.try_get::<Vec<u8>, _>(i).ok().map(Value::Bytes);
                            }
                            let type_name = col.type_info().to_string().to_uppercase();
                            match type_name.as_str() {
                                "INTEGER" | "INT" | "BIGINT" | "SMALLINT" | "TINYINT"
                                | "MEDIUMINT" => row.try_get::<i64, _>(i).ok().map(Value::Integer),
                                "REAL" | "DOUBLE" | "FLOAT" | "NUMERIC" | "DECIMAL" => {
                                    row.try_get::<f64, _>(i).ok().map(Value::Float)
                                }
                                "BOOLEAN" => {
                                    row.try_get::<bool, _>(i).ok().map(Value::Bool).or_else(|| {
                                        row.try_get::<i32, _>(i).ok().map(|v| Value::Bool(v != 0))
                                    })
                                }
                                "BLOB" => row.try_get::<Vec<u8>, _>(i).ok().map(Value::Bytes),
                                _ => row
                                    .try_get::<String, _>(i)
                                    .ok()
                                    .map(Value::String)
                                    .or_else(|| row.try_get::<i64, _>(i).ok().map(Value::Integer))
                                    .or_else(|| row.try_get::<f64, _>(i).ok().map(Value::Float))
                                    .or_else(|| row.try_get::<bool, _>(i).ok().map(Value::Bool)),
                            }
                        })
                        .collect()
                })
                .collect();

        (columns, result_rows)
    }

    async fn query_multi_with_null_provenance(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        limit: Option<u32>,
        track: bool,
    ) -> Result<MultiQueryResult, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;

        Self::query_multi_on(
            &mut read_executor::ReadExecutor::Pool(pool),
            sql,
            limit,
            track,
        )
        .await
    }

    async fn query_multi_on(
        executor: &mut read_executor::ReadExecutor<'_>,
        sql: &str,
        limit: Option<u32>,
        track: bool,
    ) -> Result<MultiQueryResult, DriverError> {
        let total_start = Instant::now();
        let statements: Vec<&str> = sqlite_statement_ranges(sql)?
            .into_iter()
            .map(|range| sql[range].trim())
            .collect();

        let mut results = Vec::new();
        for stmt in statements {
            let start = Instant::now();
            let limited_sql = if let Some(lim) = limit {
                if stmt.to_uppercase().starts_with("SELECT")
                    && !stmt.to_uppercase().contains("LIMIT")
                {
                    format!("{} LIMIT {}", stmt, lim)
                } else {
                    stmt.to_string()
                }
            } else {
                stmt.to_string()
            };

            match executor.fetch_all(sqlx::query(&limited_sql)).await {
                Ok(rows) => {
                    let (mut columns, result_rows) =
                        Self::decode_rows_with_null_provenance(&rows, track);
                    if columns.is_empty() {
                        // An empty rowset still has a projection. Preparing the
                        // statement recovers it without running the SQL again.
                        if let Ok(statement) = executor.prepare(&limited_sql).await {
                            columns = Self::column_info(statement.columns());
                        }
                    }
                    let truncated = limit.map_or(false, |l| result_rows.len() >= l as usize);
                    results.push(StatementResult {
                        sql: stmt.to_string(),
                        columns,
                        rows: result_rows,
                        rows_affected: None,
                        execution_time_ms: start.elapsed().as_millis() as u64,
                        truncated,
                    });
                }
                Err(e) => {
                    return Err(DriverError::QueryFailed(format!("[{stmt}] {e}")));
                }
            }
        }

        Ok(MultiQueryResult {
            results,
            total_time_ms: total_start.elapsed().as_millis() as u64,
        })
    }

    /// Resolve the attached-database name a metadata read targets.
    ///
    /// SQLite addresses a relation as `alias.table`, where the alias is `main`,
    /// `temp`, or an `ATTACH` alias. The explicit `database` argument is
    /// authoritative; a blank argument keeps the previous behavior and falls
    /// back to `main` (a plain single-file connection's only database).
    ///
    /// The one exception is a *filesystem path*. For SQLite a connection
    /// config's `database` field is a file path, and hosts do pass it through as
    /// if it were a catalog name; forwarding it produced
    /// `SELECT name FROM "<path>/test.db".sqlite_master`, which fails with
    /// "no such table" and leaves the schema tree unloadable. A path can never
    /// be an attached alias, so it is rejected here rather than interpolated.
    pub(super) fn effective_database(database: &str) -> &str {
        let database = database.trim();
        if database.is_empty() || Self::looks_like_filesystem_path(database) {
            "main"
        } else {
            database
        }
    }

    /// Whether a metadata target is a file path rather than an attached alias.
    fn looks_like_filesystem_path(name: &str) -> bool {
        if name.contains('/') || name.contains('\\') {
            return true;
        }
        // A bare relative filename (`test.db`) has no separator, so fall back to
        // the conventional SQLite file suffixes. An `ATTACH` alias is an
        // identifier and does not end in one of these.
        const SUFFIXES: [&str; 5] = [".db", ".sqlite", ".sqlite3", ".db3", ".s3db"];
        SUFFIXES
            .iter()
            .any(|s| name.len() > s.len() && name.to_ascii_lowercase().ends_with(s))
    }

    /// Quote an attached-database name so it can be used as a SQLite schema
    /// qualifier (`"aux".sqlite_master`, `PRAGMA "aux".table_info(...)`).
    fn quote_schema(name: &str) -> String {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

fn db_path(config: &ConnectionConfig) -> Result<String, DriverError> {
    config
        .database
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DriverError::ConnectionFailed("SQLite database path is required".into()))
        .map(|s| s.to_string())
}

fn sqlite_file_identity(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    sqlite_existing_file_identity(Path::new(path)).ok()
}

/// Resolve an existing path using the same identity as the connected
/// SQLite main file, including filesystem aliases.
pub fn sqlite_existing_file_identity(path: &Path) -> std::io::Result<String> {
    let file = same_file::Handle::from_path(path)?;
    let mut hasher = FileIdentityHasher::default();
    std::hash::Hash::hash(&file, &mut hasher);
    Ok(serde_json::json!({"driver":"sqlite","fileId":hasher.0}).to_string())
}

#[derive(Default)]
struct FileIdentityHasher(Vec<u8>);

impl std::hash::Hasher for FileIdentityHasher {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
}

#[async_trait]
impl browsing::InlineTableQuery for SqliteDriver {
    async fn query_table_at(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        target: SqlTarget<'_>,
    ) -> Result<MultiQueryResult, DriverError> {
        let mut result = self
            .query_multi_with_null_provenance(handle, &self.qualified_sql(sql, target), None, true)
            .await?;
        // Non-finite REALs on the old grid's JSON path were unavailable,
        // not verified SQL NULLs. Keep that visible/export behavior.
        for cell in result
            .results
            .iter_mut()
            .flat_map(|set| &mut set.rows)
            .flatten()
        {
            if matches!(cell, Some(Value::Float(number)) if !number.is_finite()) {
                *cell = None;
            }
        }
        Ok(result)
    }
}

#[async_trait]
impl DatabaseDriver for SqliteDriver {
    fn inline_table_query(&self) -> Option<&dyn browsing::InlineTableQuery> {
        Some(self)
    }

    fn supports_retained_report(&self) -> bool {
        cfg!(all(
            target_os = "linux",
            feature = "retained-main-projection"
        ))
    }

    #[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
    async fn retain_report_source(
        &self,
        handle: &ConnectionHandle,
        namespace: &str,
    ) -> Result<Box<dyn datazen_driver_api::retained_report::RetainedReportSource>, DriverError>
    {
        let sqlite = crate::SqliteFactory.driver();
        if namespace != "main" || !std::ptr::eq(self, sqlite.as_ref()) {
            return Err(DriverError::NotSupported(
                "The retained report source is unavailable.".into(),
            ));
        }
        Ok(Box::new(
            retained_report::retain_source(sqlite, handle).await?,
        ))
    }

    #[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
    async fn open_retained_report(
        &self,
        handle: &ConnectionHandle,
        observed_namespace: &str,
    ) -> Result<Box<dyn datazen_driver_api::retained_report::RetainedReportRead>, DriverError> {
        let sqlite = crate::SqliteFactory.driver();
        if !std::ptr::eq(self, sqlite.as_ref()) {
            return Err(DriverError::NotSupported(
                "The retained report source is unavailable.".into(),
            ));
        }
        let result =
            retained_report::open_retained_report(sqlite, handle, observed_namespace).await?;
        Ok(Box::new(result))
    }

    /// A SQLite config's `database` is the file: the location, not a namespace.
    /// Endpoint identity must keep the path — the observed namespace is the
    /// synthetic `main` for every file, which would make two files one endpoint.
    fn database_names_location(&self) -> bool {
        true
    }

    /// This driver's own dialect SQL for the shared schema-object commands.
    fn schema_object_sql(
        &self,
    ) -> Option<std::sync::Arc<dyn datazen_driver_api::schema_object_sql::SchemaObjectSql>> {
        Some(std::sync::Arc::new(crate::SqliteSchemaObjectSql))
    }

    fn supports_bound_writes(&self) -> bool {
        true
    }

    fn supports_binary_resource_writes(&self) -> bool {
        true
    }

    /// The raw `WHERE` filter (DBR-04): a validated boolean fragment spliced
    /// into the `WHERE` of the host-built read. SQLite's expression grammar
    /// covers everything the validator lets through, so the channel is open.
    fn supports_raw_where_filter(&self) -> bool {
        true
    }

    fn raw_where_preview_dialect(&self) -> Option<&'static dyn sqlparser::dialect::Dialect> {
        Some(&sqlparser::dialect::SQLiteDialect {})
    }

    /// The staged write expressions this driver renders natively (DBR-05).
    /// SQLite's `CURRENT_TIMESTAMP` is the UTC wall clock — the one time
    /// source the dialect itself provides.
    fn native_write_expression_sql(&self, _expression: WriteExpression) -> Option<&'static str> {
        Some("CURRENT_TIMESTAMP")
    }

    fn sql_literal_dialect(&self) -> Option<SqlLiteralDialect> {
        Some(SqlLiteralDialect::Sqlite)
    }

    /// SQLite has no implicit LIKE escape. Keep Contains/StartsWith/EndsWith
    /// literal for both row reads and previews, while explicit LIKE remains
    /// a pattern operator and does not use this pair.
    fn like_pattern_escape(&self) -> Option<char> {
        Some('!')
    }

    fn like_escape_clause(&self, escape_char: char) -> Option<&'static str> {
        (escape_char == '!').then_some(" ESCAPE '!'")
    }

    fn max_bound_parameters(&self) -> usize {
        self.parameter_limit
    }

    fn migration_renderer(
        &self,
    ) -> Option<std::sync::Arc<dyn datazen_driver_api::MigrationRenderer>> {
        Some(std::sync::Arc::new(super::SqliteMigrationRenderer))
    }

    fn migration_capabilities(
        &self,
    ) -> Option<std::sync::Arc<dyn datazen_driver_api::MigrationCapabilities>> {
        Some(std::sync::Arc::new(super::SqliteMigrationCapabilities))
    }

    fn type_normalizer(&self) -> Option<std::sync::Arc<dyn datazen_driver_api::TypeNormalizer>> {
        Some(std::sync::Arc::new(super::SqliteTypeNormalizer))
    }
    fn driver_type(&self) -> DatabaseType {
        "sqlite".to_string()
    }

    async fn physical_database_identity(
        &self,
        handle: &ConnectionHandle,
        _database: &str,
    ) -> Result<Option<String>, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;
        let rows = sqlx::query("PRAGMA database_list")
            .fetch_all(pool)
            .await
            .map_err(|error| DriverError::QueryFailed(error.to_string()))?;
        let main_file = rows.iter().find_map(|row| {
            let name = row.try_get::<String, _>("name").ok()?;
            (name == "main")
                .then(|| row.try_get::<String, _>("file").ok())
                .flatten()
        });
        Ok(main_file
            .as_deref()
            .and_then(|path| sqlite_existing_file_identity(Path::new(path)).ok()))
    }

    fn ddl_atomicity(&self) -> DdlAtomicity {
        DdlAtomicity::Transactional
    }

    fn supports_keyset_pagination(&self) -> bool {
        true
    }

    /// The seek condition for one page boundary.
    ///
    /// SQLite gets the **portable** lexicographic expansion —
    /// `a > 1 OR (a = 1 AND b > 2)` — and says so explicitly rather than
    /// inheriting the "not opted in" default of `None`. Row-value comparison
    /// does exist (3.15+), but the analyser only turns a row value into an
    /// index range when the whole row runs one way, while each disjunct here
    /// is already an index range of its own.
    fn keyset_predicate_sql(
        &self,
        order_columns: &[(String, bool)],
        boundary: &[(String, Value)],
    ) -> Option<String> {
        datazen_driver_api::keyset::lexicographic_seek_predicate(self, order_columns, boundary)
    }

    fn sync_family(&self) -> String {
        "sqlite".into()
    }

    fn query_editor(&self) -> Option<&'static datazen_driver_api::query_editor::QueryEditor> {
        use datazen_driver_api::query_editor::{QueryEditor, ScriptValidation};
        Some(&QueryEditor {
            implicit_database: Some("main"),
            split: |sql| {
                let ranges = sqlite_statement_ranges(sql)
                    .map_err(|_| "The SQLite script is not complete.")?;
                Ok(ranges
                    .into_iter()
                    .map(|r| sql[r].trim().to_owned())
                    .collect())
            },
            validation: ScriptValidation::Select,
            count_error: "Enter 2 to 20 SQLite SELECT statements.",
            statement_error: "The SQLite script may contain only SELECT statements.",
            accepts_column_target: |_, _| true,
            bound_columns: true,
        })
    }

    fn truncate_table_sql(&self, schema: &str, table: &str) -> String {
        format!(
            "DELETE FROM {}.{}",
            self.quote_ident(schema),
            self.quote_ident(table)
        )
    }

    fn dialect_notes(&self) -> Option<String> {
        Some(
            "SQLite uses LIMIT/OFFSET for pagination, GLOB for case-sensitive pattern \
             matching, || for string concatenation, has limited ALTER TABLE (no DROP COLUMN \
             before 3.35.0, no ALTER COLUMN), no separate ENUM type (use CHECK constraints), \
             STRICT tables enforce column types, ROWID as implicit auto-increment primary key, \
             and all DDL runs within transactions."
                .into(),
        )
    }

    fn exact_table_read_relation(
        &self,
        table: &str,
        target: datazen_driver_api::SqlTarget<'_>,
    ) -> Result<String, DriverError> {
        let database = target
            .database()
            .filter(|database| {
                Some(*database) == target.database
                    && Self::effective_database(database) == *database
            })
            .ok_or_else(|| {
                DriverError::InvalidConfig(
                    "Exact SQLite table read requires a literal selected catalog alias.".into(),
                )
            })?;
        if target.schema.is_some() || table.is_empty() {
            return Err(DriverError::InvalidConfig(
                "Exact SQLite table read requires a catalog and table, not a schema.".into(),
            ));
        }
        // Even main and temp must be explicit here. F7's general implicit
        // defaults remain unchanged for user-authored SQL.
        Ok(format!(
            "{}.{}",
            Self::quote_schema(database),
            self.quote_ident(table)
        ))
    }

    /// F7: qualify unqualified table references with the ATTACH alias
    /// (`"alias"."t"`). A DataZen SQLite connection is a single file
    /// (`main`), so this is a no-op unless the caller targets an explicit
    /// non-`main` database — i.e. a session where that database was
    /// `ATTACH`ed under the same alias; see `sql_execution::target::qualify_sql`.
    /// Parse failures pass SQL through unchanged.
    fn qualify_sql_target(
        &self,
        sql: &str,
        database: Option<&str>,
        schema: Option<&str>,
    ) -> Option<String> {
        Some(crate::sql_target::qualify_sql(sql, database, schema))
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<ServerInfo, DriverError> {
        let path = db_path(config)?;
        let url = format!("sqlite:{}", path);
        let timeout = Duration::from_secs(config.connection_timeout as u64);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .acquire_timeout(timeout)
            .connect(&url)
            .await
            .map_err(|e| DriverError::ConnectionFailed(e.to_string()))?;

        let result = sqlx::query("SELECT sqlite_version()")
            .fetch_one(&pool)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()));

        pool.close().await;

        let row = result?;
        let version: String = row.try_get(0).unwrap_or_default();
        Ok(ServerInfo {
            server_version: version,
            server_type: "SQLite".into(),
        })
    }

    async fn connect(&self, config: &ConnectionConfig) -> Result<ConnectionHandle, DriverError> {
        let path = db_path(config)?;
        let url = format!("sqlite:{}", path);
        let timeout = Duration::from_secs(config.connection_timeout as u64);
        let pool_id = format!("sqlite_{}", uuid::Uuid::new_v4());
        let options = SqliteConnectOptions::from_str(&url)
            .map_err(|error| DriverError::ConnectionFailed(error.to_string()))?;
        let options = if config.read_only {
            options.read_only(true).create_if_missing(false)
        } else {
            options
        };

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .acquire_timeout(timeout)
            .connect_with(options)
            .await
            .map_err(|e| DriverError::ConnectionFailed(e.to_string()))?;

        // Changing the journal mode is itself a write. Catalog previews and
        // read-only profiles must not change the file merely by opening it.
        if !config.read_only {
            sqlx::query("PRAGMA journal_mode=WAL")
                .execute(&pool)
                .await
                .ok();
        }

        let mut pools = self.pools.write().await;
        pools.insert(pool_id.clone(), pool);

        Ok(ConnectionHandle {
            id: pool_id.clone(),
            pool_id,
        })
    }

    async fn disconnect(&self, handle: ConnectionHandle) -> Result<(), DriverError> {
        let mut pools = self.pools.write().await;
        if let Some(pool) = pools.remove(&handle.pool_id) {
            pool.close().await;
        }
        Ok(())
    }

    async fn get_databases(&self, _handle: &ConnectionHandle) -> Result<Vec<String>, DriverError> {
        Ok(vec!["main".into()])
    }

    async fn dump_database_with_progress(
        &self,
        handle: &ConnectionHandle,
        database: &str,
        opts: &BackupDumpOptions,
        on_progress: &mut (dyn FnMut(DumpProgress) + Send),
    ) -> Result<String, DriverError> {
        if opts.create_database {
            return Err(DriverError::NotSupported(
                "Backup option 'create' (CREATE DATABASE) is not supported for this driver".into(),
            ));
        }
        let secondary = if opts.data_only {
            None
        } else {
            Some(self.read_backup_secondary_ddl(handle, database).await?)
        };
        datazen_driver_api::sql_dump::dump_sql_database_with_verified_secondary_ddl(
            self,
            handle,
            database,
            opts,
            on_progress,
            secondary,
        )
        .await
    }

    async fn get_tables(
        &self,
        handle: &ConnectionHandle,
        database: &str,
        schema: Option<&str>,
    ) -> Result<Vec<TableInfo>, DriverError> {
        // SQLite has no schema level: any schema argument is a caller bug.
        validate_schema_target(self, database, schema, SchemaScope::AnySchema)?;
        // The attached-database name comes from the explicit argument instead
        // of a hard-coded `main`/session state; blank falls back to `main`.
        let catalog = Self::quote_schema(Self::effective_database(database));
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;

        let rows = sqlx::query(&format!(
            r#"
            SELECT name, type FROM {catalog}.sqlite_master
            WHERE type IN ('table', 'view') AND substr(name, 1, 7) COLLATE NOCASE <> 'sqlite_'
            ORDER BY name
            "#
        ))
        .fetch_all(pool)
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

        let tables: Vec<TableInfo> = rows
            .iter()
            .map(|row| {
                let name: String = row.get(0);
                let kind: String = row.get(1);
                let table_type = match kind.as_str() {
                    "view" => TableType::View,
                    _ => TableType::Table,
                };
                TableInfo {
                    name,
                    schema: None,
                    table_type,
                    row_count: None,
                }
            })
            .collect();

        Ok(tables)
    }

    /// W8 刀3e-1 (driver origin write-back contract): this driver opts into
    /// the result-origin contract. The shared reader parses the statement
    /// (GenericDialect also accepts the double-quoted spellings this dialect
    /// allows) and this driver's own catalog — `get_tables` over
    /// `sqlite_master` — confirms whether the named relation is a base table
    /// or a view. A catalog that cannot be read leaves the kind unknown,
    /// which the host treats as read-only; the verdict never guesses.
    async fn describe_result_origin(
        &self,
        handle: &ConnectionHandle,
        target: SqlTarget<'_>,
        result_columns: &[String],
        sql: &str,
    ) -> Result<ResultOrigin, DriverError> {
        datazen_driver_api::result_origin::describe_result_origin_with_catalog(
            self,
            handle,
            target,
            result_columns,
            sql,
        )
        .await
    }

    async fn get_table_schema(
        &self,
        handle: &ConnectionHandle,
        table: &str,
        database: &str,
        schema: Option<&str>,
    ) -> Result<TableSchema, DriverError> {
        schema::get_table_schema(self, handle, table, database, schema).await
    }
    async fn read_er_catalog(
        &self,
        handle: &ConnectionHandle,
        database: &str,
        schema: Option<&str>,
        tables: &[String],
    ) -> Result<Vec<ErTableMetadata>, DriverError> {
        er_catalog::read(self, handle, database, schema, tables).await
    }

    async fn query(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
    ) -> Result<QueryResult, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;

        let start = Instant::now();
        let rows = sqlx::query(sql)
            .fetch_all(pool)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

        let (columns, result_rows) = Self::decode_rows(&rows);
        Ok(QueryResult {
            columns,
            rows: result_rows,
            rows_affected: None,
            execution_time_ms: start.elapsed().as_millis() as u64,
        })
    }

    async fn query_multi(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        limit: Option<u32>,
    ) -> Result<MultiQueryResult, DriverError> {
        self.query_multi_with_null_provenance(handle, sql, limit, false)
            .await
    }

    fn supports_verified_table_reads(&self) -> bool {
        true
    }

    async fn stream_verified_table_read(
        &self,
        handle: &ConnectionHandle,
        read: datazen_driver_api::verified_table_read::VerifiedTableRead<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), DriverError> {
        verified_table_read::stream(self, handle, read, callback).await
    }

    async fn query_stream(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        limit: Option<u32>,
        on_event: QueryStreamCallback,
    ) -> Result<(), DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;
        let total_start = Instant::now();
        let statements: Vec<&str> = sqlite_statement_ranges(sql)?
            .into_iter()
            .map(|range| sql[range].trim())
            .collect();

        if statements.is_empty() {
            on_event(QueryStreamEvent::Done { total_time_ms: 0 });
            return Ok(());
        }

        for (index, stmt) in statements.iter().enumerate() {
            let mut connection = pool
                .acquire()
                .await
                .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
            Self::stream_statement_on(&mut connection, stmt, limit, index, &on_event, false, None)
                .await?;
        }

        on_event(QueryStreamEvent::Done {
            total_time_ms: total_start.elapsed().as_millis() as u64,
        });
        Ok(())
    }

    async fn query_with_params(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        params: &[Value],
    ) -> Result<QueryResult, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;

        let start = Instant::now();
        let rows = Self::bind_values(sqlx::query(sql), params)
            .fetch_all(pool)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

        let (columns, result_rows) = Self::decode_rows(&rows);
        Ok(QueryResult {
            columns,
            rows: result_rows,
            rows_affected: None,
            execution_time_ms: start.elapsed().as_millis() as u64,
        })
    }

    fn parameter_placeholder(
        &self,
        _index: usize,
        _data_type: Option<&str>,
    ) -> Result<String, DriverError> {
        Ok("?".to_string())
    }

    async fn execute_with_params(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
        params: &[Value],
    ) -> Result<u64, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;
        let result = Self::bind_values(sqlx::query(sql), params)
            .execute(pool)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
        Ok(result.rows_affected())
    }

    async fn execute(&self, handle: &ConnectionHandle, sql: &str) -> Result<u64, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;

        let result = sqlx::query(sql)
            .execute(pool)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

        Ok(result.rows_affected())
    }

    async fn begin_transaction(
        &self,
        handle: &ConnectionHandle,
    ) -> Result<TransactionHandle, DriverError> {
        self.execute(handle, "BEGIN").await?;
        Ok(TransactionHandle {
            id: format!("sqlite_tx_{}", uuid::Uuid::new_v4()),
            connection_id: handle.id.clone(),
        })
    }

    async fn commit(&self, tx: TransactionHandle) -> Result<(), DriverError> {
        // SQLite connect() uses the same value for handle.id and handle.pool_id.
        let handle = ConnectionHandle {
            id: tx.connection_id.clone(),
            pool_id: tx.connection_id,
        };
        self.execute(&handle, "COMMIT").await?;
        Ok(())
    }

    async fn rollback(&self, tx: TransactionHandle) -> Result<(), DriverError> {
        let handle = ConnectionHandle {
            id: tx.connection_id.clone(),
            pool_id: tx.connection_id,
        };
        self.execute(&handle, "ROLLBACK").await?;
        Ok(())
    }

    async fn validate_schema_migration_plan(
        &self,
        handle: &ConnectionHandle,
        target: SqlTarget<'_>,
        expected_target_schemas: &[TableSchema],
    ) -> Result<(), DriverError> {
        if expected_target_schemas.is_empty() {
            return Err(DriverError::TransactionError(
                "SQLite reviewed rebuild is missing its target schema snapshot".into(),
            ));
        }
        let database = target.database().unwrap_or("main");
        for expected in expected_target_schemas {
            let current = self
                .get_table_schema(handle, &expected.table_name, database, target.schema())
                .await?;
            if current != *expected {
                return Err(DriverError::TransactionError(format!(
                    "SQLite table `{}` changed since the schema comparison was reviewed; refresh the comparison and review the new plan",
                    expected.table_name
                )));
            }
        }
        Ok(())
    }

    async fn validate_schema_migration(
        &self,
        handle: &ConnectionHandle,
        target: SqlTarget<'_>,
    ) -> Result<(), DriverError> {
        let requested_database = target.database().unwrap_or("main");
        let databases = self.query(handle, "PRAGMA database_list").await?;
        let mut selected_database = None;
        for row in databases.rows {
            let name = row.get(1).and_then(|value| match value {
                Some(Value::String(value)) => Some(value.as_str()),
                _ => None,
            });
            let file = row.get(2).and_then(|value| match value {
                Some(Value::String(value)) => Some(value.as_str()),
                _ => None,
            });
            if name == Some(requested_database) || file == Some(requested_database) {
                selected_database = name.map(str::to_owned);
                break;
            }
        }
        let selected_database = selected_database.unwrap_or_else(|| "main".into());
        let catalog = Self::quote_schema(&selected_database);
        let violations = self
            .query(handle, &format!("PRAGMA {catalog}.foreign_key_check"))
            .await?;
        if !violations.rows.is_empty() {
            return Err(DriverError::TransactionError(format!(
                "SQLite rebuild left {} foreign-key violation(s); transaction must roll back",
                violations.rows.len()
            )));
        }
        Ok(())
    }

    async fn explain(
        &self,
        handle: &ConnectionHandle,
        sql: &str,
    ) -> Result<ExplainResult, DriverError> {
        let explain_sql = format!("EXPLAIN QUERY PLAN {}", sql);
        let result = self.query(handle, &explain_sql).await?;

        let plan_lines: Vec<String> = result
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .filter_map(|v| {
                        v.as_ref().map(|val| match val {
                            Value::String(s) => s.clone(),
                            Value::Integer(n) => n.to_string(),
                            _ => format!("{:?}", val),
                        })
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .collect();

        Ok(ExplainResult {
            plan_text: plan_lines.join("\n"),
            plan_json: None,
            plan_tree: None,
            total_cost: None,
            estimated_rows: None,
        })
    }

    async fn cancel_query(&self, _handle: &ConnectionHandle) -> Result<(), DriverError> {
        // There is no session-wide statement to interrupt here: the pool holds a
        // single in-process connection and no execution is registered against
        // it, so claiming success would invent a cancellation that never
        // happened. Say so instead — a fail-closed default must never stay
        // broken.
        Err(DriverError::Unsupported(
            "sqlite has no session-wide query cancellation; cancel the statement from the caller that owns it"
                .into(),
        ))
    }

    async fn get_server_info(&self, handle: &ConnectionHandle) -> Result<ServerInfo, DriverError> {
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;
        let row = sqlx::query("SELECT sqlite_version()")
            .fetch_one(pool)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
        let version: String = row.try_get(0).unwrap_or_default();
        Ok(ServerInfo {
            server_version: version,
            server_type: "SQLite".to_string(),
        })
    }

    async fn structure_capabilities(
        &self,
        _handle: &ConnectionHandle,
    ) -> Result<StructureCapabilities, DriverError> {
        Ok(structure::capabilities(&self.driver_type()))
    }

    async fn plan_structure_changes(
        &self,
        _handle: &ConnectionHandle,
        request: &StructureChangeRequest,
    ) -> Result<StructureChangePlan, DriverError> {
        let caps = structure::capabilities(&self.driver_type());
        structure::plan_changes(request, &caps)
    }

    fn command_definitions(&self) -> Vec<DriverCommandDefinition> {
        let mut cmds = vec![
            query_command_definition(),
            execute_command_definition(),
            query_stream_command_definition(),
            datazen_driver_api::sql_dump::stream::command_definition(),
        ];
        cmds.extend(schema_catalog_command_definitions());
        cmds.extend(schema_object_command_definitions());
        cmds.extend(crate::adb::adb_command_definitions());
        cmds
    }

    async fn execute_command(
        &self,
        handle: &ConnectionHandle,
        command: &str,
        input: serde_json::Value,
    ) -> Result<CommandResult, DriverError> {
        if command == "query"
            && input.get(VERIFIED_SQL_NULLS).and_then(|v| v.as_bool()) == Some(true)
        {
            let (sql, target) = sql_input_with_target(&input, command)?;
            let limit = input
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|v| v.min(u32::MAX as u64) as u32);
            let sql = self.qualified_sql(&sql, target);
            let result = self
                .query_multi_with_null_provenance(handle, &sql, limit, true)
                .await?;
            let mut data = serde_json::to_value(&result)
                .map_err(|_| DriverError::QueryFailed("failed to serialize query result".into()))?;
            if let Some(items) = data
                .get_mut("results")
                .and_then(serde_json::Value::as_array_mut)
            {
                for (item, statement) in items.iter_mut().zip(&result.results) {
                    let mask: Vec<Vec<bool>> = statement
                        .rows
                        .iter()
                        .map(|row| {
                            row.iter()
                                .map(|cell| matches!(cell, Some(Value::Null)))
                                .collect()
                        })
                        .collect();
                    if mask.iter().flatten().any(|confirmed| *confirmed) {
                        item[VERIFIED_SQL_NULLS] = serde_json::json!(mask);
                    }
                }
            }
            return Ok(CommandResult::new(data));
        }
        match execute_standard_sql_command(self, handle, command, input.clone()).await {
            Err(DriverError::Unsupported(_)) => {}
            other => return other,
        }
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
        // ADB helpers are unbound: they never touch a connection pool, so the
        // (possibly empty) handle is irrelevant to them.
        if crate::adb::is_adb_command(command) {
            return crate::adb::execute_adb_command(command, &input).await;
        }
        Err(DriverError::Unsupported(format!(
            "unsupported driver command: {command}"
        )))
    }
}

fn apply_sqlite_select_limit(stmt: &str, limit: Option<u32>) -> (String, Option<u32>) {
    let Some(lim) = limit else {
        return (stmt.to_string(), None);
    };
    let trimmed = stmt.trim();
    let upper = trimmed.to_ascii_uppercase();
    let is_select = upper.starts_with("SELECT") || upper.starts_with("WITH");
    if !is_select {
        return (stmt.to_string(), None);
    }
    if upper.split_whitespace().any(|w| w == "LIMIT") {
        return (stmt.to_string(), Some(lim));
    }
    (format!("{trimmed} LIMIT {}", lim + 1), Some(lim))
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_driver_api::DatabaseDriver;

    #[test]
    fn editor_uses_complete_statement_ranges_and_opaque_table_names() {
        let editor = SqliteDriver::new().query_editor().unwrap();
        assert_eq!(editor.implicit_database, Some("main"));
        assert_eq!((editor.split)("SELECT ';'; SELECT 2;").unwrap().len(), 2);
        assert!((editor.split)("SELECT 'incomplete;").is_err());
        assert!((editor.accepts_column_target)(Some("main"), "one.table"));
        assert!(editor.bound_columns);
    }

    #[test]
    fn truncate_uses_delete_with_quoted_identifiers() {
        let driver = SqliteDriver::new();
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
    fn test_tester_ddl_atomicity_is_transactional() {
        assert_eq!(
            SqliteDriver::new().ddl_atomicity(),
            DdlAtomicity::Transactional
        );
    }

    #[tokio::test]
    async fn query_preserves_null_empty_text_and_zero_as_distinct_values() {
        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(":memory:")).await.unwrap();
        let result = driver
            .query(
                &handle,
                concat!(
                    "SELECT CAST(NULL AS TEXT) AS absent_text, '' AS empty_text, ",
                    "CAST(NULL AS INTEGER) AS absent_integer, 0 AS zero",
                ),
            )
            .await
            .unwrap();
        assert_eq!(
            result.rows,
            vec![vec![
                None,
                Some(Value::String(String::new())),
                None,
                Some(Value::Integer(0)),
            ]]
        );
        driver.disconnect(handle).await.unwrap();
    }

    #[tokio::test]
    async fn empty_query_keeps_its_projection() {
        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(":memory:")).await.unwrap();
        let result = driver
            .query_multi(
                &handle,
                "SELECT 'sample' AS projected WHERE 1 = 0",
                Some(1000),
            )
            .await
            .unwrap();
        let statement = &result.results[0];
        assert!(statement.rows.is_empty());
        assert_eq!(statement.columns[0].name, "projected");
        driver.disconnect(handle).await.unwrap();
    }

    #[tokio::test]
    async fn native_sql_null_sidecar_is_opt_in_and_uses_original_rows() {
        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(":memory:")).await.unwrap();
        let input = serde_json::json!({
            "sql": "SELECT 2 AS count; SELECT CAST(NULL AS TEXT), '', CAST(X'FF' AS TEXT), X'FF'"
        });
        let legacy = driver
            .execute_command(&handle, "query", input.clone())
            .await
            .unwrap()
            .data;
        let mut opted_in = input;
        opted_in[VERIFIED_SQL_NULLS] = serde_json::Value::Bool(true);
        let mut explicit = driver
            .execute_command(&handle, "query", opted_in)
            .await
            .unwrap()
            .data;
        assert!(legacy["results"][1].get(VERIFIED_SQL_NULLS).is_none());
        assert!(explicit["results"][0].get(VERIFIED_SQL_NULLS).is_none());
        let statement = explicit["results"][1].as_object_mut().unwrap();
        let mask = statement.remove(VERIFIED_SQL_NULLS).unwrap();
        assert_eq!(mask, serde_json::json!([[true, false, false, false]]));
        assert_eq!(
            explicit["results"][1]["rows"],
            serde_json::json!([[null, "", null, [255]]])
        );
        for index in 0..2 {
            assert_eq!(
                explicit["results"][index]["rows"],
                legacy["results"][index]["rows"]
            );
            assert_eq!(
                explicit["results"][index]["columns"],
                legacy["results"][index]["columns"]
            );
        }
        driver.disconnect(handle).await.unwrap();
    }

    #[tokio::test]
    async fn sqlite_file_aliases_share_a_physical_database_identity() {
        let dir =
            std::env::temp_dir().join(format!("datazen-sqlite-identity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.db");
        let alias_path = dir.join(".").join("app.db");
        std::fs::File::create(&path).unwrap();
        let driver = SqliteDriver::new();
        let first = driver
            .connect(&test_config(&path.to_string_lossy()))
            .await
            .unwrap();
        let second = driver
            .connect(&test_config(&alias_path.to_string_lossy()))
            .await
            .unwrap();

        let first_identity = driver.physical_database_identity(&first, "").await.unwrap();
        let second_identity = driver
            .physical_database_identity(&second, "")
            .await
            .unwrap();
        assert!(first_identity.is_some());
        assert_eq!(first_identity, second_identity);

        driver.disconnect(first).await.unwrap();
        driver.disconnect(second).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn sqlite_hard_links_share_a_physical_database_identity() {
        let dir =
            std::env::temp_dir().join(format!("datazen-sqlite-hardlink-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.db");
        let hard_link = dir.join("app-hard-link.db");
        std::fs::File::create(&path).unwrap();
        std::fs::hard_link(&path, &hard_link).unwrap();
        let driver = SqliteDriver::new();
        let first = driver
            .connect(&test_config(&path.to_string_lossy()))
            .await
            .unwrap();
        let second = driver
            .connect(&test_config(&hard_link.to_string_lossy()))
            .await
            .unwrap();

        let first_identity = driver.physical_database_identity(&first, "").await.unwrap();
        let second_identity = driver
            .physical_database_identity(&second, "")
            .await
            .unwrap();
        assert_eq!(first_identity, second_identity);

        driver.disconnect(first).await.unwrap();
        driver.disconnect(second).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_sqlite_select_limit_none_does_not_rewrite() {
        let (sql, cap) = apply_sqlite_select_limit("SELECT * FROM t", None);
        assert_eq!(sql, "SELECT * FROM t");
        assert_eq!(cap, None);
    }

    #[test]
    fn apply_sqlite_select_limit_appends_plus_one() {
        let (sql, cap) = apply_sqlite_select_limit("SELECT * FROM t", Some(10));
        assert_eq!(sql, "SELECT * FROM t LIMIT 11");
        assert_eq!(cap, Some(10));
    }

    #[test]
    fn apply_sqlite_select_limit_keeps_existing_limit_and_skips_dml() {
        let (sql, cap) = apply_sqlite_select_limit("SELECT * FROM t LIMIT 3", Some(10));
        assert_eq!(sql, "SELECT * FROM t LIMIT 3");
        assert_eq!(cap, Some(10));
        let (sql, cap) = apply_sqlite_select_limit("INSERT INTO t VALUES (1)", Some(10));
        assert_eq!(sql, "INSERT INTO t VALUES (1)");
        assert_eq!(cap, None);
        let (sql, cap) = apply_sqlite_select_limit("WITH x AS (SELECT 1) SELECT * FROM x", Some(2));
        assert_eq!(sql, "WITH x AS (SELECT 1) SELECT * FROM x LIMIT 3");
        assert_eq!(cap, Some(2));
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

    fn stream_row_count(events: &[QueryStreamEvent]) -> usize {
        events
            .iter()
            .filter_map(|e| match e {
                QueryStreamEvent::Rows { rows, .. } => Some(rows.len()),
                _ => None,
            })
            .sum()
    }

    #[tokio::test]
    async fn query_stream_limits_and_batches_independently() {
        let dir =
            std::env::temp_dir().join(format!("datazen-sqlite-stream-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stream.db");
        let path_str = path.to_string_lossy().to_string();
        std::fs::File::create(&path).unwrap();

        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(&path_str)).await.unwrap();
        driver
            .execute(&handle, "CREATE TABLE t (id INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 600)
                 INSERT INTO t SELECT x FROM c",
            )
            .await
            .unwrap();

        let (cb, events) = collect_events();
        driver
            .query_stream(&handle, "SELECT id FROM t ORDER BY id", Some(7), cb)
            .await
            .unwrap();
        {
            let events = events.lock().unwrap();
            assert_eq!(stream_row_count(&events), 7);
            assert!(events.iter().any(|e| matches!(
                e,
                QueryStreamEvent::StatementEnd {
                    truncated: true,
                    ..
                }
            )));
        }

        let (cb, events) = collect_events();
        driver
            .query_stream(&handle, "SELECT id FROM t ORDER BY id", None, cb)
            .await
            .unwrap();
        {
            let events = events.lock().unwrap();
            assert_eq!(stream_row_count(&events), 600);
            let chunks = events
                .iter()
                .filter(|e| matches!(e, QueryStreamEvent::Rows { .. }))
                .count();
            assert!(chunks >= 2);
        }

        let (cb, events) = collect_events();
        driver
            .query_stream(
                &handle,
                "SELECT id AS actual_header FROM main.t WHERE id = -1",
                None,
                cb,
            )
            .await
            .unwrap();
        {
            let events = events.lock().unwrap();
            assert_eq!(stream_row_count(&events), 0);
            assert!(
                matches!(events.first(), Some(QueryStreamEvent::StatementStart { columns, .. }) if columns.len() == 1 && columns[0].name == "actual_header")
            );
            assert!(events.iter().any(|event| matches!(
                event,
                QueryStreamEvent::StatementEnd {
                    truncated: false,
                    ..
                }
            )));
        }

        let (cb, events) = collect_events();
        driver.query_stream(&handle, "   ", None, cb).await.unwrap();
        assert!(matches!(
            events.lock().unwrap().as_slice(),
            [QueryStreamEvent::Done { total_time_ms: 0 }]
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    pub(super) fn test_config(path: &str) -> ConnectionConfig {
        ConnectionConfig {
            id: "sqlite-test".into(),
            name: "test".into(),
            database_type: "sqlite".into(),
            host: None,
            port: None,
            database: Some(path.into()),
            schema: None,
            username: None,
            password: None,
            ssl_mode: SslMode::Prefer,
            connection_timeout: 30,
            max_pool_size: 10,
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
        }
    }

    #[tokio::test]
    async fn observes_untracked_transactions_before_allowing_close() {
        use datazen_driver_api::session::TransactionState;

        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(":memory:")).await.unwrap();
        assert_eq!(
            driver.observe_transaction_state(&handle).await,
            Some((TransactionState::Idle, true))
        );
        driver.execute(&handle, "BEGIN").await.unwrap();
        assert_eq!(
            driver.observe_transaction_state(&handle).await,
            Some((TransactionState::Active, false))
        );
        driver.execute(&handle, "ROLLBACK").await.unwrap();
        assert_eq!(
            driver.observe_transaction_state(&handle).await,
            Some((TransactionState::Idle, true))
        );
        driver.disconnect(handle).await.unwrap();
    }

    #[tokio::test]
    async fn commit_and_rollback_end_transaction() {
        let dir = std::env::temp_dir().join(format!("datazen-sqlite-tx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tx.db");
        let path_str = path.to_string_lossy().to_string();
        // Ensure the file exists so sqlx can open it without mode=rwc quirks.
        std::fs::File::create(&path).unwrap();

        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(&path_str)).await.unwrap();

        driver
            .execute(&handle, "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)")
            .await
            .unwrap();

        let tx = driver.begin_transaction(&handle).await.unwrap();
        driver
            .execute(&handle, "INSERT INTO t (v) VALUES ('a')")
            .await
            .unwrap();
        driver.rollback(tx).await.unwrap();

        let after_rollback = driver
            .query(&handle, "SELECT COUNT(*) FROM t")
            .await
            .unwrap();
        match &after_rollback.rows[0][0] {
            Some(Value::Integer(0)) => {}
            other => panic!("rollback should discard insert, got {other:?}"),
        }

        let tx = driver.begin_transaction(&handle).await.unwrap();
        driver
            .execute(&handle, "INSERT INTO t (v) VALUES ('b')")
            .await
            .unwrap();
        driver.commit(tx).await.unwrap();

        let after_commit = driver
            .query(&handle, "SELECT COUNT(*) FROM t")
            .await
            .unwrap();
        match &after_commit.rows[0][0] {
            Some(Value::Integer(1)) => {}
            other => panic!("commit should persist insert, got {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bind_values_accepts_all_value_variants() {
        let params = [
            Value::Null,
            Value::Bool(true),
            Value::Integer(42),
            Value::Float(1.5),
            Value::String("hi".into()),
            Value::Timestamp("2024-01-01T00:00:00Z".into()),
            Value::Bytes(vec![1, 2, 3]),
            Value::Json(serde_json::json!({"a": 1})),
        ];
        let _q = SqliteDriver::bind_values(sqlx::query("SELECT ?, ?, ?, ?, ?, ?, ?, ?"), &params);
    }

    #[tokio::test]
    async fn query_with_params_binds_values() {
        let dir =
            std::env::temp_dir().join(format!("datazen-sqlite-params-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("params.db");
        let path_str = path.to_string_lossy().to_string();
        std::fs::File::create(&path).unwrap();

        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(&path_str)).await.unwrap();

        driver
            .execute(
                &handle,
                "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT, n INTEGER)",
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                "INSERT INTO t (name, n) VALUES ('alice', 1), ('bob', 2)",
            )
            .await
            .unwrap();

        let result = driver
            .query_with_params(
                &handle,
                "SELECT name FROM t WHERE n = ? AND name = ?",
                &[Value::Integer(2), Value::String("bob".into())],
            )
            .await
            .unwrap();

        assert_eq!(result.rows.len(), 1);
        match &result.rows[0][0] {
            Some(Value::String(s)) if s == "bob" => {}
            other => panic!("expected bob, got {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Endpoint identity asks the driver whether `database` is a location. A
    /// file-backed answer keeps two different files apart; the synthetic
    /// `main` namespace would otherwise collapse them into one endpoint.
    #[test]
    fn the_config_database_is_the_file_location_not_a_namespace() {
        assert!(SqliteDriver::new().database_names_location());
    }

    fn effective_database_rejects_file_paths_but_keeps_attached_aliases() {
        // A connection config's `database` is a path for SQLite; hosts forward
        // it, and interpolating it as a catalog produced
        // `no such table: <path>.sqlite_master`.
        for path in [
            "/Users/e2e/fixtures/test.db",
            "/Users/e2e/fixtures/test.sqlite",
            "relative/test.db3",
            "test.db",
            "C:\\tmp\\test.s3db",
        ] {
            assert_eq!(
                SqliteDriver::effective_database(path),
                "main",
                "file path must fall back to main: {path}"
            );
        }
        // Real attached aliases stay authoritative, as do the builtin catalogs.
        assert_eq!(SqliteDriver::effective_database("aux"), "aux");
        assert_eq!(SqliteDriver::effective_database("warehouse"), "warehouse");
        assert_eq!(SqliteDriver::effective_database("main"), "main");
        assert_eq!(SqliteDriver::effective_database("temp"), "temp");
        assert_eq!(SqliteDriver::effective_database(""), "main");
        assert_eq!(SqliteDriver::effective_database("   "), "main");
    }

    #[tokio::test]
    async fn metadata_reads_honor_explicit_attached_database() {
        let dir =
            std::env::temp_dir().join(format!("datazen-sqlite-attach-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let main_path = dir.join("main.db");
        let aux_path = dir.join("aux.db");
        std::fs::File::create(&main_path).unwrap();
        std::fs::File::create(&aux_path).unwrap();
        let main_str = main_path.to_string_lossy().to_string();
        let aux_str = aux_path.to_string_lossy().to_string();

        let driver = SqliteDriver::new();
        let handle = driver.connect(&test_config(&main_str)).await.unwrap();
        driver
            .execute(&handle, "CREATE TABLE main_only (id INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                &format!("ATTACH DATABASE '{}' AS aux", aux_str.replace('\'', "''")),
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                "CREATE TABLE aux.aux_only (id INTEGER PRIMARY KEY, label TEXT)",
            )
            .await
            .unwrap();

        // The explicit attached-database argument is authoritative: reading
        // `aux` must not leak the session's default `main` tables (or vice versa).
        let aux_tables = driver.get_tables(&handle, "aux", None).await.unwrap();
        let names: Vec<&str> = aux_tables.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"aux_only"), "aux tables: {names:?}");
        assert!(!names.contains(&"main_only"), "aux tables: {names:?}");

        // A blank argument keeps the previous behavior (`main`).
        let main_tables = driver.get_tables(&handle, "", None).await.unwrap();
        let names: Vec<&str> = main_tables.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"main_only"), "main tables: {names:?}");
        assert!(!names.contains(&"aux_only"), "main tables: {names:?}");

        // Column/index resolution follows the same explicit database argument.
        let aux_schema = driver
            .get_table_schema(&handle, "aux_only", "aux", None)
            .await
            .unwrap();
        assert!(
            aux_schema.columns.iter().any(|c| c.name == "label"),
            "aux schema: {aux_schema:?}"
        );
        let main_schema = driver
            .get_table_schema(&handle, "main_only", "main", None)
            .await
            .unwrap();
        assert!(
            main_schema.columns.iter().any(|c| c.name == "id"),
            "main schema: {main_schema:?}"
        );

        // SQLite has no schema level, so a schema argument is rejected before
        // any relation is resolved.
        let err = driver
            .get_tables(&handle, "main", Some("public"))
            .await
            .unwrap_err();
        assert!(matches!(err, DriverError::InvalidConfig(_)), "got {err:?}");
        let err = driver
            .get_table_schema(&handle, "main_only", "main", Some("public"))
            .await
            .unwrap_err();
        assert!(matches!(err, DriverError::InvalidConfig(_)), "got {err:?}");
        let err = driver
            .get_columns(&handle, "main_only", "main", Some("public"))
            .await
            .unwrap_err();
        assert!(matches!(err, DriverError::InvalidConfig(_)), "got {err:?}");

        driver.disconnect(handle).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
