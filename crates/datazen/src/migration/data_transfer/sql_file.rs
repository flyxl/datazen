//! Server-owned SQL-file output for Data Transfer.
//!
//! The native save dialog registers a destination path and returns only an
//! opaque token to the webview. Execution writes a sibling temporary file and
//! publishes it with a single rename after every selected table has rendered
//! successfully. A failed or cancelled transfer therefore never leaves a
//! partially written SQL file at the requested destination.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::{LazyLock, Mutex};

use datazen_driver_api::{DatabaseDriver, LegacySqlDialect, SqlDialect, TableSchema};
use flate2::write::GzEncoder;
use flate2::Compression;
use uuid::Uuid;

use super::error::TransferError;
use super::execute::active_column_mappings;
use super::model::{
    ColumnMapping, DdlPreviewItem, DdlPreviewKind, SqlFileCompression, SqlFileEncoding,
    TableExecutionResult, TableInspectResult, TransferExecutionResult, TransferJob, TransferMode,
    WriteMode,
};
use crate::migration::data_transfer::transfer::adapter::{SyncSourceAdapter, SyncTargetAdapter};
use crate::migration::data_transfer::transfer::ir::{IRDefault, IRType};
use datazen_driver_api::sql_identifiers::{qualify_relation_sql, quote_ident_sql};
use datazen_driver_api::{ConnectionHandle, Value};

pub use super::sql_structure::build_structure_plan;

static PATHS: LazyLock<Mutex<HashMap<String, PathBuf>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Register a native-dialog-selected SQL path and return its opaque handle.
pub fn register_path(path: PathBuf) -> Result<String, TransferError> {
    validate_path(&path)?;
    let token = Uuid::new_v4().to_string();
    PATHS
        .lock()
        .map_err(|_| TransferError::validation("SQL file destination registry is unavailable"))?
        .insert(token.clone(), path);
    Ok(token)
}

pub fn resolve_path(token: &str) -> Result<PathBuf, TransferError> {
    if token.trim().is_empty() {
        return Err(TransferError::validation(
            "SQL file destination token is empty",
        ));
    }
    let path = PATHS
        .lock()
        .map_err(|_| TransferError::validation("SQL file destination registry is unavailable"))?
        .get(token)
        .cloned()
        .ok_or_else(|| TransferError::validation("SQL file destination is unknown or expired"))?;
    validate_path(&path)?;
    Ok(path)
}

/// Resolve a SQL-file rendering dialect from the registered driver factories.
/// A missing selection deliberately returns the live source driver so older
/// plans keep their source-dialect behavior.
pub fn resolve_target_driver(
    source_driver: Arc<dyn DatabaseDriver>,
    target: &super::model::SqlFileTarget,
) -> Result<Arc<dyn DatabaseDriver>, TransferError> {
    let Some(database_type) = target.normalized_database_type() else {
        return Ok(source_driver);
    };
    let driver = datazen_driver_api::create_driver(database_type).ok_or_else(|| {
        TransferError::validation(format!(
            "SQL file target dialect '{database_type}' is not registered in this build"
        ))
    })?;
    if !matches!(
        driver.driver_category(),
        datazen_driver_api::DriverCategory::Sql
    ) {
        return Err(TransferError::validation(format!(
            "SQL file target dialect '{database_type}' is not a SQL driver"
        )));
    }
    if driver.driver_type() != database_type {
        return Err(TransferError::validation(format!(
            "SQL file target dialect '{database_type}' resolved to '{}', which is not a stable driver id",
            driver.driver_type()
        )));
    }
    Ok(driver)
}

/// Validate that the requested catalog/schema pair has an unambiguous
/// meaning in the selected SQL dialect. Silently dropping one qualifier
/// would produce a file that looks scoped while writing into the session's
/// default namespace.
pub fn validate_target_scope_for_driver(
    driver: &dyn DatabaseDriver,
    target: &super::model::SqlFileTarget,
) -> Result<(), TransferError> {
    let driver_type = driver.driver_type();
    validate_target_scope_for_family(&driver_type, target)
}

fn validate_target_scope_for_family(
    driver_type: &str,
    target: &super::model::SqlFileTarget,
) -> Result<(), TransferError> {
    target.validate_qualifiers()?;
    let family = driver_type.to_ascii_lowercase();
    let database = target.normalized_database();
    let schema = target.normalized_schema();
    match family.as_str() {
        "mysql" | "mariadb" | "clickhouse" => {
            if schema.is_some() {
                return Err(TransferError::validation(format!(
                    "SQL file target dialect '{}' accepts a database/catalog qualifier but not a separate schema",
                    driver_type
                )));
            }
        }
        "sqlserver" => {}
        "postgresql" | "sqlite" | "duckdb" => {
            if database.is_some() {
                return Err(TransferError::validation(format!(
                    "SQL file target dialect '{}' cannot qualify a relation with a database/catalog; use schema",
                    driver_type
                )));
            }
        }
        _ => {
            if database.is_some() || schema.is_some() {
                return Err(TransferError::validation(format!(
                    "SQL file target dialect '{}' does not advertise database/catalog or schema qualification",
                    driver_type
                )));
            }
        }
    }
    Ok(())
}

