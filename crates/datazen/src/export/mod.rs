//! Rust-side streaming table export.
//!
//! After the user picks a destination file, this module streams each selected
//! table's query directly on the Rust side (`driver.query_stream`), formats rows
//! in batches (CSV / TSV / JSON / Markdown / SQL INSERT / SQL UPDATE, or XLSX
//! / Parquet via the parallel [`BinaryFormatter`](binary::BinaryFormatter) branch) and
//! writes them straight to disk — avoiding holding the whole table in memory
//! and the JS↔Rust data round-trip.
//!
//! Each item's rows come from one SQL statement, streamed through
//! [`stream_sql_source`](fetcher::stream_sql_source) (see `fetcher.rs`):
//! the named table (as a `SELECT *` / selected-columns query) or one
//! arbitrary SQL statement. Both feed the same internal row stream
//! (`StatementStart` + batched `Rows`) into the formatters.
//!
//! Product behavior:
//! - Output is a single file or a ZIP archive (multiple files).
//! - ZIP/multi-file: each file is written to a temp dir, then zipped, then the
//!   temp dir is deleted.
//! - DDL/create-table text is kept when the mode includes structure.
//! - SQL export wraps each table in a single BEGIN/COMMIT (never per-INSERT).

use std::collections::HashSet;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use datazen_driver_api::{
    ColumnInfo, DatabaseDriver, LegacySqlDialect, QueryStreamCallback, QueryStreamEvent, SqlTarget,
    TableSchema,
};
use serde::{Deserialize, Serialize};

use crate::jobs::CancelToken;
use datazen_driver_api::verified_table_read::{same_verified_key_schema, VerifiedTableRead};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

mod loaded_update;
pub use loaded_update::{format_verified_loaded_update, VerifiedLoadedUpdate};

use error::ExportError as CommandError;

/// Proven catalog and exact SELECT relation from an authorized export source.
/// This is in-process authority, never a client supplied or serialized hint.
pub struct VerifiedSqlUpdateSource {
    pub schema: TableSchema,
    pub relation_sql: String,
}

#[async_trait::async_trait]
pub trait ExportSource: Send + Sync {
    async fn resolve_source(
        &self,
        session_id: &str,
    ) -> Result<(Arc<dyn DatabaseDriver>, bool, bool), CommandError>;
    /// Return the complete physical table schema only for this source's
    /// authorized target/query. A wire key hint is not proof. Implementors
    /// without verified table provenance must refuse SQL UPDATE export.
    async fn verified_sql_update_source(
        &self,
        _session_id: &str,
        _table: &TableExportInput,
        _target: SqlTarget<'_>,
    ) -> Result<VerifiedSqlUpdateSource, CommandError> {
        Err(CommandError::Validation(
            "SQL UPDATE requires verified primary-key metadata.".into(),
        ))
    }
    async fn stream_verified_table_read(
        &self,
        _session_id: &str,
        _read: VerifiedTableRead<'_>,
        _callback: QueryStreamCallback,
    ) -> Result<(), CommandError> {
        Err(CommandError::Validation(
            "SQL UPDATE requires verified physical table streaming.".into(),
        ))
    }
    async fn stream_query(
        &self,
        session_id: &str,
        sql: &str,
        target: datazen_driver_api::SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), CommandError> {
        let _ = (session_id, sql, target, callback);
        Err(CommandError::Validation(
            "export source does not provide query streaming".into(),
        ))
    }
}
pub trait ExportEvents: Send + Sync {
    fn progress_callback(&self) -> Arc<dyn Fn(ExportProgressEvent) + Send + Sync>;
}

pub const SQL_INSERT_BATCH_SIZE: usize = 500;
const APPEND_FLUSH_BYTES: usize = 64 * 1024;
pub const ALLOWED_EXPORT_EXTS: &[&str] =
    &["sql", "csv", "tsv", "json", "md", "xlsx", "parquet", "zip"];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableExportInput {
    pub table_name: String,
    /// Schema the table lives in (PostgreSQL family). Resolved per table by the
    /// caller, because a batch can span schemas.
    #[serde(default)]
    pub schema: Option<String>,
    /// Column names to SELECT (empty => SELECT * and derive from result).
    #[serde(default)]
    pub columns: Vec<String>,
    /// DDL text (CREATE TABLE …); used when the mode includes structure.
    #[serde(default)]
    pub ddl: Option<String>,
    /// Legacy singular key hint for `sql_update`. It cannot override the
    /// full key verified by the authorized export source.
    #[serde(default)]
    pub primary_key: Option<String>,
    /// Where this item's rows come from. Defaults to the named table, so
    /// requests written before data sources existed keep parsing unchanged.
    /// The `type` tag is explicit and serializable so the frontend (item 3)
    /// can send SQL sources over the same IPC shape. Rows the caller
    /// already holds never reach Rust: they are formatted and saved in the
    /// frontend, so there is no provided-data variant here.
    #[serde(default)]
    pub source: TableDataSource,
}

/// Where one export item's rows come from.
///
/// Serialized with an explicit `type` tag (`{"type":"table"}`,
/// `{"type":"sql","sql":"..."}`) so callers and the frontend can tell the
/// sources apart without guessing from the other fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum TableDataSource {
    /// Default: the named table, exported as `SELECT *` (or the selected
    /// columns). Implemented as a SQL source — see `fetcher.rs`.
    Table,
    /// One arbitrary read-only SQL statement (e.g. a filtered export),
    /// executed against the backend. `sql_guard` applies at fetch time.
    Sql { sql: String },
}

impl Default for TableDataSource {
    fn default() -> Self {
        Self::Table
    }
}

impl TableDataSource {
    /// Plan a whole-table read using the attached driver's identifier rules.
    /// This is a single catalog name, not a database-qualified SQL fragment.
    pub fn quoted_table(name: &str, driver: &dyn DatabaseDriver) -> Self {
        Self::Sql {
            sql: format::select_with_quote(name, &[], |name| driver.quote_ident(name)),
        }
    }

