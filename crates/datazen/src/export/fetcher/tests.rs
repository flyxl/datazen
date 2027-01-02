mod cancellation_tests;
mod job_and_dispatch_tests;
mod parquet_tests;
mod planning_and_sources_tests;
mod text_formats_tests;
mod sql_update_tests;
mod xlsx_tests;

use super::*;
use crate::export::{
    build_file_plans, prepare_export, write_data_file, DataFormat, ExportError, ExportEvents,
    ExportMode, ExportProgressEvent, ExportSource, ExportTablesRequest, ExportTablesResult,
    FilePlan, OutputMode, TableDataSource, TableExportInput,
};
use crate::jobs::CancelToken;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::{
    ColumnInfo, DatabaseDriver, QueryStreamCallback, QueryStreamEvent, Value,
};
use std::sync::atomic::{AtomicUsize, Ordering};

// Parquet read-back assertions (T5 integration tests) reuse the parquet
// crate's own arrow reader, same as the formatter tests in binary.rs.
#[cfg(feature = "export-parquet")]
use arrow::array::{Array, Int32Array, Int64Array, StringArray};
#[cfg(feature = "export-parquet")]
use arrow::datatypes::DataType;
#[cfg(feature = "export-parquet")]
use arrow::record_batch::RecordBatch;
#[cfg(feature = "export-parquet")]
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

fn col(name: &str, data_type: &str) -> ColumnInfo {
    ColumnInfo {
        name: name.into(),
        data_type: data_type.into(),
        nullable: true,
    }
}

fn two_cols() -> Vec<ColumnInfo> {
    vec![col("id", "int4"), col("name", "text")]
}

fn two_rows() -> Vec<Vec<Option<Value>>> {
    vec![
        vec![Some(Value::Integer(1)), Some(Value::String("a".into()))],
        vec![Some(Value::Integer(2)), Some(Value::Null)],
    ]
}

fn collect_events() -> (
    QueryStreamCallback,
    Arc<std::sync::Mutex<Vec<QueryStreamEvent>>>,
) {
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let callback: QueryStreamCallback = Arc::new(move |event| sink.lock().unwrap().push(event));
    (callback, events)
}

fn test_driver() -> Arc<dyn DatabaseDriver> {
    MockDriver::new("sqlite", MockDriverOptions::default())
}

/// Stub backend: records the SQL it was asked to stream (and the
/// database / schema target it was asked to stream it from) and replays
/// canned columns/rows as stream events.
struct StubSource {
    driver: Arc<dyn DatabaseDriver>,
    read_only: bool,
    safe_mode: bool,
    columns: Vec<ColumnInfo>,
    rows: Vec<Vec<Option<Value>>>,
    streamed_sql: Arc<std::sync::Mutex<Vec<String>>>,
    streamed_targets: Arc<std::sync::Mutex<Vec<(Option<String>, Option<String>)>>>,
    stream_calls: Arc<AtomicUsize>,
    /// Test seam: when false, `stream_query` emits `Rows` without a
    /// preceding `StatementStart`, so the exporter's header fallback
    /// (item 3a) can be exercised.
    emit_start: bool,
    /// Test seam: when false, `stream_query` emits `StatementEnd`
    /// without a trailing `Done`, so the exporter's finish fallback
    /// (the tail of `write_binary_file`) can be exercised.
    emit_done: bool,
}

impl StubSource {
    fn new(
        read_only: bool,
        safe_mode: bool,
        columns: Vec<ColumnInfo>,
        rows: Vec<Vec<Option<Value>>>,
    ) -> Self {
        Self {
            driver: test_driver(),
            read_only,
            safe_mode,
            columns,
            rows,
            streamed_sql: Arc::new(std::sync::Mutex::new(Vec::new())),
            streamed_targets: Arc::new(std::sync::Mutex::new(Vec::new())),
            stream_calls: Arc::new(AtomicUsize::new(0)),
            emit_start: true,
            emit_done: true,
        }
    }
}

#[async_trait::async_trait]
impl ExportSource for StubSource {
    async fn resolve_source(
        &self,
        _session_id: &str,
    ) -> Result<(Arc<dyn DatabaseDriver>, bool, bool), ExportError> {
        Ok((self.driver.clone(), self.read_only, self.safe_mode))
    }