fn validate_path(path: &Path) -> Result<(), TransferError> {
    if !path.is_absolute() {
        return Err(TransferError::validation(
            "SQL file destination must be an absolute path",
        ));
    }
    if !has_supported_sql_suffix(path) {
        return Err(TransferError::validation(
            "SQL file destination must use the .sql or .sql.gz extension",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| TransferError::validation("SQL file destination has no parent directory"))?;
    let metadata = fs::metadata(parent).map_err(|error| {
        TransferError::validation(format!(
            "SQL file destination directory is unavailable: {error}"
        ))
    })?;
    if !metadata.is_dir() {
        return Err(TransferError::validation(
            "SQL file destination parent is not a directory",
        ));
    }
    if path.file_name().is_none() {
        return Err(TransferError::validation(
            "SQL file destination has no file name",
        ));
    }
    Ok(())
}

fn has_supported_sql_suffix(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    name.to_ascii_lowercase().ends_with(".sql") || name.to_ascii_lowercase().ends_with(".sql.gz")
}

pub fn validate_output_path(
    path: &Path,
    compression: SqlFileCompression,
) -> Result<(), TransferError> {
    validate_path(path)?;
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return Err(TransferError::validation(
            "SQL file destination has no valid UTF-8 file name",
        ));
    };
    let lower = name.to_ascii_lowercase();
    let expected = match compression {
        SqlFileCompression::None => lower.ends_with(".sql") && !lower.ends_with(".sql.gz"),
        SqlFileCompression::Gzip => lower.ends_with(".sql.gz"),
    };
    if !expected {
        return Err(TransferError::validation(match compression {
            SqlFileCompression::None => "uncompressed SQL output must use the .sql extension",
            SqlFileCompression::Gzip => "gzip SQL output must use the .sql.gz extension",
        }));
    }
    Ok(())
}

enum SqlFileWriter {
    Plain(BufWriter<File>),
    Gzip(GzEncoder<BufWriter<File>>),
}

impl SqlFileWriter {
    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(writer) => writer.write_all(bytes),
            Self::Gzip(writer) => writer.write_all(bytes),
        }
    }

    fn finish(self) -> std::io::Result<()> {
        let mut writer = match self {
            Self::Plain(writer) => writer,
            Self::Gzip(writer) => writer.finish()?,
        };
        writer.flush()?;
        writer.get_ref().sync_all()
    }
}

struct AtomicSqlFile {
    destination: PathBuf,
    temporary: PathBuf,
    encoding: SqlFileEncoding,
    writer: Option<SqlFileWriter>,
}

#[cfg(not(windows))]
fn publish_staged_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    // POSIX rename replaces an existing destination as one atomic operation.
    fs::rename(temporary, destination)
}