    /// Fail fast on a malformed source, before any file is planned or
    /// written. SQL emptiness is checked here; the full `sql_guard` check
    /// needs backend flags and runs at fetch time instead.
    pub fn validate(&self, name: &str) -> Result<(), ExportError> {
        match self {
            TableDataSource::Table => Ok(()),
            TableDataSource::Sql { sql } => {
                if sql.trim().is_empty() {
                    return Err(ExportError::Validation(format!(
                        "SQL data source '{name}' must not be empty"
                    )));
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportMode {
    StructureOnly,
    DataOnly,
    DataAndStructure,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DataFormat {
    Csv,
    Tsv,
    Json,
    Markdown,
    SqlInsert,
    SqlUpdate,
    Xlsx,
    Parquet,
}

impl DataFormat {
    pub fn extension(self) -> &'static str {
        match self {
            DataFormat::Csv => "csv",
            DataFormat::Tsv => "tsv",
            DataFormat::Json => "json",
            DataFormat::Markdown => "md",
            DataFormat::SqlInsert | DataFormat::SqlUpdate => "sql",
            DataFormat::Xlsx => "xlsx",
            DataFormat::Parquet => "parquet",
        }
    }

    /// Binary formats go through the parallel [`BinaryFormatter`](binary::BinaryFormatter)
    /// branch (`write_binary_file`); they can never be concatenated as text.
    pub fn is_binary(self) -> bool {
        matches!(self, DataFormat::Xlsx | DataFormat::Parquet)
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    Single,
    Zip,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportTablesRequest {
    pub db_session_id: String,
    /// Opaque per-run cancellation token (frontend `crypto.randomUUID`),
    /// carried only by SQL-path requests. The desktop host registers it
    /// before the save dialog; `cancel_export_tables` flips it. Provided
    /// exports never reach Rust, so they never carry one.
    #[serde(default)]
    pub cancel_token: Option<String>,
    pub database_type: Option<String>,
    /// Database to read from. The session's own database is only a fallback:
    /// the tree lets the user export a table from any database it lists.
    #[serde(default)]
    pub database: Option<String>,
    /// Fallback schema for tables that do not carry one.
    #[serde(default)]
    pub schema: Option<String>,
    pub mode: ExportMode,
    pub data_format: DataFormat,
    pub output_mode: OutputMode,
    pub tables: Vec<TableExportInput>,
}

/// Wire shape is the TS mirror (`{ Saved: number } | { Cancelled: null }
/// | { Aborted: { partialDeleted: boolean } }` in
/// `packages/frontend/src/commands/file.ts`): variant names serialize
/// as-is, so do NOT re-add `rename_all = "camelCase"` here — it would
/// lowercase the variant names (`{"saved": …}`) and the frontend's
/// `'Saved' in result` checks would never match (a successful export
/// would report as cancelled).
#[derive(Debug, Clone, serde::Serialize)]
pub enum ExportTablesResult {
    Saved(u64),
    Cancelled,
    /// The run was cancelled mid-flight; `partial_deleted` says whether
    /// the in-progress output was removed (an abort that could not delete
    /// it is reported instead of assumed).
    Aborted {
        #[serde(rename = "partialDeleted")]
        partial_deleted: bool,
    },
}

/// Progress events emitted while streaming the export to disk. The frontend
/// subscribes to `batch-export-progress` to show live feedback during the
/// (potentially long) data-write phase.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgressEvent {
    /// Table currently being streamed.
    pub table: String,
    /// Cumulative row count written for *this* table so far.
    pub rows_written: u64,
}

pub mod binary;
pub mod error;
pub mod fetcher;
pub mod file_job;
pub mod format;
mod path_validation;
mod sql_update;
// Parquet-only: absent from export-only / export-xlsx builds by design (T1
// feature split); the off-feature error arm lives in `binary_formatter`.
#[cfg(feature = "export-parquet")]
pub mod parquet_schema;
pub use binary::BinaryFormatter;
#[cfg(feature = "export-parquet")]
pub use binary::ParquetFormatter;
#[cfg(feature = "export-xlsx")]
pub use binary::{sanitize_sheet_name, XlsxFormatter};
pub use error::ExportError;
pub use fetcher::stream_sql_source;
pub use file_job::{FileArtifactJob, FileJobOperation, FileJobOutput};
pub use format::*;
pub use path_validation::validate_export_format_extension;

// ---------------------------------------------------------------------------
// File output plumbing
// ---------------------------------------------------------------------------

/// A buffered file writer that flushes to disk every ~64KB.
pub struct FileSink {
    writer: BufWriter<std::fs::File>,
    buffer: Vec<u8>,
    write_error: Option<std::io::Error>,
}

impl FileSink {
    pub fn create(path: &Path) -> Result<Self, CommandError> {
        let file = std::fs::File::create(path).map_err(CommandError::Io)?;
        Ok(FileSink {
            writer: BufWriter::new(file),
            buffer: Vec::new(),
            write_error: None,
        })
    }

    pub fn append_str(&mut self, text: &str) -> Result<(), CommandError> {
        self.append_bytes(text.as_bytes())
    }

    pub fn append_bytes(&mut self, bytes: &[u8]) -> Result<(), CommandError> {
        if self.write_error.is_none() {
            self.buffer.extend_from_slice(bytes);
            if self.buffer.len() < APPEND_FLUSH_BYTES {
                return Ok(());
            }
        }
        self.flush()
    }

    pub fn flush(&mut self) -> Result<(), CommandError> {
        // Stream callbacks cannot return errors. A partial write can never
        // turn back into success, even if a later OS write would succeed.
        if self.write_error.is_none() {
            self.write_error = self
                .writer
                .write_all(&self.buffer)
                .and_then(|()| self.writer.flush())
                .err();
            self.buffer.clear();
        }
        self.write_error.as_ref().map_or(Ok(()), |error| {
            Err(CommandError::Io(std::io::Error::new(
                error.kind(),
                error.to_string(),
            )))
        })
    }
}

#[cfg(test)]
#[test]
fn failed_stream_output_cannot_resume_or_finish() {
    let temporary = tempfile::NamedTempFile::new().unwrap();
    let mut output = FileSink {
        writer: BufWriter::new(std::fs::File::open(temporary.path()).unwrap()),
        buffer: Vec::new(),
        write_error: None,
    };
    assert!(matches!(
        output.append_bytes(&vec![0; APPEND_FLUSH_BYTES]),
        Err(CommandError::Io(_))
    ));
    // Even a working file descriptor cannot rescue a partial export.
    output.writer = BufWriter::new(temporary.reopen().unwrap());
    assert!(matches!(
        output.append_str("tail"),
        Err(CommandError::Io(_))
    ));
    assert!(matches!(output.flush(), Err(CommandError::Io(_))));
    assert!(output.buffer.is_empty());
    assert_eq!(temporary.as_file().metadata().unwrap().len(), 0);
}

// ---------------------------------------------------------------------------
// File planning for the Rust batch export. This module is the single source
// of truth for export file layout; the old TS buildBatchExportFiles builder
// was deleted in the export cleanup — do not reintroduce a second planner.
// ---------------------------------------------------------------------------

/// A planned output file.
#[derive(Debug)]
pub enum FilePlan<'a> {
    Ddl {
        filename: String,
        text: String,
    },
    Data {
        filename: String,
        table: &'a TableExportInput,
        format: DataFormat,
        /// DDL text prefixed to the same data file (only for sql_insert + structure).
        ddl_prefix: Option<String>,
    },
}

impl<'a> FilePlan<'a> {
    pub fn filename(&self) -> &str {
        match self {
            FilePlan::Ddl { filename, .. } | FilePlan::Data { filename, .. } => filename,
        }
    }
}

pub fn resolve_ddl(table: &TableExportInput) -> String {
    match table.ddl.as_deref() {
        Some(d) if !d.trim().is_empty() => d.to_string(),
        _ => format!("-- DDL unavailable for {}", table.table_name),
    }
}

/// DDL text for a structure-mode plan.
///
/// DDL semantics, by source (chosen deliberately — see below):
///
/// * **Table source**: DDL comes from `table.ddl` when the caller supplied
///   it, else the `"-- DDL unavailable …"` placeholder. A real table exists,
///   so the file at least names what could not be retrieved.
/// * **SQL source**: there is no table whose DDL could be merged, so a
///   generated file would be fake DDL. Structure modes therefore require
///   the caller to supply explicit `ddl` text for these items (the `ddl`
///   field already exists for exactly this); without it, planning fails
///   with a clear `Validation` error instead of emitting a placeholder
///   that pretends to be a table definition.
///
/// The alternative — refusing structure modes for non-table sources
/// outright — was rejected: a filtered SQL export whose caller knows the
/// table's DDL is a legitimate structure export, and the explicit-`ddl`
/// rule keeps that working without inventing DDL.
pub fn ddl_for_structure(table: &TableExportInput) -> Result<String, CommandError> {
    match &table.source {
        TableDataSource::Table => Ok(resolve_ddl(table)),
        _ => match table.ddl.as_deref() {
            Some(d) if !d.trim().is_empty() => Ok(d.to_string()),
            _ => Err(CommandError::Validation(format!(
                "structure export for non-table source '{}' needs an explicit ddl: \
                 SQL sources have no table DDL to include",
                table.table_name
            ))),
        },
    }
}

pub fn build_file_plans(request: &ExportTablesRequest) -> Result<Vec<FilePlan<'_>>, CommandError> {
    if request.data_format == DataFormat::SqlUpdate
        && request.mode != ExportMode::StructureOnly
        && !export_uses_zip(request)
    {
        let mut table_names = HashSet::new();
        // A portable script has no destination namespace/case contract.
        // Case variants of the same bare name can collide on the target too.
        if request
            .tables
            .iter()
            .any(|table| !table_names.insert(table.table_name.to_ascii_lowercase()))
        {
            return Err(CommandError::Validation(
                "SQL UPDATE portable scripts require distinct table names in a batch.".into(),
            ));
        }
    }

    // Fail fast on malformed sources before any file is planned.
    for table in &request.tables {
        table.source.validate(&table.table_name)?;
    }
    let mut seen = HashSet::new();
    let mut plans = Vec::new();
    for table in &request.tables {
        let base = format::export_file_stem(&table.table_name);
        match request.mode {
            ExportMode::StructureOnly => {
                plans.push(FilePlan::Ddl {
                    filename: unique_filename(&mut seen, format!("{base}.sql")),
                    text: ddl_for_structure(table)?,
                });
            }
            ExportMode::DataOnly => {
                plans.push(FilePlan::Data {
                    filename: unique_filename(
                        &mut seen,
                        format!("{base}.{}", request.data_format.extension()),
                    ),
                    table,
                    format: request.data_format,
                    ddl_prefix: None,
                });
            }
            ExportMode::DataAndStructure => {
                // SQL data formats carry their DDL as a prefix in the same
                // `.sql` file (one file, no name collision between the DDL
                // plan and the data plan, which would otherwise both be
                // `{table}.sql`); every other format splits DDL and data.
                if matches!(
                    request.data_format,
                    DataFormat::SqlInsert | DataFormat::SqlUpdate
                ) {
                    plans.push(FilePlan::Data {
                        filename: unique_filename(&mut seen, format!("{base}.sql")),
                        table,
                        format: request.data_format,
                        ddl_prefix: Some(ddl_for_structure(table)?),
                    });
                } else {
                    plans.push(FilePlan::Ddl {
                        filename: unique_filename(&mut seen, format!("{base}.sql")),
                        text: ddl_for_structure(table)?,
                    });
                    plans.push(FilePlan::Data {
                        filename: unique_filename(
                            &mut seen,
                            format!("{base}.{}", request.data_format.extension()),
                        ),
                        table,
                        format: request.data_format,
                        ddl_prefix: None,
                    });
                }
            }
        }
    }
    Ok(plans)
}

/// Plan the output container before the host chooses its destination.
pub fn prepare_export(
    request: &ExportTablesRequest,
) -> Result<(Vec<FilePlan<'_>>, bool), CommandError> {
    let plans = build_file_plans(request)?;
    if plans.is_empty() {
        return Err(CommandError::Validation("no tables selected".into()));
    }
    Ok((plans, export_uses_zip(request)))
}

/// Container needed for the selected formats, before loading table definitions.
pub fn export_uses_zip(request: &ExportTablesRequest) -> bool {
    request.output_mode == OutputMode::Zip
        || (request.mode != ExportMode::StructureOnly
            && request.data_format.extension() != "sql"
            && (request.mode == ExportMode::DataAndStructure || request.tables.len() > 1))
}

pub fn unique_filename(seen: &mut HashSet<String>, name: String) -> String {
    if seen.insert(name.clone()) {
        return name;
    }
    let (stem, suffix) = name.rsplit_once('.').unwrap_or((&name, ""));
    let mut n = 1;
    loop {
        let candidate = if suffix.is_empty() {
            format!("{stem}.{n}")
        } else {
            format!("{stem}.{n}.{suffix}")
        };
        if seen.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

/// Extension of the file [`default_export_name`] produces — decided by the
/// actual product, not by the data format alone. A structure-only export
/// is always DDL text (see [`build_file_plans`]: every plan is
/// `{base}.sql`), so it is `.sql` whatever the data format says; a zip
/// container is `.zip`; everything else keeps the data format's extension.
pub fn default_export_extension(request: &ExportTablesRequest, use_zip: bool) -> &'static str {
    if use_zip {
        "zip"
    } else if matches!(request.mode, ExportMode::StructureOnly) {
        "sql"
    } else {
        request.data_format.extension()
    }
}

pub fn default_export_name(request: &ExportTablesRequest, use_zip: bool) -> String {
    let ts = chrono::Utc::now().format("%Y-%m-%d-%H-%M-%S");
    let prefix = match request.mode {
        ExportMode::StructureOnly => "export_structure",
        ExportMode::DataOnly => "export_data",
        ExportMode::DataAndStructure => "export_full",
    };
    let ext = default_export_extension(request, use_zip);
    format!("{prefix}_{ts}.{ext}")
}

pub fn validate_export_path(path: &Path) -> Result<(), CommandError> {
    if path.to_string_lossy().contains("..") {
        return Err(CommandError::Validation(
            "Path traversal not allowed".into(),
        ));
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return Err(CommandError::Validation(
            "File must have an extension".into(),
        ));
    };
    let ext = ext.to_lowercase();
    if !ALLOWED_EXPORT_EXTS
        .iter()
        .any(|a| a.eq_ignore_ascii_case(&ext))
    {
        return Err(CommandError::Validation(format!(
            "File extension '.{ext}' not allowed"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Streaming write helpers
// ---------------------------------------------------------------------------

pub fn lock_export<T>(mutex: &Mutex<T>) -> Result<std::sync::MutexGuard<'_, T>, CommandError> {
    mutex
        .lock()
        .map_err(|e| CommandError::Internal(format!("export lock poisoned: {e}")))
}

/// Query stream callbacks are `Fn` and cannot return `Result`; recover from poison.
pub fn lock_export_stream<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        tracing::error!("export stream lock poisoned; continuing with inner value");
        poisoned.into_inner()
    })
}

/// Stream an item's data to `dest`, formatted as `format`. Returns row count.
/// `dest` is unpublished staging owned by the caller, not an atomic final
/// destination. On error it may contain partial staging bytes: the Native
/// job must drop it and publish only after successful validation.
///
/// Rows come from the item's SQL source — the named table (as a SQL
/// source) or one SQL statement — resolved by
/// [`fetcher::resolve_sql_source`] and streamed by
/// [`fetcher::stream_sql_source`] into the callback below. `sql_guard`
/// runs inside the SQL stream.
fn verified_stage(target: &Path) -> Result<tempfile::NamedTempFile, CommandError> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    tempfile::NamedTempFile::new_in(parent).map_err(CommandError::Io)
}

fn publish_verified(
    staged: tempfile::NamedTempFile,
    target: &Path,
    cancel: &CancelToken,
) -> Result<(), CommandError> {
    staged.as_file().sync_all()?;
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }
    staged
        .persist(target)
        .map(|_| ())
        .map_err(|error| CommandError::Io(error.error))
}

fn has_verified_update(plans: &[FilePlan<'_>]) -> bool {
    plans.iter().any(|plan| {
        matches!(
            plan,
            FilePlan::Data {
                format: DataFormat::SqlUpdate,
                ..
            }
        )
    })
}

pub async fn write_data_file(
    app: &dyn ExportEvents,
    state: &dyn ExportSource,
    request: &ExportTablesRequest,
    table: &TableExportInput,
    format: DataFormat,
    ddl_prefix: Option<&str>,
    dest: &Path,
    cancel: &CancelToken,
) -> Result<u64, CommandError> {
    if format.is_binary() {
        return Err(CommandError::Validation(format!(
            "{format:?} is a binary format; use write_binary_file"
        )));
    }
    // A cancel that landed before the first byte: never create the file.
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }
    let (mut sql, database, schema) = fetcher::resolve_sql_source(request, table)?;

    // The driver fetched here only feeds StreamFormatter's SQL-literal
    // dialect (SQL script rendering); the SQL stream resolves its own
    // source for guard flags + streaming.
    let (driver, _read_only, _safe_mode) = state.resolve_source(&request.db_session_id).await?;
    let update_source = if format == DataFormat::SqlUpdate {
        Some(
            state
                .verified_sql_update_source(
                    &request.db_session_id,
                    table,
                    SqlTarget::new(database.as_deref(), schema.as_deref()),
                )
                .await?,
        )
    } else {
        None
    };
    let update_projection = update_source
        .as_ref()
        .map(|proven| {
            sql_update::SqlUpdateProjection::from_schema(
                &table.table_name,
                &proven.schema,
                &table.columns,
                table.primary_key.as_deref(),
                &LegacySqlDialect::new(driver.as_ref()),
            )
        })
        .transpose()?
        .map(Arc::new);
    if let (Some(proven), Some(projection)) = (&update_source, &update_projection) {
        // No bare table read here. Named-table SQL is assembled from the
        // exact verified relation; a filtered query must already have the
        // identical physical source and direct projection from the planner.
        sql = projection.exact_read_sql(&table.table_name, &proven.relation_sql, &table.source)?;
    }
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }
    let expected_columns = update_projection
        .as_ref()
        .map(|projection| projection.columns().to_vec())
        .unwrap_or_else(|| table.columns.clone());
    // The verified projection is not sufficient until the actual streamed
    // statement confirms the exact result column order. Other formats do not
    // allocate or require this additional witness.
    let update_stream = update_projection
        .as_ref()
        .map(|_| Arc::new(sql_update::SqlUpdateStream::default()));
    let staged = (format == DataFormat::SqlUpdate)
        .then(|| verified_stage(dest))
        .transpose()?;
    let output = staged.as_ref().map(|file| file.path()).unwrap_or(dest);
    let mut sink = FileSink::create(output)?;
    if let Some(prefix) = ddl_prefix {
        sink.append_str(prefix)?;
        sink.append_str("\n\n")?;
    }
    let mut formatter = StreamFormatter::new(
        format,
        table.table_name.clone(),
        request.database_type.clone(),
        driver,
    )
    .with_update_projection(update_projection.clone());
    // Drivers can report no columns for an empty result. JSON still needs
    // its opening bracket; unlike other headers it never depends on columns.
    let header_written = format == DataFormat::Json || update_stream.is_some();
    if header_written {
        sink.append_str(&formatter.header(&expected_columns))?;
    }
    sink.flush()?;
    let sink = Arc::new(Mutex::new(sink));
    let formatter = Arc::new(Mutex::new(formatter));

    let columns = Arc::new(Mutex::new(expected_columns));
    let header_done = Arc::new(Mutex::new(header_written));
    let rows_written = Arc::new(AtomicU64::new(0));
    let tail_stated = Arc::new(AtomicU64::new(0));
    let last_emit_rows = Arc::new(AtomicU64::new(0));
    let format_error = Arc::new(Mutex::new(None::<String>));

    let cb_sink = Arc::clone(&sink);
    let cb_fmt = Arc::clone(&formatter);
    let cb_cols = Arc::clone(&columns);
    let cb_header = Arc::clone(&header_done);
    let cb_rows = Arc::clone(&rows_written);
    let cb_tail = Arc::clone(&tail_stated);
    let cb_last_emit = Arc::clone(&last_emit_rows);
    let cb_format_error = Arc::clone(&format_error);
    let cb_update_stream = update_stream.clone();
    // The stream callback is `Fn` and `'static`, so it polls the shared
    // atomic bit behind the token (`CancelToken::flag`), not the token.
    let cb_cancel_flag = cancel.flag();
    let cb_app = app.progress_callback();
    let cb_table = table.table_name.clone();

    let callback: QueryStreamCallback = Arc::new(move |event: QueryStreamEvent| {
        let _update_event = if let Some(witness) = &cb_update_stream {
            let Some(guard) = witness.admit_event(&event, &cb_cols, &cb_format_error) else {
                return;
            };
            Some(guard)
        } else {
            None
        };
        match event {
            QueryStreamEvent::ExecutionStarted { .. } => {}
            QueryStreamEvent::StatementStart { columns: cols, .. } => {
                let derived: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
                {
                    let mut cur = lock_export_stream(&cb_cols);
                    if cur.is_empty() {
                        *cur = derived;
                    }
                }
                ensure_header(&cb_cols, &cb_fmt, &cb_sink, &cb_header, true);
            }
            QueryStreamEvent::Rows { rows, .. } => {
                // A source that keeps delivering after the cancel must not get
                // its rows written: stop here; the post-stream check below
                // turns the run into `Cancelled`.
                if cb_cancel_flag.load(Ordering::Relaxed) {
                    return;
                }
                ensure_header(&cb_cols, &cb_fmt, &cb_sink, &cb_header, false);
                let cols = lock_export_stream(&cb_cols).clone();
                match lock_export_stream(&cb_fmt).rows(&rows, &cols) {
                    Ok(text) if !text.is_empty() => {
                        if lock_export_stream(&cb_sink).append_str(&text).is_err()
                            && cb_update_stream.is_some()
                        {
                            *lock_export_stream(&cb_format_error) =
                                Some("Could not write SQL UPDATE output.".into());
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        *lock_export_stream(&cb_format_error) = Some(error.to_string());
                        if cb_update_stream.is_some() {
                            return;
                        }
                    }
                }
                let total =
                    cb_rows.fetch_add(rows.len() as u64, Ordering::Relaxed) + rows.len() as u64;
                // Throttle IPC: emit once the visible count has grown meaningfully.
                if total >= cb_last_emit.load(Ordering::Relaxed) + 5000 || total < 5000 {
                    cb_last_emit.store(total, Ordering::Relaxed);
                    cb_app(ExportProgressEvent {
                        table: cb_table.clone(),
                        rows_written: total,
                    });
                }
            }
            QueryStreamEvent::Done { .. } => {
                if cb_cancel_flag.load(Ordering::Relaxed) {
                    return;
                }
                // Final progress so the last row count is always delivered.
                let total = cb_rows.load(Ordering::Relaxed);
                cb_app(ExportProgressEvent {
                    table: cb_table.clone(),
                    rows_written: total,
                });
                if cb_tail.fetch_add(1, Ordering::Relaxed) == 0 {
                    let cols = lock_export_stream(&cb_cols).clone();
                    match lock_export_stream(&cb_fmt).tail(&cols) {
                        Ok(text) if !text.is_empty() => {
                            if lock_export_stream(&cb_sink).append_str(&text).is_err()
                                && cb_update_stream.is_some()
                            {
                                *lock_export_stream(&cb_format_error) =
                                    Some("Could not finish SQL UPDATE output.".into());
                            }
                        }
                        Ok(_) => {}
                        Err(error) => {
                            *lock_export_stream(&cb_format_error) = Some(error.to_string());
                        }
                    }
                }
            }
            QueryStreamEvent::StatementEnd { .. } => {}
        }
    });

    // Capture column type errors from formatting writes if the driver is not
    // streaming rows (they are written inside the callback above).
    let cancellation = cancel.flag();
    let stream = match (&update_source, &update_projection) {
        (Some(proven), Some(projection)) => {
            fetcher::stream_verified_table_read(
                state,
                &request.db_session_id,
                VerifiedTableRead {
                    target: SqlTarget::new(database.as_deref(), schema.as_deref()),
                    sql: &sql,
                    projected_columns: projection.columns(),
                    expected_schema: &proven.schema,
                    cancelled: &cancellation,
                    require_complete_key_domain: false,
                },
                &callback,
            )
            .await
        }
        _ => {
            fetcher::stream_sql_source(
                state,
                &request.db_session_id,
                &sql,
                database.as_deref(),
                schema.as_deref(),
                &callback,
            )
            .await
        }
    };
    if let Err(error) = stream {
        // Cancel wins over the stream's own error: the run stopped because
        // the user asked it to, and the caller removes the partial file.
        if cancel.is_cancelled() {
            return Err(CommandError::Cancelled);
        }
        return Err(error);
    }

    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }

    if let Some(error) = lock_export(&format_error)?.take() {
        return Err(CommandError::Validation(format!(
            "SQL export could not safely render a value: {error}"
        )));
    }

    if update_stream
        .as_ref()
        .is_some_and(|witness| !witness.complete())
    {
        return Err(CommandError::Validation(
            "SQL UPDATE statement was not completely verified.".into(),
        ));
    }

    if let Some(before) = &update_source {
        let after = state
            .verified_sql_update_source(
                &request.db_session_id,
                table,
                SqlTarget::new(database.as_deref(), schema.as_deref()),
            )
            .await?;
        if before.relation_sql != after.relation_sql
            || !same_verified_key_schema(&before.schema, &after.schema)
        {
            return Err(CommandError::Validation(
                "SQL UPDATE table schema changed during export.".into(),
            ));
        }
        if cancel.is_cancelled() {
            return Err(CommandError::Cancelled);
        }
    }

    // Ensure tail is written even if no Done event fired.
    if tail_stated.load(Ordering::Relaxed) == 0 {
        let cols = lock_export(&columns)?.clone();
        let text = lock_export(&formatter)?.tail(&cols)?;
        if !text.is_empty() {
            lock_export(&sink)?.append_str(&text)?;
        }
    }
    lock_export(&sink)?.flush()?;
    drop(callback);
    drop(sink);
    if let Some(staged) = staged {
        publish_verified(staged, dest, cancel)?;
    }

    Ok(rows_written.load(Ordering::Relaxed))
}

/// Build the binary formatter for `format`, or fail with a clear
/// validation error naming the missing sub-feature (Parquet export T1,
/// PRD F9). The `DataFormat` variants themselves are not feature-gated, so
/// a build without the matching sub-feature still accepts the request
/// shape — it just cannot serve it, and says so instead of silently
/// falling back to another format. The Parquet formatter arm landed in T5;
/// the off-feature error arms proved the gating before it existed (T2).
fn binary_formatter(
    format: DataFormat,
    table: &TableExportInput,
    dest: &Path,
    database_type: Option<&str>,
) -> Result<Box<dyn BinaryFormatter>, CommandError> {
    // With no binary sub-feature enabled, no match arm below uses any
    // parameter; with exactly one enabled, the other arm's parameters stay
    // unused. Name each case explicitly instead of letting the off-config
    // build warn.
    #[cfg(not(any(feature = "export-xlsx", feature = "export-parquet")))]
    let _ = (table, dest, database_type);
    #[cfg(all(feature = "export-xlsx", not(feature = "export-parquet")))]
    let _ = database_type;
    #[cfg(all(feature = "export-parquet", not(feature = "export-xlsx")))]
    let _ = table;
    match format {
        #[cfg(feature = "export-xlsx")]
        DataFormat::Xlsx => Ok(Box::new(XlsxFormatter::new(
            &table.table_name,
            dest.to_path_buf(),
        ))),
        #[cfg(not(feature = "export-xlsx"))]
        DataFormat::Xlsx => Err(CommandError::Validation(
            "XLSX export requires the `export-xlsx` feature, which is not \
             enabled in this build; enable `export-xlsx` in the host build to \
             serve it"
                .into(),
        )),
        // The request's dialect (ExportTablesRequest.database_type) drives
        // schema inference (T3); None falls through to value inference.
        #[cfg(feature = "export-parquet")]
        DataFormat::Parquet => Ok(Box::new(ParquetFormatter::new(
            database_type.map(str::to_string),
            dest.to_path_buf(),
        ))),
        #[cfg(not(feature = "export-parquet"))]
        DataFormat::Parquet => Err(CommandError::Validation(
            "Parquet export requires the `export-parquet` feature, which is not \
             enabled in this build; enable `export-parquet` in the host build \
             to serve it"
                .into(),
        )),
        _ => Err(CommandError::Validation(format!(
            "{format:?} is marked binary but has no binary formatter"
        ))),
    }
}

/// Stream an item's data to `dest` as a binary format (item 3a: XLSX).
/// Parallel branch to [`write_data_file`]: same SQL row stream and
/// progress events, but the formatter owns the destination file and no
/// text sink is involved. Binary formatters need no SQL-literal dialect,
/// so no driver is resolved here — the SQL stream resolves its own source
/// inside `stream_sql_source`.
pub async fn write_binary_file(
    app: &dyn ExportEvents,
    state: &dyn ExportSource,
    request: &ExportTablesRequest,
    table: &TableExportInput,
    format: DataFormat,
    dest: &Path,
    cancel: &CancelToken,
) -> Result<u64, CommandError> {
    if !format.is_binary() {
        return Err(CommandError::Validation(format!(
            "{format:?} is a text format; use write_data_file"
        )));
    }
    // A cancel that landed before the first byte: never create the file.
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }
    let (sql, database, schema) = fetcher::resolve_sql_source(request, table)?;

    // The binary dispatch is feature-gated per format (Parquet export T1,
    // PRD F9): a format whose sub-feature is off is a clear validation
    // error naming the missing feature — never a silent fallback to
    // another format, and never a panic. `DataFormat` variants themselves
    // stay ungated so the wire shape is stable across builds. The Parquet
    // dispatch carries the request's `database_type` so the formatter's
    // schema inference can use the dialect mapping (T3/T5).
    //
    // The dispatch lives in its own helper (rather than inline here) so
    // the rest of this function stays reachable — and warning-free — in a
    // build with no binary sub-feature enabled, where every match arm
    // diverges and an inline match would make the tail dead code.
    let formatter = binary_formatter(format, table, dest, request.database_type.as_deref())?;
    let formatter = Arc::new(Mutex::new(formatter));

    // Full ColumnInfo (not just names): the binary formatter needs it for
    // the header row, and a future Parquet formatter needs data types.
    let columns = Arc::new(Mutex::new(Vec::<ColumnInfo>::new()));
    let begun = Arc::new(Mutex::new(false));
    let finished = Arc::new(AtomicU64::new(0));
    let rows_written = Arc::new(AtomicU64::new(0));
    let last_emit_rows = Arc::new(AtomicU64::new(0));
    let format_error = Arc::new(Mutex::new(None::<String>));

    let cb_fmt = Arc::clone(&formatter);
    let cb_cols = Arc::clone(&columns);
    let cb_begun = Arc::clone(&begun);
    let cb_finished = Arc::clone(&finished);
    let cb_rows = Arc::clone(&rows_written);
    let cb_last_emit = Arc::clone(&last_emit_rows);
    let cb_format_error = Arc::clone(&format_error);
    // The stream callback is `Fn` and `'static`, so it polls the shared
    // atomic bit behind the token (`CancelToken::flag`), not the token.
    let cb_cancel_flag = cancel.flag();
    let cb_app = app.progress_callback();
    let cb_table = table.table_name.clone();
    let cb_fallback_cols = table.columns.clone();

    let callback: QueryStreamCallback = Arc::new(move |event: QueryStreamEvent| match event {
        QueryStreamEvent::ExecutionStarted { .. } => {}
        QueryStreamEvent::StatementStart { columns: cols, .. } => {
            {
                let mut cur = lock_export_stream(&cb_cols);
                if cur.is_empty() {
                    *cur = cols;
                }
            }
            let cols = lock_export_stream(&cb_cols).clone();
            if !*lock_export_stream(&cb_begun) {
                match lock_export_stream(&cb_fmt).begin(&cols) {
                    Ok(()) => *lock_export_stream(&cb_begun) = true,
                    Err(error) => {
                        *lock_export_stream(&cb_format_error) = Some(error.to_string());
                    }
                }
            }
        }
        QueryStreamEvent::Rows { rows, .. } => {
            // A source that keeps delivering after the cancel must not get
            // its rows written: stop here; the post-stream check below
            // turns the run into `Cancelled`.
            if cb_cancel_flag.load(Ordering::Relaxed) {
                return;
            }
            // A stream that skips StatementStart still gets a header: fall
            // back to the requested column names, as the text path does.
            if !*lock_export_stream(&cb_begun) {
                let fallback: Vec<ColumnInfo> = if cb_fallback_cols.is_empty() {
                    rows.first()
                        .map(|row| {
                            (0..row.len())
                                .map(|i| ColumnInfo {
                                    name: format!("col_{i}"),
                                    data_type: "text".into(),
                                    nullable: true,
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                } else {
                    cb_fallback_cols
                        .iter()
                        .map(|name| ColumnInfo {
                            name: name.clone(),
                            data_type: "text".into(),
                            nullable: true,
                        })
                        .collect()
                };
                match lock_export_stream(&cb_fmt).begin(&fallback) {
                    Ok(()) => *lock_export_stream(&cb_begun) = true,
                    Err(error) => {
                        *lock_export_stream(&cb_format_error) = Some(error.to_string());
                    }
                }
            }
            if let Err(error) = lock_export_stream(&cb_fmt).rows(&rows) {
                *lock_export_stream(&cb_format_error) = Some(error.to_string());
            }
            let total = cb_rows.fetch_add(rows.len() as u64, Ordering::Relaxed) + rows.len() as u64;
            if total >= cb_last_emit.load(Ordering::Relaxed) + 5000 || total < 5000 {
                cb_last_emit.store(total, Ordering::Relaxed);
                cb_app(ExportProgressEvent {
                    table: cb_table.clone(),
                    rows_written: total,
                });
            }
        }
        QueryStreamEvent::Done { .. } => {
            if cb_cancel_flag.load(Ordering::Relaxed) {
                return;
            }
            let total = cb_rows.load(Ordering::Relaxed);
            cb_app(ExportProgressEvent {
                table: cb_table.clone(),
                rows_written: total,
            });
            if cb_finished.fetch_add(1, Ordering::Relaxed) == 0 {
                if let Err(error) = lock_export_stream(&cb_fmt).finish() {
                    *lock_export_stream(&cb_format_error) = Some(error.to_string());
                }
            }
        }
        QueryStreamEvent::StatementEnd { .. } => {}
    });

    if let Err(error) = fetcher::stream_sql_source(
        state,
        &request.db_session_id,
        &sql,
        database.as_deref(),
        schema.as_deref(),
        &callback,
    )
    .await
    {
        // Cancel wins over the stream's own error: the run stopped because
        // the user asked it to, and the caller removes the partial file.
        if cancel.is_cancelled() {
            return Err(CommandError::Cancelled);
        }
        return Err(error);
    }

    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }

    if let Some(error) = lock_export(&format_error)?.take() {
        return Err(CommandError::Validation(format!(
            "binary export failed: {error}"
        )));
    }

    // Ensure finish runs even if no Done event fired (same tail fallback
    // as the text path); the formatter itself guards against a second call.
    if finished.load(Ordering::Relaxed) == 0 {
        lock_export(&formatter)?.finish()?;
    }

    Ok(rows_written.load(Ordering::Relaxed))
}

/// One entry point for a planned data file: text formats stream through
/// [`write_data_file`], binary formats through [`write_binary_file`]. A DDL
/// prefix only ever accompanies a SQL (text) format — a binary file cannot
/// carry one, so requesting it is a programming error.
pub async fn write_plan_data_file(
    app: &dyn ExportEvents,
    state: &dyn ExportSource,
    request: &ExportTablesRequest,
    table: &TableExportInput,
    format: DataFormat,
    ddl_prefix: Option<&str>,
    dest: &Path,
    cancel: &CancelToken,
) -> Result<u64, CommandError> {
    if format.is_binary() {
        if ddl_prefix.is_some() {
            return Err(CommandError::Validation(format!(
                "{format:?} export cannot carry a DDL prefix"
            )));
        }
        write_binary_file(app, state, request, table, format, dest, cancel).await
    } else {
        write_data_file(app, state, request, table, format, ddl_prefix, dest, cancel).await
    }
}

#[allow(clippy::type_complexity)]
pub fn ensure_header(
    columns: &Arc<Mutex<Vec<String>>>,
    formatter: &Arc<Mutex<StreamFormatter>>,
    sink: &Arc<Mutex<FileSink>>,
    header_done: &Arc<Mutex<bool>>,
    _from_start: bool,
) {
    let mut done = lock_export_stream(header_done);
    if *done {
        return;
    }
    let cols = lock_export_stream(columns);
    if cols.is_empty() {
        return;
    }
    let text = lock_export_stream(formatter).header(&cols);
    if !text.is_empty() {
        if let Err(e) = lock_export_stream(sink).append_str(&text) {
            let _ = e;
        }
    }
    *done = true;
}

pub fn temp_export_dir() -> PathBuf {
    std::env::temp_dir().join(format!("datazen-export-{}", uuid::Uuid::new_v4()))
}

pub async fn run_zip_export(
    app: &dyn ExportEvents,
    state: &dyn ExportSource,
    request: &ExportTablesRequest,
    plans: &[FilePlan<'_>],
    target: &Path,
    cancel: &CancelToken,
) -> Result<u64, CommandError> {
    // A cancel that landed before the first byte: never create the temp dir.
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }
    let staged = has_verified_update(plans)
        .then(|| verified_stage(target))
        .transpose()?;
    let destination = target;
    let target = staged
        .as_ref()
        .map(|file| file.path())
        .unwrap_or(destination);
    let private_dir = staged.as_ref().map(|_| tempfile::tempdir()).transpose()?;
    let temp_dir = private_dir
        .as_ref()
        .map(|dir| dir.path().to_path_buf())
        .unwrap_or_else(temp_export_dir);
    std::fs::create_dir_all(&temp_dir).map_err(CommandError::Io)?;

    let mut rows_total: u64 = 0;
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let mut build_err: Option<CommandError> = None;

    for plan in plans {
        // Stop the batch between tables: a cancel ends the whole run, not
        // just the table in flight.
        if cancel.is_cancelled() {
            build_err = Some(CommandError::Cancelled);
            break;
        }
        let dest = temp_dir.join(plan.filename());
        match plan {
            FilePlan::Ddl { text, .. } => {
                if let Err(e) = std::fs::write(&dest, text.as_bytes()) {
                    build_err = Some(CommandError::Io(e));
                    break;
                }
            }
            FilePlan::Data {
                table,
                format,
                ddl_prefix,
                ..
            } => match write_plan_data_file(
                app,
                state,
                request,
                table,
                *format,
                ddl_prefix.as_deref(),
                &dest,
                cancel,
            )
            .await
            {
                Ok(n) => rows_total += n,
                Err(e) => {
                    build_err = Some(e);
                    break;
                }
            },
        }
        entries.push((plan.filename().to_string(), dest));
    }

    if build_err.is_none() {
        // A cancel that landed while the last table finished must not
        // assemble a zip the user asked to stop.
        if cancel.is_cancelled() {
            build_err = Some(CommandError::Cancelled);
        }
    }
    if build_err.is_none() {
        let file = std::fs::File::create(target).map_err(CommandError::Io)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, path) in &entries {
            if cancel.is_cancelled() {
                build_err = Some(CommandError::Cancelled);
                break;
            }
            if let Err(e) = zip.start_file(name, options) {
                build_err = Some(CommandError::Io(e.into()));
                break;
            }
            // Stream the temp file into the zip in bounded chunks so a single
            // huge table is never loaded into memory at zip time.
            if let Err(e) = stream_file_into_zip(&mut zip, path) {
                build_err = Some(e);
                break;
            }
        }
        if build_err.is_none() {
            if let Err(e) = zip.finish() {
                build_err = Some(CommandError::Io(e.into()));
            }
        }
    }

    let _ = std::fs::remove_dir_all(&temp_dir);

    if let Some(e) = build_err {
        // A cancelled zip leaves no partial archive behind: the staging
        // dir is gone above, and the half-written target goes here.
        if matches!(e, CommandError::Cancelled) {
            let _ = std::fs::remove_file(target);
        }
        return Err(e);
    }
    if let Some(staged) = staged {
        publish_verified(staged, destination, cancel)?;
    }
    Ok(rows_total)
}

/// Copy a file into a `ZipWriter` in bounded chunks.
pub fn stream_file_into_zip<W: std::io::Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    path: &Path,
) -> Result<(), CommandError> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(CommandError::Io)?;
    let mut reader = std::io::BufReader::new(file);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(CommandError::Io)?;
        if n == 0 {
            break;
        }
        zip.write_all(&buf[..n]).map_err(CommandError::Io)?;
    }
    Ok(())
}

pub async fn run_single_export(
    app: &dyn ExportEvents,
    state: &dyn ExportSource,
    request: &ExportTablesRequest,
    plans: &[FilePlan<'_>],
    target: &Path,
    cancel: &CancelToken,
) -> Result<u64, CommandError> {
    // A cancel that landed before the first byte: never create the file.
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }
    if plans.len() == 1 {
        return match &plans[0] {
            FilePlan::Ddl { text, .. } => {
                if cancel.is_cancelled() {
                    return Err(CommandError::Cancelled);
                }
                std::fs::write(target, text.as_bytes()).map_err(CommandError::Io)?;
                Ok(0)
            }
            FilePlan::Data {
                table,
                format,
                ddl_prefix,
                ..
            } => {
                if *format == DataFormat::SqlUpdate {
                    return write_plan_data_file(
                        app,
                        state,
                        request,
                        table,
                        *format,
                        ddl_prefix.as_deref(),
                        target,
                        cancel,
                    )
                    .await;
                }
                match write_plan_data_file(
                    app,
                    state,
                    request,
                    table,
                    *format,
                    ddl_prefix.as_deref(),
                    target,
                    cancel,
                )
                .await
                {
                    Ok(n) => {
                        if cancel.is_cancelled() {
                            let _ = std::fs::remove_file(target);
                            Err(CommandError::Cancelled)
                        } else {
                            Ok(n)
                        }
                    }
                    Err(e) => {
                        // Only a cancel removes the partial file: a real
                        // failure keeps today's behaviour (the partial
                        // file stays for inspection).
                        if cancel.is_cancelled() {
                            let _ = std::fs::remove_file(target);
                            Err(CommandError::Cancelled)
                        } else {
                            Err(e)
                        }
                    }
                }
            }
        };
    }

    // Binary + multiple plans must never reach the text-merge branch below:
    // concatenating XLSX bytes would corrupt the file. `prepare_export`
    // already routes every multi-plan non-SQL export to zip; this guard is
    // the second line of defence for direct callers.
    if plans
        .iter()
        .any(|plan| matches!(plan, FilePlan::Data { format, .. } if format.is_binary()))
    {
        return Err(CommandError::Validation(
            "binary export with multiple files must use zip output".into(),
        ));
    }

    // Multiple files -> combine into one target, streaming each table's temp
    // file through the sink in bounded chunks so the whole export is never
    // held in memory (only one table's temp file at a time, on disk).
    let staged = has_verified_update(plans)
        .then(|| verified_stage(target))
        .transpose()?;
    let destination = target;
    let target = staged
        .as_ref()
        .map(|file| file.path())
        .unwrap_or(destination);
    let mut sink = FileSink::create(target)?;
    let mut rows_total: u64 = 0;
    for plan in plans {
        // Stop the batch between tables: a cancel ends the whole run, not
        // just the table in flight.
        if cancel.is_cancelled() {
            let _ = std::fs::remove_file(target);
            return Err(CommandError::Cancelled);
        }
        sink.append_str(&format!("-- ===== {} =====\n\n", plan.filename()))?;
        match plan {
            FilePlan::Ddl { text, .. } => {
                sink.append_str(text)?;
            }
            FilePlan::Data {
                table,
                format,
                ddl_prefix,
                ..
            } => {
                let temporary = staged
                    .as_ref()
                    .map(|_| tempfile::NamedTempFile::new().map(|file| file.into_temp_path()))
                    .transpose()?;
                let tmp = temporary
                    .as_ref()
                    .map(|path| path.to_path_buf())
                    .unwrap_or_else(temp_export_dir);
                let n = match write_plan_data_file(
                    app,
                    state,
                    request,
                    table,
                    *format,
                    ddl_prefix.as_deref(),
                    &tmp,
                    cancel,
                )
                .await
                {
                    Ok(n) => n,
                    Err(e) => {
                        let _ = std::fs::remove_file(&tmp);
                        if cancel.is_cancelled() {
                            let _ = std::fs::remove_file(target);
                            return Err(CommandError::Cancelled);
                        }
                        return Err(e);
                    }
                };
                rows_total += n;
                stream_bytes_to_sink(&tmp, &mut sink)?;
                let _ = std::fs::remove_file(&tmp);
            }
        }
        sink.append_str("\n\n")?;
    }
    if cancel.is_cancelled() {
        let _ = std::fs::remove_file(target);
        return Err(CommandError::Cancelled);
    }
    sink.flush()?;
    drop(sink);
    if let Some(staged) = staged {
        publish_verified(staged, destination, cancel)?;
    }
    Ok(rows_total)
}

/// Stream a whole temp file into an [`FileSink`] in bounded chunks (copies the
/// temp file onto the final target without ever holding it in RAM).
pub fn stream_bytes_to_sink(path: &Path, sink: &mut FileSink) -> Result<(), CommandError> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(CommandError::Io)?;
    let mut reader = std::io::BufReader::new(file);
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(CommandError::Io)?;
        if n == 0 {
            break;
        }
        sink.append_bytes(&buf[..n])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Main command
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn request(mode: ExportMode, data_format: DataFormat) -> ExportTablesRequest {
        ExportTablesRequest {
            db_session_id: "sess-1".into(),
            cancel_token: None,
            database_type: None,
            database: None,
            schema: None,
            mode,
            data_format,
            output_mode: OutputMode::Single,
            tables: vec![TableExportInput {
                table_name: "users".into(),
                schema: None,
                columns: vec![],
                ddl: Some("CREATE TABLE users (id INT);".into()),
                source: TableDataSource::Table,
                primary_key: None,
            }],
        }
    }