    async fn stream_query(
        &self,
        _session_id: &str,
        sql: &str,
        target: datazen_driver_api::SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        self.streamed_sql.lock().unwrap().push(sql.to_string());
        self.streamed_targets.lock().unwrap().push((
            target.database.map(str::to_string),
            target.schema.map(str::to_string),
        ));
        self.stream_calls.fetch_add(1, Ordering::Relaxed);
        if self.emit_start {
            callback(QueryStreamEvent::StatementStart {
                index: 0,
                sql: sql.to_string(),
                columns: self.columns.clone(),
            });
        }
        if !self.rows.is_empty() {
            callback(QueryStreamEvent::Rows {
                index: 0,
                rows: self.rows.clone(),
            });
        }
        callback(QueryStreamEvent::StatementEnd {
            index: 0,
            rows_affected: Some(self.rows.len() as u64),
            execution_time_ms: 0,
            truncated: false,
        });
        if self.emit_done {
            callback(QueryStreamEvent::Done { total_time_ms: 0 });
        }
        Ok(())
    }
}

struct NoopEvents;

/// Test seam: replays two row batches, cancelling the shared token
/// between them — the second batch must never be written, and the
/// stream still returns `Ok` (a source that keeps delivering after
/// the cancel), so the writer's own checks are what stop the run.
struct CancellingSource {
    driver: Arc<dyn DatabaseDriver>,
    columns: Vec<ColumnInfo>,
    first: Vec<Vec<Option<Value>>>,
    second: Vec<Vec<Option<Value>>>,
    token: CancelToken,
}

impl CancellingSource {
    fn new(
        columns: Vec<ColumnInfo>,
        first: Vec<Vec<Option<Value>>>,
        second: Vec<Vec<Option<Value>>>,
        token: CancelToken,
    ) -> Self {
        Self {
            driver: test_driver(),
            columns,
            first,
            second,
            token,
        }
    }
}

#[async_trait::async_trait]
impl ExportSource for CancellingSource {
    async fn resolve_source(
        &self,
        _session_id: &str,
    ) -> Result<(Arc<dyn DatabaseDriver>, bool, bool), ExportError> {
        Ok((self.driver.clone(), false, false))
    }

    async fn stream_query(
        &self,
        _session_id: &str,
        sql: &str,
        _target: datazen_driver_api::SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        callback(QueryStreamEvent::StatementStart {
            index: 0,
            sql: sql.to_string(),
            columns: self.columns.clone(),
        });
        callback(QueryStreamEvent::Rows {
            index: 0,
            rows: self.first.clone(),
        });
        self.token.cancel();
        callback(QueryStreamEvent::Rows {
            index: 0,
            rows: self.second.clone(),
        });
        callback(QueryStreamEvent::StatementEnd {
            index: 0,
            rows_affected: None,
            execution_time_ms: 0,
            truncated: false,
        });
        callback(QueryStreamEvent::Done { total_time_ms: 0 });
        Ok(())
    }
}

/// Test seam: a well-behaved source that cancels the shared token
/// when its first stream finishes — the next table must never start.
struct CancelAfterFirstStreamSource {
    inner: StubSource,
    token: CancelToken,
}

#[async_trait::async_trait]
impl ExportSource for CancelAfterFirstStreamSource {
    async fn resolve_source(
        &self,
        session_id: &str,
    ) -> Result<(Arc<dyn DatabaseDriver>, bool, bool), ExportError> {
        self.inner.resolve_source(session_id).await
    }

    async fn stream_query(
        &self,
        session_id: &str,
        sql: &str,
        target: datazen_driver_api::SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        let result = self
            .inner
            .stream_query(session_id, sql, target, callback)
            .await;
        self.token.cancel();
        result
    }
}

impl ExportEvents for NoopEvents {
    fn progress_callback(&self) -> Arc<dyn Fn(ExportProgressEvent) + Send + Sync> {
        Arc::new(|_| {})
    }
}

struct CountingEvents {
    events: Arc<std::sync::Mutex<Vec<ExportProgressEvent>>>,
}

impl CountingEvents {
    fn new() -> Self {
        Self {
            events: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }
}

impl ExportEvents for CountingEvents {
    fn progress_callback(&self) -> Arc<dyn Fn(ExportProgressEvent) + Send + Sync> {
        let events = Arc::clone(&self.events);
        Arc::new(move |event| events.lock().unwrap().push(event))
    }
}

fn request(
    mode: ExportMode,
    format: DataFormat,
    tables: Vec<TableExportInput>,
) -> ExportTablesRequest {
    ExportTablesRequest {
        db_session_id: "s".into(),
        cancel_token: None,
        database_type: Some("sqlite".into()),
        database: None,
        schema: None,
        mode,
        data_format: format,
        output_mode: OutputMode::Single,
        tables,
    }
}

fn table_item(name: &str, source: TableDataSource) -> TableExportInput {
    TableExportInput {
        table_name: name.into(),
        schema: None,
        columns: vec![],
        ddl: None,
        source,
        primary_key: None,
    }
}

fn temp_file(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("datazen-export-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn one_row(value: i64, name: &str) -> Vec<Vec<Option<Value>>> {
    vec![vec![
        Some(Value::Integer(value)),
        Some(Value::String(name.into())),
    ]]
}