#[cfg(windows)]
fn publish_staged_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    // Windows' std::fs::rename does not replace an existing file. MoveFileExW
    // with REPLACE_EXISTING keeps the sibling staging file and destination on
    // the same volume while providing the corresponding atomic replacement.
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let temporary: Vec<u16> = temporary.as_os_str().encode_wide().chain(once(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect();
    let replaced = unsafe {
        MoveFileExW(
            temporary.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl AtomicSqlFile {
    /// Test-only convenience constructors; production callers always go through
    /// [`Self::create_with_format`] with an explicit compression choice.
    #[cfg(test)]
    fn create(destination: PathBuf) -> Result<Self, TransferError> {
        Self::create_with_format(destination, SqlFileEncoding::Utf8, SqlFileCompression::None)
    }

    #[cfg(test)]
    fn create_with_encoding(
        destination: PathBuf,
        encoding: SqlFileEncoding,
    ) -> Result<Self, TransferError> {
        Self::create_with_format(destination, encoding, SqlFileCompression::None)
    }

    fn create_with_format(
        destination: PathBuf,
        encoding: SqlFileEncoding,
        compression: SqlFileCompression,
    ) -> Result<Self, TransferError> {
        validate_path(&destination)?;
        validate_output_path(&destination, compression)?;
        let parent = destination
            .parent()
            .ok_or_else(|| TransferError::validation("SQL file destination has no parent"))?;
        for _ in 0..8 {
            let temporary = parent.join(format!(
                ".{}.{}.tmp",
                destination
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or("datazen"),
                Uuid::new_v4()
            ));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&temporary) {
                Ok(file) => {
                    let mut writer = match compression {
                        SqlFileCompression::None => SqlFileWriter::Plain(BufWriter::new(file)),
                        SqlFileCompression::Gzip => SqlFileWriter::Gzip(GzEncoder::new(
                            BufWriter::new(file),
                            Compression::default(),
                        )),
                    };
                    let marker = match encoding {
                        SqlFileEncoding::Utf8 => None,
                        SqlFileEncoding::Utf8Bom => Some([0xEF, 0xBB, 0xBF].as_slice()),
                        SqlFileEncoding::Utf16Le => Some([0xFF, 0xFE].as_slice()),
                        SqlFileEncoding::Utf16Be => Some([0xFE, 0xFF].as_slice()),
                    };
                    if let Some(marker) = marker {
                        if let Err(error) = writer.write_all(marker) {
                            let _ = fs::remove_file(&temporary);
                            return Err(TransferError::validation(format!(
                                "cannot write SQL file encoding marker: {error}"
                            )));
                        }
                    }
                    return Ok(Self {
                        destination,
                        temporary,
                        encoding,
                        writer: Some(writer),
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(TransferError::validation(format!(
                        "cannot create SQL file staging file: {error}"
                    )));
                }
            }
        }
        Err(TransferError::validation(
            "cannot allocate SQL file staging path",
        ))
    }

    fn line(&mut self, text: &str) -> Result<(), TransferError> {
        let bytes = encode_line(text, self.encoding);
        self.writer
            .as_mut()
            .ok_or_else(|| TransferError::validation("SQL file writer is already finished"))?
            .write_all(&bytes)
            .map_err(|error| TransferError::validation(format!("cannot write SQL file: {error}")))
    }

    fn finish(mut self) -> Result<(), TransferError> {
        let writer = self
            .writer
            .take()
            .ok_or_else(|| TransferError::validation("SQL file writer is already finished"))?;
        writer.finish().map_err(|error| {
            TransferError::validation(format!("cannot finalize SQL file: {error}"))
        })?;
        publish_staged_file(&self.temporary, &self.destination)
            .map_err(|error| TransferError::validation(format!("cannot publish SQL file: {error}")))
    }
}

fn encode_line(text: &str, encoding: SqlFileEncoding) -> Vec<u8> {
    match encoding {
        SqlFileEncoding::Utf8 | SqlFileEncoding::Utf8Bom => {
            let mut bytes = text.as_bytes().to_vec();
            bytes.push(b'\n');
            bytes
        }
        SqlFileEncoding::Utf16Le | SqlFileEncoding::Utf16Be => {
            let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
            for unit in text.encode_utf16().chain(std::iter::once('\n' as u16)) {
                let encoded = if matches!(encoding, SqlFileEncoding::Utf16Le) {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                bytes.extend_from_slice(&encoded);
            }
            bytes
        }
    }
}

impl Drop for AtomicSqlFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temporary);
    }
}

fn qualify_target_relation(
    driver: &dyn DatabaseDriver,
    database: Option<&str>,
    schema: Option<&str>,
    table: &str,
) -> String {
    let family = driver.driver_type().to_ascii_lowercase();
    if family == "sqlserver" {
        return qualify_sqlserver_target_relation(database, schema, table);
    }
    qualify_relation_sql(&family, database, schema, table, driver.quote_char())
}

fn qualify_sqlserver_target_relation(
    database: Option<&str>,
    schema: Option<&str>,
    table: &str,
) -> String {
    let effective_schema = schema.or_else(|| database.map(|_| "dbo"));
    [database, effective_schema, Some(table)]
        .into_iter()
        .flatten()
        .map(quote_sqlserver_ident)
        .collect::<Vec<_>>()
        .join(".")
}

fn quote_sqlserver_ident(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

fn effective_target_scope(job: &TransferJob) -> (Option<&str>, Option<&str>) {
    let (database, schema) = match job.sql_file_target.as_ref() {
        Some(target)
            if target.normalized_database().is_some() || target.normalized_schema().is_some() =>
        {
            (target.normalized_database(), target.normalized_schema())
        }
        // Preserve the legacy source-schema fallback for old SQL-file plans
        // that did not carry an explicit target scope.
        _ => (None, job.source.schema.as_deref()),
    };
    (database, schema)
}

fn effective_target_schema(job: &TransferJob) -> Option<&str> {
    effective_target_scope(job).1
}

pub fn target_table_ref(driver: &dyn DatabaseDriver, job: &TransferJob, table: &str) -> String {
    let (database, schema) = effective_target_scope(job);
    qualify_target_relation(driver, database, schema, table)
}

/// A custom DDL string is an opaque dialect-specific escape hatch. It cannot
/// be safely re-rendered when the SQL-file target dialect differs from the
/// source, so reject it before preview and execution instead of emitting a
/// source-dialect statement into a target-dialect artifact.
pub fn validate_target_dialect_job(job: &TransferJob) -> Result<(), TransferError> {
    let Some(target) = job.sql_file_target.as_ref() else {
        return Ok(());
    };
    target.validate_qualifiers()?;
    if job.mode == TransferMode::Data && job.write_mode == WriteMode::DropCreateInsert {
        return Err(TransferError::unsupported(
            "SQL-file Data-only transfer cannot use Drop + Create + Insert because Data mode does not emit CREATE TABLE; select Structure + Data or choose Insert/Truncate + Insert",
        ));
    }
    if target.has_explicit_scope()
        && job.tables.iter().any(|mapping| {
            mapping.enabled
                && mapping
                    .ddl_override
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|ddl| !ddl.is_empty())
        })
    {
        return Err(TransferError::validation(
            "custom SQL-file DDL cannot be combined with an explicit target database/schema; clear the DDL override and preview again",
        ));
    }
    if target.normalized_database_type().is_none() {
        return Ok(());
    }
    if job.tables.iter().any(|mapping| {
        mapping.enabled
            && mapping
                .ddl_override
                .as_deref()
                .map(str::trim)
                .is_some_and(|ddl| !ddl.is_empty())
    }) {
        return Err(TransferError::validation(
            "custom SQL-file DDL is unavailable with an explicit target dialect; clear the DDL override and preview again",
        ));
    }
    Ok(())
}

fn source_table_ref(driver: &dyn DatabaseDriver, job: &TransferJob, table: &str) -> String {
    qualify_relation_sql(
        &driver.driver_type(),
        Some(&job.source.database),
        job.source.schema.as_deref(),
        table,
        driver.quote_char(),
    )
}

pub fn create_table_sql(
    driver: &dyn DatabaseDriver,
    job: &TransferJob,
    table: &TableInspectResult,
    schema: &TableSchema,
) -> Result<String, TransferError> {
    let mappings = active_column_mappings(&table.column_mappings);
    if mappings.is_empty() {
        return Err(TransferError::validation(format!(
            "table '{}' has no active column mappings",
            table.source_table
        )));
    }
    let columns = mappings
        .iter()
        .map(|mapping| {
            let source = schema
                .columns
                .iter()
                .find(|column| column.name == mapping.source_column)
                .ok_or_else(|| {
                    TransferError::validation(format!(
                        "source column '{}' not found",
                        mapping.source_column
                    ))
                })?;
            let mut ddl = format!(
                "{} {}",
                quote_ident_sql(&mapping.target_column, driver.quote_char()),
                mapping
                    .target_native_type
                    .as_deref()
                    .unwrap_or(&source.data_type)
            );
            if !source.nullable {
                ddl.push_str(" NOT NULL");
            }
            if let Some(default) = source.default_value.as_deref() {
                if !default.trim().is_empty() {
                    ddl.push_str(" DEFAULT ");
                    ddl.push_str(default);
                }
            }
            Ok(ddl)
        })
        .collect::<Result<Vec<_>, TransferError>>()?;
    let mut parts = columns;
    let mapped_primary_keys: Vec<String> = schema
        .effective_primary_keys()
        .into_iter()
        .filter_map(|key| mappings.iter().find(|mapping| mapping.source_column == key))
        .map(|mapping| quote_ident_sql(&mapping.target_column, driver.quote_char()))
        .collect();
    if !mapped_primary_keys.is_empty() {
        parts.push(format!("PRIMARY KEY ({})", mapped_primary_keys.join(", ")));
    }
    Ok(format!(
        "CREATE TABLE IF NOT EXISTS {} ({})",
        target_table_ref(driver, job, &table.target_table),
        parts.join(", ")
    ))
}

/// Render a CREATE statement through the target dialect's IR adapter. Source
/// metadata and defaults are interpreted by the source adapter; identifiers,
/// native types, defaults, and constraints are emitted by the target adapter.
pub fn create_table_sql_with_target(
    source_adapter: &dyn SyncSourceAdapter,
    target_adapter: &dyn SyncTargetAdapter,
    target_driver: &dyn DatabaseDriver,
    job: &TransferJob,
    table: &TableInspectResult,
    schema: &TableSchema,
) -> Result<String, TransferError> {
    let mappings = active_column_mappings(&table.column_mappings);
    if mappings.is_empty() {
        return Err(TransferError::validation(format!(
            "table '{}' has no active column mappings",
            table.source_table
        )));
    }
    let mapping = job
        .tables
        .iter()
        .find(|mapping| mapping.source_table == table.source_table);
    let mut ir = source_adapter.table_to_ir(schema, None);
    ir.name = table.target_table.clone();
    if let Some(mapping) = mapping {
        super::structure::apply_column_type_overrides(&mut ir, mapping, target_adapter)?;
    }
    for column in &ir.columns {
        if let Some(default) = &column.default_expr {
            if matches!(default, IRDefault::RawExpression(_))
                || target_adapter.format_default(default).is_none()
            {
                return Err(TransferError::unsupported(format!(
                    "default on '{}.{}' cannot be rendered by the SQL-file target without loss",
                    table.source_table, column.name
                )));
            }
            if !crate::migration::data_transfer::transfer::ddl::transfer_column_default_is_supported(
                &column.ir_type,
                target_adapter,
            ) {
                return Err(TransferError::unsupported(format!(
                    "default on '{}.{}' cannot be represented by the SQL-file target type",
                    table.source_table, column.name
                )));
            }
        }
    }
    Ok(
        crate::migration::data_transfer::transfer::ddl::build_transfer_create_table_ddl_ref(
            &ir,
            target_adapter,
            &target_table_ref(target_driver, job, &table.target_table),
        ),
    )
}

/// Reject source native types for which the registered IR bridge has no safe
/// cross-dialect representation. Falling back to the source type would emit
/// SQL that looks valid while changing the target schema semantics.
pub fn validate_target_ir(
    source_adapter: &dyn SyncSourceAdapter,
    source_driver: &dyn DatabaseDriver,
    target_driver: &dyn DatabaseDriver,
    schemas: &HashMap<String, TableSchema>,
    inspected: &[TableInspectResult],
) -> Result<(), TransferError> {
    if source_driver.sync_family() == target_driver.sync_family() {
        return Ok(());
    }
    let selected: std::collections::HashSet<&str> = inspected
        .iter()
        .filter(|table| table.enabled)
        .map(|table| table.source_table.as_str())
        .collect();
    for (table, schema) in schemas
        .iter()
        .filter(|(table, _)| selected.contains(table.as_str()))
    {
        for column in &source_adapter.table_to_ir(schema, None).columns {
            if let IRType::Other(native) = &column.ir_type {
                return Err(TransferError::unsupported(format!(
                    "target dialect '{}' has no safe IR mapping for {}.{} ({native})",
                    target_driver.driver_type(),
                    table,
                    column.name
                )));
            }
            if let Some(IRDefault::RawExpression(expression)) = &column.default_expr {
                return Err(TransferError::unsupported(format!(
                    "target dialect '{}' cannot safely preserve default expression on {}.{} ({expression})",
                    target_driver.driver_type(),
                    table,
                    column.name
                )));
            }
        }
    }
    Ok(())
}

/// Test-only single-row convenience over [`insert_sql_batch`]; production callers
/// go through the batch form directly.
#[cfg(test)]
fn insert_sql(
    driver: &dyn DatabaseDriver,
    job: &TransferJob,
    table: &TableInspectResult,
    mappings: &[&ColumnMapping],
    row: &[Option<Value>],
) -> Result<String, TransferError> {
    insert_sql_batch(driver, job, table, mappings, &[row.to_vec()])
}

fn mapped_insert_target_columns(mappings: &[&ColumnMapping]) -> Vec<String> {
    mappings
        .iter()
        .map(|mapping| mapping.target_column.clone())
        .collect()
}

fn insert_sql_batch(
    driver: &dyn DatabaseDriver,
    job: &TransferJob,
    table: &TableInspectResult,
    mappings: &[&ColumnMapping],
    rows: &[Vec<Option<Value>>],
) -> Result<String, TransferError> {
    let columns = mappings
        .iter()
        .map(|mapping| quote_ident_sql(&mapping.target_column, driver.quote_char()))
        .collect::<Vec<_>>();
    let values = rows
        .iter()
        .map(|row| {
            if mappings.len() != row.len() {
                return Err(TransferError::validation(format!(
                    "projected row has {} values, expected {}",
                    row.len(),
                    mappings.len()
                )));
            }
            let values = row
                .iter()
                .map(|value| {
                    // 字面量渲染来自 SqlDialect 契约，旧驱动 API 逐条转发。
                    LegacySqlDialect::new(driver)
                        .try_format_sql_literal(value)
                        .map_err(|error| TransferError::unsupported(error.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("({})", values.join(", ")))
        })
        .collect::<Result<Vec<_>, TransferError>>()?;
    render_sql_file_insert(
        driver,
        &target_table_ref(driver, job, &table.target_table),
        &columns.join(", "),
        &values.join(", "),
    )
}

fn render_sql_file_insert(
    driver: &dyn DatabaseDriver,
    target_table: &str,
    columns: &str,
    values: &str,
) -> Result<String, TransferError> {
    let prefix = format!("INSERT INTO {target_table} ({columns})");
    let marker = loop {
        let candidate = format!(
            "/*DATAZEN_TRANSFER_IDENTITY_OVERRIDE_{}*/",
            Uuid::new_v4().simple()
        );
        if !prefix.contains(&candidate) && !values.contains(&candidate) {
            break candidate;
        }
    };
    let template = format!("{prefix} {marker} VALUES {values}");
    driver
        .render_transfer_sql_file_insert(&template, &marker)
        .map_err(|error| TransferError::unsupported(error.to_string()))
}

/// Test-only single-row convenience over [`insert_sql_with_target_batch`];
/// production callers go through the batch form directly.
#[cfg(test)]
fn insert_sql_with_target(
    target_driver: &dyn DatabaseDriver,
    target_adapter: &dyn SyncTargetAdapter,
    source_column_ir_types: &HashMap<String, IRType>,
    job: &TransferJob,
    table: &TableInspectResult,
    mappings: &[&ColumnMapping],
    row: &[Option<Value>],
) -> Result<String, TransferError> {
    insert_sql_with_target_batch(
        target_driver,
        target_adapter,
        source_column_ir_types,
        job,
        table,
        mappings,
        &[row.to_vec()],
    )
}

fn insert_sql_with_target_batch(
    target_driver: &dyn DatabaseDriver,
    target_adapter: &dyn SyncTargetAdapter,
    source_column_ir_types: &HashMap<String, IRType>,
    job: &TransferJob,
    table: &TableInspectResult,
    mappings: &[&ColumnMapping],
    rows: &[Vec<Option<Value>>],
) -> Result<String, TransferError> {
    let columns = mappings
        .iter()
        .map(|mapping| target_adapter.quote_ident(&mapping.target_column))
        .collect::<Vec<_>>();
    let values = rows
        .iter()
        .map(|row| {
            if mappings.len() != row.len() {
                return Err(TransferError::validation(format!(
                    "projected row has {} values, expected {}",
                    row.len(),
                    mappings.len()
                )));
            }
            let row_values = mappings
                .iter()
                .zip(row.iter())
                .map(|(mapping, value)| {
                    let ir_type = source_column_ir_types
                        .get(&mapping.source_column)
                        .ok_or_else(|| {
                            TransferError::validation(format!(
                                "missing IR type for {}.{}",
                                table.source_table, mapping.source_column
                            ))
                        })?;
                    let transformed = target_adapter.transform_value(value, ir_type);
                    if value.is_some() && transformed.is_none() {
                        return Err(TransferError::validation(format!(
                            "target dialect '{}' cannot represent {}.{}",
                            target_driver.driver_type(),
                            table.source_table,
                            mapping.source_column
                        )));
                    }
                    Ok(target_adapter.format_literal(&transformed, ir_type))
                })
                .collect::<Result<Vec<_>, TransferError>>()?;
            Ok(format!("({})", row_values.join(", ")))
        })
        .collect::<Result<Vec<_>, TransferError>>()?;
    render_sql_file_insert(
        target_driver,
        &target_table_ref(target_driver, job, &table.target_table),
        &columns.join(", "),
        &values.join(", "),
    )
}

/// Execute a transfer into one atomically published SQL file using the source
/// dialect for identifiers, DDL, and literal formatting. This wrapper keeps
/// the original source-dialect contract for old callers and plans.
pub async fn execute(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    job: &TransferJob,
    inspected: &[TableInspectResult],
    source_schemas: &HashMap<String, TableSchema>,
    destination: PathBuf,
    cancelled: Option<Arc<AtomicBool>>,
) -> Result<TransferExecutionResult, TransferError> {
    execute_with_target(
        driver,
        driver,
        None,
        None,
        handle,
        job,
        inspected,
        source_schemas,
        destination,
        cancelled,
        None,
    )
    .await
}

/// Execute a SQL-file transfer with independent source and target dialects.
/// Source scanning remains owned by `source_driver`; the target driver and IR
/// adapters own every emitted identifier, type, default, and literal.
pub async fn execute_with_target(
    source_driver: &dyn DatabaseDriver,
    target_driver: &dyn DatabaseDriver,
    source_adapter: Option<&dyn SyncSourceAdapter>,
    target_adapter: Option<&dyn SyncTargetAdapter>,
    handle: &ConnectionHandle,
    job: &TransferJob,
    inspected: &[TableInspectResult],
    source_schemas: &HashMap<String, TableSchema>,
    destination: PathBuf,
    cancelled: Option<Arc<AtomicBool>>,
    immutable_structure: Option<&[DdlPreviewItem]>,
) -> Result<TransferExecutionResult, TransferError> {
    let ir_rendering = source_adapter.zip(target_adapter);
    if (source_adapter.is_some()) != (target_adapter.is_some()) {
        return Err(TransferError::validation(
            "SQL file target requires both source and target IR adapters",
        ));
    }
    if let Some(source_adapter) = source_adapter {
        super::structure::validate_transfer_source_columns(
            job,
            inspected,
            source_schemas,
            source_adapter,
        )?;
        if let Some(target_adapter) = target_adapter {
            super::structure::validate_transfer_column_types(
                job,
                inspected,
                source_schemas,
                source_adapter,
                target_adapter,
            )?;
        }
        validate_target_ir(
            source_adapter,
            source_driver,
            target_driver,
            source_schemas,
            inspected,
        )?;
    }
    validate_target_dialect_job(job)?;
    if let Some(target) = job.sql_file_target.as_ref() {
        validate_target_scope_for_driver(target_driver, target)?;
    }
    job.options.validate()?;
    let encoding = job
        .sql_file_target
        .as_ref()
        .map(|target| target.normalized_encoding())
        .unwrap_or_default();
    let compression = job
        .sql_file_target
        .as_ref()
        .map(|target| target.normalized_compression())
        .unwrap_or_default();
    let mut output = AtomicSqlFile::create_with_format(destination, encoding, compression)?;
    output.line("-- DataZen Data Transfer SQL export")?;
    output.line(target_driver.transfer_sql_file_begin_transaction())?;
    let mut results = Vec::new();
    let mut total = 0u64;
    let mut partial = false;

    let structure_mode = matches!(
        job.mode,
        TransferMode::Structure | TransferMode::StructureAndData
    );
    let structure_plan = if structure_mode {
        match immutable_structure {
            Some(statements) => Some(statements.to_vec()),
            None => Some(build_structure_plan(
                source_adapter,
                target_adapter,
                target_driver,
                job,
                inspected,
                source_schemas,
            )?),
        }
    } else {
        None
    };

    // Destructive table preambles are emitted before any CREATE statement so
    // the structure sequence remains tables-first and deterministic.
    for table in inspected
        .iter()
        .filter(|table| table.enabled && !table.source_table.is_empty())
    {
        let target_ref = target_table_ref(target_driver, job, &table.target_table);
        if matches!(job.write_mode, WriteMode::DropCreateInsert) {
            output.line(&format!("DROP TABLE IF EXISTS {target_ref};"))?;
        } else if matches!(job.write_mode, WriteMode::TruncateInsert) {
            output.line(&format!("TRUNCATE TABLE {target_ref};"))?;
        }
    }

    if let Some(statements) = &structure_plan {
        let enabled: std::collections::HashSet<&str> = inspected
            .iter()
            .filter(|table| table.enabled)
            .map(|table| table.source_table.as_str())
            .collect();
        for statement in statements {
            if !enabled.contains(statement.source_table.as_str())
                || statement
                    .depends_on
                    .iter()
                    .any(|dependency| !enabled.contains(dependency.as_str()))
            {
                return Err(TransferError::validation(format!(
                    "SQL-file structure statement for '{}' depends on an unselected table",
                    statement.source_table
                )));
            }
        }
        // CREATE TABLE statements must precede data. Secondary indexes and
        // foreign keys are deliberately deferred until after the data loop so
        // child/parent inserts and cyclic graphs do not fail during loading.
        for statement in statements
            .iter()
            .filter(|statement| matches!(statement.kind, DdlPreviewKind::Table))
        {
            output.line(&format!("{};", statement.ddl))?;
        }
    }

    for table in inspected
        .iter()
        .filter(|table| table.enabled && !table.source_table.is_empty())
    {
        if cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            partial = true;
            break;
        }
        let mappings = active_column_mappings(&table.column_mappings);
        let Some(schema) = source_schemas.get(&table.source_table) else {
            partial = true;
            results.push(TableExecutionResult {
                source_table: table.source_table.clone(),
                target_table: table.target_table.clone(),
                rows_inserted: Some(0),
                success: false,
                error: Some("source schema not loaded".into()),
                outcome: None,
            });
            if job.options.stop_on_error {
                break;
            }
            continue;
        };
        let mapping = job
            .tables
            .iter()
            .find(|mapping| mapping.source_table == table.source_table);
        if !matches!(
            job.mode,
            TransferMode::Data | TransferMode::StructureAndData
        ) {
            results.push(TableExecutionResult {
                source_table: table.source_table.clone(),
                target_table: table.target_table.clone(),
                rows_inserted: Some(0),
                success: true,
                error: None,
                outcome: None,
            });
            continue;
        }
        if mappings.is_empty() {
            partial = true;
            results.push(TableExecutionResult {
                source_table: table.source_table.clone(),
                target_table: table.target_table.clone(),
                rows_inserted: Some(0),
                success: false,
                error: Some("no column mappings".into()),
                outcome: None,
            });
            if job.options.stop_on_error {
                break;
            }
            continue;
        }
        let mut query = format!(
            "SELECT {} FROM {}",
            mappings
                .iter()
                .map(|mapping| quote_ident_sql(&mapping.source_column, source_driver.quote_char()))
                .collect::<Vec<_>>()
                .join(", "),
            source_table_ref(source_driver, job, &table.source_table)
        );
        let scope = super::recordset::build_source_scope_for_driver(
            schema,
            mapping.and_then(|mapping| mapping.source_filter.as_ref()),
            mapping.and_then(|mapping| mapping.recordset.as_ref()),
            source_driver,
        )?;
        scope.append_to(&mut query);
        let ir_types = match ir_rendering {
            Some((src_adapter, _)) => Some(
                src_adapter
                    .table_to_ir(schema, None)
                    .columns
                    .into_iter()
                    .map(|column| (column.name, column.ir_type))
                    .collect::<HashMap<_, _>>(),
            ),
            None => None,
        };
        let target_relation = target_table_ref(target_driver, job, &table.target_table);
        let mapped_target_columns = mapped_insert_target_columns(&mappings);
        let mut scan = super::scan::scan_rows_with_params(
            source_driver,
            handle,
            &query,
            &scope.params,
            mappings
                .iter()
                .map(|mapping| mapping.source_column.clone())
                .collect(),
            cancelled.clone(),
        )
        .await?;
        let mut rows = 0u64;
        let mut error = None;
        let insert_batch_size = target_driver.transfer_sql_file_insert_batch_size().max(1);
        let scan_batch_size = (job.options.batch_size as usize).max(insert_batch_size);
        loop {
            if cancelled
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst))
            {
                error = Some("transfer cancelled; SQL file was not published".into());
                break;
            }
            let batch = scan.next_batch(scan_batch_size)?;
            if batch.is_empty() {
                break;
            }
            for row_chunk in batch.chunks(insert_batch_size) {
                let rendered = match ir_rendering {
                    Some((_src_adapter, tgt_adapter)) => {
                        let Some(ir_types) = ir_types.as_ref() else {
                            return Err(TransferError::validation(
                                "source IR adapter is unavailable",
                            ));
                        };
                        insert_sql_with_target_batch(
                            target_driver,
                            tgt_adapter,
                            &ir_types,
                            job,
                            table,
                            &mappings,
                            row_chunk,
                        )
                    }
                    None => insert_sql_batch(target_driver, job, table, &mappings, row_chunk),
                };
                let rendered = rendered.and_then(|sql| {
                    target_driver
                        .render_transfer_sql_file_identity_insert(
                            &sql,
                            &target_relation,
                            &mapped_target_columns,
                        )
                        .map_err(|error| TransferError::unsupported(error.to_string()))
                });
                match rendered {
                    Ok(sql) => {
                        output.line(&format!("{sql};"))?;
                        rows += row_chunk.len() as u64;
                    }
                    Err(err) => {
                        error = Some(err.to_string());
                        break;
                    }
                }
            }
            if error.is_some() {
                break;
            }
        }
        if let Some(err) = error {
            partial = true;
            results.push(TableExecutionResult {
                source_table: table.source_table.clone(),
                target_table: table.target_table.clone(),
                rows_inserted: Some(0),
                success: false,
                error: Some(err),
                outcome: None,
            });
            if job.options.stop_on_error {
                break;
            }
        } else {
            total += rows;
            if rows > 0 {
                let target_columns = mappings
                    .iter()
                    .map(|mapping| mapping.target_column.clone())
                    .collect::<Vec<_>>();
                for sql in target_driver
                    .render_transfer_identity_sequence_sync_sql(
                        effective_target_schema(job),
                        &table.target_table,
                        &target_columns,
                    )
                    .map_err(|error| TransferError::unsupported(error.to_string()))?
                {
                    output.line(&format!("{sql};"))?;
                }
            }
            results.push(TableExecutionResult {
                source_table: table.source_table.clone(),
                target_table: table.target_table.clone(),
                rows_inserted: Some(rows),
                success: true,
                error: None,
                outcome: None,
            });
        }
    }
    if !partial {
        if let Some(statements) = &structure_plan {
            for statement in statements.iter().filter(|statement| {
                matches!(
                    statement.kind,
                    DdlPreviewKind::Index | DdlPreviewKind::ForeignKey
                )
            }) {
                output.line(&format!("{};", statement.ddl))?;
            }
        }
    }
    if !partial
        && !cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    {
        output.line(target_driver.transfer_sql_file_commit_transaction())?;
        output.finish()?;
        Ok(TransferExecutionResult {
            tables: results,
            rows_inserted: total,
            cancelled: false,
            partial: false,
            resume_token: None,
        })
    } else {
        Ok(TransferExecutionResult {
            tables: results,
            rows_inserted: 0,
            cancelled: cancelled
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst)),
            partial: true,
            resume_token: None,
        })
    }
}

#[cfg(test)]
mod tests;