    #[test]
    fn default_export_name_uses_sql_for_structure_only() {
        // A structure-only export only ever produces DDL text, whatever the
        // data format says — naming it .xlsx would mislabel DDL as a workbook.
        let name =
            default_export_name(&request(ExportMode::StructureOnly, DataFormat::Xlsx), false);
        assert!(name.starts_with("export_structure_"), "{name}");
        assert!(name.ends_with(".sql"), "{name}");

        let name = default_export_name(&request(ExportMode::StructureOnly, DataFormat::Csv), false);
        assert!(name.ends_with(".sql"), "{name}");

        // Multi-table structure_only also stays a single merged .sql file
        // (every plan is {base}.sql, so prepare_export never routes to zip).
        let mut multi = request(ExportMode::StructureOnly, DataFormat::Xlsx);
        multi.tables.push(TableExportInput {
            table_name: "orders".into(),
            schema: None,
            columns: vec![],
            ddl: Some("CREATE TABLE orders (id INT);".into()),
            source: TableDataSource::Table,
            primary_key: None,
        });
        let (_, use_zip) = prepare_export(&multi).unwrap();
        assert!(!use_zip);
        let name = default_export_name(&multi, use_zip);
        assert!(name.ends_with(".sql"), "{name}");
    }

    #[test]
    fn default_export_name_keeps_format_extension_for_data_exports() {
        let name = default_export_name(&request(ExportMode::DataOnly, DataFormat::Xlsx), false);
        assert!(name.starts_with("export_data_"), "{name}");
        assert!(name.ends_with(".xlsx"), "{name}");
    }

    #[test]
    fn default_export_name_uses_zip_when_zipped() {
        let name = default_export_name(
            &request(ExportMode::DataAndStructure, DataFormat::Xlsx),
            true,
        );
        assert!(name.starts_with("export_full_"), "{name}");
        assert!(name.ends_with(".zip"), "{name}");
    }
}
