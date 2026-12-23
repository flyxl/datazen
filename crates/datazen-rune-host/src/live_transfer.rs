//! Worker adapters for native migration tools between two SQLite files.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::history::migration_run_support::{
    transfer_terminal_record, AcceptedTransferRun, TerminalTransfer,
};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::HistoryService;
use datazen::migration::data_transfer::model::{TableExecutionOutcome, TransferExecutionResult};
use datazen::migration::schema_diff::{compare::diff_indexes, diff_table_schemas, ColumnChange};
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, IndexInfo, TableInfo, TableSchema,
    TableType,
};
use datazen_ui_api::native_transfer::{
    NativeNamedDefinitionDiff, NativeSchemaDiff, NativeSchemaObjects, NativeTransferRequest,
    NativeTransferReview, SqliteReadComparison, TransferCatalog, TransferChoice, TransferEndpoint,
    TransferSide,
};

#[path = "live_transfer/sqlite_db.rs"]
mod sqlite_db;

const MAIN: &str = "main";
const SQLITE: &str = "sqlite";

pub(super) async fn profile(
    service: &ConnectionService,
    id: &str,
) -> Result<ConnectionConfig, String> {
    validate_sqlite(read_profile(service, id).await?)
}

pub(super) async fn read_profile(
    service: &ConnectionService,
    id: &str,
) -> Result<ConnectionConfig, String> {
    let scope = crate::host_connection_scope();
    service
        .get(&scope, id)
        .await
        .map_err(|_| "Could not read the saved connection profile.")?
        .ok_or_else(|| "The saved connection profile no longer exists.".into())
}

fn validate_sqlite(config: ConnectionConfig) -> Result<ConnectionConfig, String> {
    if config.database_type != SQLITE {
        return Err("These native tools currently support SQLite files only.".into());
    }
    let existing = config.database.as_deref().is_some_and(|path| {
        !path.chars().any(|ch| matches!(ch, '?' | '#' | '%'))
            && std::path::Path::new(path).is_file()
    });
    if !existing {
        return Err("Choose an existing local SQLite file without URI options.".into());
    }
    Ok(config)
}

pub(super) async fn driver(registry: &DriverRegistry) -> Result<Arc<dyn DatabaseDriver>, String> {
    registry
        .get(&SQLITE.to_owned())
        .await
        .ok_or_else(|| "The SQLite driver is unavailable.".into())
}

pub(super) async fn identity(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<String, String> {
    driver
        .physical_database_identity(handle, MAIN)
        .await
        .map_err(|_| "Could not verify the SQLite file identity.")?
        .ok_or_else(|| "Could not verify the SQLite file identity.".into())
}

pub(super) async fn tables(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<Vec<TableInfo>, String> {
    let mut tables = driver
        .get_tables(handle, MAIN, None)
        .await
        .map_err(|_| "Could not read the SQLite table catalog.")?;
    tables.retain(|table| matches!(table.table_type, TableType::Table));
    Ok(tables)
}

pub(super) async fn catalog(
    service: &ConnectionService,
    registry: &DriverRegistry,
    choice: TransferChoice,
    allow_sql: bool,
    side: TransferSide,
    target_scope: super::live_sql_transfer::TargetScope,
) -> Result<TransferCatalog, String> {
    if choice.requested_scope.is_some()
        && (!allow_sql
            || (side == TransferSide::Target
                && target_scope == super::live_sql_transfer::TargetScope::Fixed))
    {
        return Err("This endpoint does not support an explicit SQL scope.".into());
    }
    let config = if allow_sql {
        let config = read_profile(service, &choice.connection_id).await?;
        if config.database_type != SQLITE {
            return super::live_sql_transfer::catalog(registry, config, choice, side, target_scope)
                .await;
        }
        if choice.requested_scope.is_some() {
            return Err("A navigator SQL scope requires a server connection.".into());
        }
        validate_sqlite(config)?
    } else {
        profile(service, &choice.connection_id).await?
    };
    sqlite_catalog(registry, &config, choice, None)
        .await
        .map_err(|err| err.message().into())
}

pub(super) fn transfer_column_types(
    driver: &dyn DatabaseDriver,
    table: &TableSchema,
) -> Vec<datazen_ui_api::native_transfer::TransferColumnType> {
    use datazen::migration::data_transfer::{
        structure::inferred_create_native_type, transfer::adapter_registry::SyncAdapterRegistry,
    };
    use datazen_ui_api::native_transfer::TransferColumnType;
    let adapters = SyncAdapterRegistry::new();
    let source_type = driver.driver_type();
    let source = adapters
        .ensure_type(&source_type)
        .ok()
        .and_then(|_| adapters.get_source(&source_type));
    let targets: Vec<_> = ["sqlite", "postgresql", "mysql"]
        .into_iter()
        .filter_map(|engine| {
            let engine = engine.to_owned();
            adapters.ensure_type(&engine).ok()?;
            Some((engine.clone(), adapters.get_target(&engine)?))
        })
        .collect();
    table
        .columns
        .iter()
        .map(|column| {
            let suggested_targets = source
                .as_ref()
                .map(|source| {
                    let ir = source.column_to_ir(column, None);
                    targets
                        .iter()
                        .map(|(engine, target)| {
                            (
                                engine.clone(),
                                inferred_create_native_type(&ir, target.as_ref()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            TransferColumnType {
                column: column.name.clone(),
                source_native_type: column.data_type.clone(),
                suggested_targets,
            }
        })
        .collect()
}

const NAMED_FILE_CHANGED: &str = "The selected SQLite file changed. Select the connection again.";

fn configured_file_identity(config: &ConnectionConfig) -> Result<String, String> {
    let path = config.database.as_deref().ok_or(NAMED_FILE_CHANGED)?;
    datazen_driver_sqlite::sqlite_existing_file_identity(std::path::Path::new(path))
        .map_err(|_| NAMED_FILE_CHANGED.into())
}

pub(super) fn validate_named_file(config: &ConnectionConfig, expected: &str) -> Result<(), String> {
    let actual = configured_file_identity(config)?;
    if actual != expected {
        return Err(NAMED_FILE_CHANGED.into());
    }
    Ok(())
}

pub(super) fn schema_catalog_reselect(
) -> datazen_ui_api::native_transfer::SqliteSchemaCatalogFailure {
    datazen_ui_api::native_transfer::SqliteSchemaCatalogFailure {
        message: "Could not verify the selected SQLite file. Select the connection again.".into(),
        retry_file: None,
    }
}

pub(super) async fn schema_catalog(
    service: &ConnectionService,
    registry: &DriverRegistry,
    choice: TransferChoice,
    expected_file: Option<&str>,
) -> Result<TransferCatalog, datazen_ui_api::native_transfer::SqliteSchemaCatalogFailure> {
    // One snapshot per attempt. Never refetch the bare connection ID after verification.
    let config = profile(service, &choice.connection_id)
        .await
        .map_err(|_| schema_catalog_reselect())?;
    let file = configured_file_identity(&config).map_err(|_| schema_catalog_reselect())?;
    if expected_file.is_some_and(|expected| expected != file.as_str()) {
        return Err(schema_catalog_reselect());
    }
    match sqlite_catalog(registry, &config, choice, Some(&file)).await {
        Ok(catalog) => Ok(catalog),
        Err(failure) if failure.retryable() && validate_named_file(&config, &file).is_ok() => Err(
            datazen_ui_api::native_transfer::SqliteSchemaCatalogFailure {
                message: failure.message().into(),
                retry_file: Some(file),
            },
        ),
        Err(SqliteCatalogFailure::MissingTable) => Err(
            datazen_ui_api::native_transfer::SqliteSchemaCatalogFailure {
                message: "The selected table no longer exists. Select the connection again.".into(),
                retry_file: None,
            },
        ),
        Err(_) => Err(schema_catalog_reselect()),
    }
}

#[derive(Clone, Copy)]
enum SqliteCatalogFailure {
    FileChanged,
    Driver,
    Open,
    Tables,
    MissingTable,
    Columns,
    Identity,
}

impl SqliteCatalogFailure {
    fn retryable(self) -> bool {
        matches!(
            self,
            Self::Driver | Self::Open | Self::Tables | Self::Columns
        )
    }

    fn message(self) -> &'static str {
        match self {
            Self::FileChanged => NAMED_FILE_CHANGED,
            Self::Driver => "The SQLite driver is unavailable.",
            Self::Open => "Could not open the SQLite file for preview.",
            Self::Tables => "Could not read the SQLite table catalog.",
            Self::MissingTable => "The selected table no longer exists.",
            Self::Columns => "Could not read the SQLite column catalog.",
            Self::Identity => "Could not verify the SQLite file identity.",
        }
    }
}

pub(super) async fn named_sqlite_catalog(
    service: &ConnectionService,
    registry: &DriverRegistry,
    choice: TransferChoice,
    expected: &str,
) -> Result<TransferCatalog, String> {
    if expected.is_empty() || !choice.table.as_ref().is_some_and(|name| !name.is_empty()) {
        return Err("Select an existing named SQLite table.".into());
    }
    // Read exactly once. Never reconnect through a second bare-ID lookup.
    let config = profile(service, &choice.connection_id).await?;
    sqlite_catalog(registry, &config, choice, Some(expected))
        .await
        .map_err(|err| err.message().into())
}

pub(super) async fn sync_recovery_catalog(
    registry: &DriverRegistry,
    config: &ConnectionConfig,
    choice: TransferChoice,
) -> Result<TransferCatalog, String> {
    let config = validate_sqlite(config.clone())?;
    let identity = configured_file_identity(&config)?;
    sqlite_catalog(registry, &config, choice, Some(&identity))
        .await
        .map_err(|error| error.message().into())
}

async fn sqlite_catalog(
    registry: &DriverRegistry,
    config: &ConnectionConfig,
    mut choice: TransferChoice,
    expected: Option<&str>,
) -> Result<TransferCatalog, SqliteCatalogFailure> {
    let read_only = config.read_only;
    if let Some(expected) = expected {
        validate_named_file(config, expected).map_err(|_| SqliteCatalogFailure::FileChanged)?;
    }
    let mut config = config.clone();
    config.read_only = true;
    let driver = driver(registry)
        .await
        .map_err(|_| SqliteCatalogFailure::Driver)?;
    let handle = driver
        .connect(&config)
        .await
        .map_err(|_| SqliteCatalogFailure::Open)?;
    let result = async {
        let identity = identity(driver.as_ref(), &handle)
            .await
            .map_err(|_| SqliteCatalogFailure::Identity)?;
        if expected.is_some_and(|expected| identity != expected) {
            return Err(SqliteCatalogFailure::FileChanged);
        }
        let tables: Vec<_> = tables(driver.as_ref(), &handle)
            .await
            .map_err(|_| SqliteCatalogFailure::Tables)?
            .into_iter()
            .map(|table| table.name)
            .collect();
        if choice
            .table
            .as_ref()
            .is_some_and(|table| !tables.contains(table))
        {
            return Err(SqliteCatalogFailure::MissingTable);
        }
        choice.table = choice.table.or_else(|| tables.first().cloned());
        let (columns, column_types, primary_keys) = if let Some(table) = &choice.table {
            let schema = driver
                .get_table_schema(&handle, table, MAIN, None)
                .await
                .map_err(|_| SqliteCatalogFailure::Columns)?;
            let keys = schema.effective_primary_keys();
            let types = transfer_column_types(driver.as_ref(), &schema);
            (
                schema
                    .columns
                    .into_iter()
                    .map(|column| column.name)
                    .collect(),
                types,
                keys,
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };
        Ok(TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice,
            tables,
            columns,
            column_types,
            primary_keys,
            identity,
            read_only,
            sql_scope: None,
        })
    }
    .await;
    let _ = driver.disconnect(handle).await;
    result
}

pub(super) struct ReadTable<'a> {
    pub handle: &'a ConnectionHandle,
    pub schema: TableSchema,
}

async fn selected_table<'a>(
    driver: &dyn DatabaseDriver,
    handle: &'a ConnectionHandle,
    endpoint: &TransferEndpoint,
    side: &str,
) -> Result<ReadTable<'a>, String> {
    if identity(driver, handle).await? != endpoint.identity {
        return Err("A selected SQLite file changed. Select it again.".into());
    }
    // SQLite resolves views and case variants in PRAGMA table_xinfo. Only a
    // base table with the exact catalog name is still the user's selection.
    if !tables(driver, handle)
        .await?
        .iter()
        .any(|t| t.name == endpoint.table)
    {
        return Err("Both selected base tables must still exist.".into());
    }
    let schema = driver
        .get_table_schema(handle, &endpoint.table, MAIN, None)
        .await
        .map_err(|_| format!("Could not read the selected {side} table."))?;
    if schema.columns.is_empty() {
        return Err("Both selected base tables must still exist.".into());
    }
    Ok(ReadTable { handle, schema })
}

pub(super) async fn with_read_tables<T>(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: SqliteReadComparison,
    compare: impl AsyncFnOnce(
        &Arc<dyn DatabaseDriver>,
        ReadTable<'_>,
        ReadTable<'_>,
    ) -> Result<T, String>,
) -> Result<T, String> {
    if request.source.connection_id == request.target.connection_id
        || request.source.identity == request.target.identity
    {
        return Err("Select two different SQLite files.".into());
    }
    let mut source = profile(service, &request.source.connection_id).await?;
    let mut target = profile(service, &request.target.connection_id).await?;
    source.read_only = true;
    target.read_only = true;
    let driver = driver(registry).await?;
    let source_handle = driver
        .connect(&source)
        .await
        .map_err(|_| "Could not reopen the source SQLite file read-only.")?;
    let result = async {
        let target_handle = driver
            .connect(&target)
            .await
            .map_err(|_| "Could not reopen the target SQLite file read-only.")?;
        let comparison = async {
            let source =
                selected_table(driver.as_ref(), &source_handle, &request.source, "source").await?;
            let target =
                selected_table(driver.as_ref(), &target_handle, &request.target, "target").await?;
            compare(&driver, source, target).await
        }
        .await;
        let _ = driver.disconnect(target_handle).await;
        comparison
    }
    .await;
    let _ = driver.disconnect(source_handle).await;
    result
}

pub(super) async fn compare_schema(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: SqliteReadComparison,
) -> Result<NativeSchemaDiff, String> {
    with_read_tables(
        service,
        registry,
        request,
        async |driver, source, target| {
            Ok(schema_diff(driver.as_ref(), source.schema, target.schema))
        },
    )
    .await
}

pub(super) fn schema_diff(
    driver: &dyn DatabaseDriver,
    mut source: TableSchema,
    mut target: TableSchema,
) -> NativeSchemaDiff {
    let normalizer = driver.type_normalizer();
    let diff = diff_table_schemas(&source.table_name, &source, &target, normalizer.as_deref());
    let unresolved = [
        ("Source", schema_comparison_limits(&source)),
        ("Target", schema_comparison_limits(&target)),
    ]
    .into_iter()
    .flat_map(|(side, limits)| {
        limits
            .into_iter()
            .map(move |limit| format!("{side}: {limit}"))
    })
    .collect::<Vec<_>>();
    let objects = unresolved.is_empty().then(|| {
        // SQLite reserves this prefix for implicit UNIQUE and PK
        // backing indexes, which are outside the secondary-index scope.
        for schema in [&mut source, &mut target] {
            schema
                .indexes
                .retain(|index| !index.is_primary && !index.name.starts_with("sqlite_autoindex_"));
        }
        let indexes = diff_indexes(&source, &target);
        NativeSchemaObjects {
            checks: NativeNamedDefinitionDiff {
                expected_on_target: diff
                    .missing_check_constraints
                    .into_iter()
                    .map(|check| (check.name, check.expression))
                    .collect(),
                unexpected_on_target: diff
                    .extra_check_constraints
                    .into_iter()
                    .map(|check| (check.name, check.expression))
                    .collect(),
            },
            indexes: NativeNamedDefinitionDiff {
                expected_on_target: describe_indexes(indexes.missing_on_target),
                unexpected_on_target: describe_indexes(indexes.extra_on_target),
            },
        }
    });
    NativeSchemaDiff {
        objects,
        unresolved,
        missing_on_target: diff.missing_on_target.into_iter().map(|c| c.name).collect(),
        extra_on_target: diff.extra_on_target.into_iter().map(|c| c.name).collect(),
        changed: diff
            .changed
            .into_iter()
            .map(|column| {
                let attributes = column
                    .changes
                    .into_iter()
                    .map(|change| match change {
                        ColumnChange::DataType => format!(
                            "type: source {}, target {}",
                            column.source.data_type, column.target.data_type
                        ),
                        ColumnChange::Nullable => "nullability".into(),
                        ColumnChange::Default => "default".into(),
                        ColumnChange::Comment => "comment".into(),
                        ColumnChange::AutoIncrement => "auto increment".into(),
                        ColumnChange::PrimaryKey => "primary key".into(),
                    })
                    .collect();
                (column.name, attributes)
            })
            .collect(),
    }
}

fn schema_comparison_limits(schema: &TableSchema) -> Vec<String> {
    let mut unresolved = schema.table_options.migration_blockers.clone();
    let mut check_names = HashSet::new();
    for check in &schema.check_constraints {
        let name = check.name.to_ascii_lowercase();
        // This is the driver's generated identifier for an unnamed CHECK.
        // A genuine user name in the same reserved comparison namespace also
        // cannot be safely distinguished from a generated one in this snapshot.
        if name.strip_prefix("sqlite_check_").is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        }) {
            unresolved
                .push("Unnamed or ambiguously named CHECK constraints cannot be compared.".into());
        }
        if !check_names.insert(name) {
            unresolved.push(format!(
                "Repeated CHECK name `{}` cannot be compared.",
                check.name
            ));
        }
    }
    unresolved.sort();
    unresolved.dedup();
    unresolved
}

fn describe_indexes(indexes: Vec<IndexInfo>) -> Vec<(String, String)> {
    let mut output = indexes
        .into_iter()
        .map(|index| {
            let kind = if index.is_unique {
                "unique"
            } else {
                "non-unique"
            };
            (index.name, format!("{kind} ({})", index.columns.join(", ")))
        })
        .collect::<Vec<_>>();
    output.sort();
    output
}

/// Detached evidence from the existing transfer engine. The public Run reply
/// is still the same row count or error; History observes the richer result.
#[derive(Default)]
pub(super) struct TransferObservation {
    write_started: AtomicBool,
    result: Option<TransferExecutionResult>,
}

impl TransferObservation {
    pub(super) fn write_observer(&self) -> &AtomicBool {
        &self.write_started
    }

    pub(super) fn observe(&mut self, result: TransferExecutionResult) -> Result<u64, String> {
        // Keep the previously shipped result projection for both engines.
        let reply = if result.tables.len() == 1
            && result.tables[0].outcome == Some(TableExecutionOutcome::Committed)
            && !result.cancelled
            && !result.partial
        {
            Ok(result.rows_inserted)
        } else if result
            .tables
            .iter()
            .any(|table| table.outcome == Some(TableExecutionOutcome::Unknown))
        {
            Err("The commit outcome is unknown. Check the target before retrying.".into())
        } else {
            Err("The transfer did not commit. Check the mappings and table constraints.".into())
        };
        self.result = Some(result);
        reply
    }

    fn terminal(&self) -> TerminalTransfer<'_> {
        match &self.result {
            Some(result) => TerminalTransfer::Observed(result),
            None => TerminalTransfer::WorkerError {
                write_started: self.write_started.load(Ordering::SeqCst),
            },
        }
    }
}

async fn finish_run(
    history: &HistoryService,
    accepted: AcceptedTransferRun,
    observation: &TransferObservation,
    reply: Result<u64, String>,
) -> Result<u64, String> {
    let row = transfer_terminal_record(accepted, observation.terminal());
    if history.save_migration_run(&row).await.is_err() {
        // History persistence is independent of the existing write verdict.
        // Do not retry the transfer, claim rollback, or log raw store errors.
        tracing::warn!(run_id = %row.id, "Could not save terminal native transfer history");
    }
    reply
}

/// Called only from the confirmed Run worker arm, never its Preview, Review,
/// or pre-confirm dismissal. UUID and endpoint IDs belong to this attempt.
pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    request: NativeTransferRequest,
) -> Result<u64, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let started_at = chrono::Utc::now();
    let source_connection_id = request.source.connection_id.clone();
    let target_connection_id = request.target.connection_id.clone();
    let mut observation = TransferObservation::default();
    let reply = run_observed(service, registry, request, &mut observation).await;
    finish_run(
        history,
        AcceptedTransferRun {
            id,
            source_connection_id,
            target_connection_id,
            started_at,
            finished_at: chrono::Utc::now(),
        },
        &observation,
        reply,
    )
    .await
}

pub(super) fn fingerprint(plan: &impl serde::Serialize) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let frozen = serde_json::to_vec(plan).map_err(|_| "Could not freeze the transfer preview.")?;
    Ok(format!("{:x}", Sha256::digest(frozen)))
}

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeTransferRequest,
) -> Result<NativeTransferReview, String> {
    if request.source.sql_scope.is_some() || request.target.sql_scope.is_some() {
        return super::live_sql_transfer::review(service, registry, request).await;
    }
    sqlite_db::review(service, registry, &request).await
}

async fn run_observed(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeTransferRequest,
    observation: &mut TransferObservation,
) -> Result<u64, String> {
    if request.source.sql_scope.is_some() || request.target.sql_scope.is_some() {
        return super::live_sql_transfer::run(service, registry, request, observation).await;
    }
    if request.source.connection_id == request.target.connection_id
        || request.source.identity == request.target.identity
    {
        return Err("Select two different SQLite files.".into());
    }
    let options = super::live_sql_transfer::database_options(request.options)?;
    let target = profile(service, &request.target.connection_id).await?;
    if target.read_only {
        return Err("The target is read-only.".into());
    }
    let mut source = profile(service, &request.source.connection_id).await?;
    source.read_only = true;
    let driver = driver(registry).await?;
    let source_handle = driver
        .connect(&source)
        .await
        .map_err(|_| "Could not reopen the source SQLite file.")?;
    let result = async {
        // Check the target without affecting its journal or data, even when
        // the saved path has changed since the user reviewed the mapping.
        let mut check = target.clone();
        check.read_only = true;
        let preview = driver
            .connect(&check)
            .await
            .map_err(|_| "Could not reopen the target SQLite file.")?;
        let preflight: Result<(), String> = async {
            if identity(driver.as_ref(), &source_handle).await? != request.source.identity
                || identity(driver.as_ref(), &preview).await? != request.target.identity
            {
                return Err("The selected SQLite file changed. Review the transfer again.".into());
            }
            if request.reviewed_schema.is_some() || request.source_selection.has_selection() {
                sqlite_db::verify(
                    driver.as_ref(),
                    &source_handle,
                    &preview,
                    &request,
                    options.clone(),
                )
                .await?;
            }
            Ok(())
        }
        .await;
        let _ = driver.disconnect(preview).await;
        preflight?;

        let target_handle = driver
            .connect(&target)
            .await
            .map_err(|_| "Could not open the target SQLite file for writes.")?;
        let result = async {
            if identity(driver.as_ref(), &target_handle).await? != request.target.identity {
                return Err("The target SQLite file changed. Review the transfer again.".into());
            }
            sqlite_db::execute(
                driver.as_ref(),
                &source_handle,
                &target_handle,
                request,
                options,
                observation,
            )
            .await
        }
        .await;
        let _ = driver.disconnect(target_handle).await;
        result
    }
    .await;
    let _ = driver.disconnect(source_handle).await;
    result
}

#[cfg(test)]
#[path = "live_transfer/sqlite_scope_tests.rs"]
mod sqlite_scope_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::host_registry;
    use crate::store::test_support::sqlite_config;

    #[test]
    fn schema_retry_reuses_observed_file_and_refuses_a_replaced_saved_profile() {
        use crate::store::FileConnectionRepository;
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("schema-original.sqlite");
        let replacement = dir.path().join("schema-replacement.sqlite");
        let cfg =
            |path: &std::path::Path| sqlite_config("same-id", Some(path.to_str().unwrap().into()));
        let service = ConnectionService::new(std::sync::Arc::new(
            FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap(),
        ));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let registry = host_registry();
            let no_driver = DriverRegistry::with_factories(std::iter::empty()).unwrap();
            let adapter = driver(&registry).await.unwrap();
            for (path, column) in [
                (&original, "original_schema"),
                (&replacement, "replacement_schema"),
            ] {
                std::fs::File::create(path).unwrap();
                let handle = adapter.connect(&cfg(path)).await.unwrap();
                adapter
                    .execute(
                        &handle,
                        &format!("CREATE TABLE \"same.table\" ({column} TEXT)"),
                    )
                    .await
                    .unwrap();
                adapter.disconnect(handle).await.unwrap();
            }
            let before = [
                std::fs::read(&original).unwrap(),
                std::fs::read(&replacement).unwrap(),
            ];
            let scope = crate::host_connection_scope();
            let choice = TransferChoice {
                requested_scope: None,
                connection_id: "same-id".into(),
                table: None,
            };
            let missing = schema_catalog(&service, &registry, choice.clone(), None)
                .await
                .unwrap_err();
            assert_eq!(missing, schema_catalog_reselect());

            service.save(&scope, cfg(&original)).await.unwrap();
            let failed = schema_catalog(&service, &no_driver, choice.clone(), None)
                .await
                .unwrap_err();
            assert_eq!(failed.message, SqliteCatalogFailure::Driver.message());
            let original_file = failed.retry_file.expect("a verified file can be retried");
            let ok = schema_catalog(&service, &registry, choice.clone(), Some(&original_file))
                .await
                .unwrap();
            assert_eq!(ok.choice.table.as_deref(), Some("same.table"));
            assert_eq!(ok.identity, original_file);
            assert_eq!(ok.columns, vec!["original_schema".to_owned()]);

            service.save(&scope, cfg(&replacement)).await.unwrap();
            let rejected =
                schema_catalog(&service, &no_driver, choice.clone(), Some(&original_file))
                    .await
                    .unwrap_err();
            assert_eq!(
                rejected,
                schema_catalog_reselect(),
                "identity must be checked before driver lookup"
            );
            let reselected = schema_catalog(&service, &registry, choice, None)
                .await
                .unwrap();
            assert_ne!(reselected.identity, original_file);
            assert_eq!(reselected.columns, vec!["replacement_schema".to_owned()]);
            assert_eq!(
                [
                    std::fs::read(&original).unwrap(),
                    std::fs::read(&replacement).unwrap()
                ],
                before
            );
        });
    }

    #[test]
    fn named_sqlite_catalog_rejects_same_id_replacement_before_connecting() {
        use crate::store::FileConnectionRepository;
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.sqlite");
        let different = dir.path().join("replacement.sqlite");
        let cfg =
            |path: &std::path::Path| sqlite_config("same-id", Some(path.to_str().unwrap().into()));
        let service = ConnectionService::new(std::sync::Arc::new(
            FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap(),
        ));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let registry = host_registry();
            let adapter = driver(&registry).await.unwrap();
            for (path, column) in [
                (&original, "original_only"),
                (&different, "replacement_only"),
            ] {
                std::fs::File::create(path).unwrap();
                let handle = adapter.connect(&cfg(path)).await.unwrap();
                adapter
                    .execute(
                        &handle,
                        &format!("CREATE TABLE \"same.table\" ({column} TEXT)"),
                    )
                    .await
                    .unwrap();
                adapter.disconnect(handle).await.unwrap();
            }
            let bytes = [
                std::fs::read(&original).unwrap(),
                std::fs::read(&different).unwrap(),
            ];
            let scope = crate::host_connection_scope();
            service.save(&scope, cfg(&original)).await.unwrap();
            let expected = datazen_driver_sqlite::sqlite_existing_file_identity(&original).unwrap();
            let choice = TransferChoice {
                requested_scope: None,
                connection_id: "same-id".into(),
                table: Some("same.table".into()),
            };
            let unchanged = named_sqlite_catalog(&service, &registry, choice.clone(), &expected)
                .await
                .unwrap();
            assert_eq!(unchanged.identity, expected);
            assert_eq!(unchanged.columns, vec!["original_only".to_owned()]);
            service.save(&scope, cfg(&different)).await.unwrap();
            // Even with no registered driver, the expected identity error
            // must win; no driver lookup/connect can precede this rejection.
            let empty = DriverRegistry::with_factories(std::iter::empty()).unwrap();
            let rejected = named_sqlite_catalog(&service, &empty, choice, &expected)
                .await
                .unwrap_err();
            assert_eq!(rejected, NAMED_FILE_CHANGED);
            assert_eq!(
                [
                    std::fs::read(&original).unwrap(),
                    std::fs::read(&different).unwrap()
                ],
                bytes
            );
        });
    }

    #[test]
    fn a_catalog_pick_must_still_name_the_same_kind_of_base_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.sqlite");
        std::fs::File::create(&path).unwrap();
        let config = sqlite_config("fixture", Some(path.to_str().unwrap().into()));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let registry = host_registry();
            let driver = driver(&registry).await.unwrap();
            let handle = driver.connect(&config).await.unwrap();
            driver
                .execute(&handle, "CREATE TABLE records (id INTEGER)")
                .await
                .unwrap();
            let selected = TransferEndpoint {
                explicit_scope: false,
                connection_id: config.id.clone(),
                identity: identity(driver.as_ref(), &handle).await.unwrap(),
                table: "records".into(),
                sql_scope: None,
            };
            assert!(
                selected_table(driver.as_ref(), &handle, &selected, "source")
                    .await
                    .is_ok()
            );
            driver.execute(&handle, "DROP TABLE records").await.unwrap();
            driver
                .execute(&handle, "CREATE VIEW records AS SELECT 1 AS id")
                .await
                .unwrap();
            assert!(
                matches!(selected_table(driver.as_ref(), &handle, &selected, "source").await,
                Err(error) if error == "Both selected base tables must still exist.")
            );
            driver.execute(&handle, "DROP VIEW records").await.unwrap();
            driver
                .execute(&handle, "CREATE TABLE RECORDS (id INTEGER)")
                .await
                .unwrap();
            assert!(
                selected_table(driver.as_ref(), &handle, &selected, "source")
                    .await
                    .is_err()
            );
            driver.disconnect(handle).await.unwrap();
        });
    }

    fn history_test_service(dir: &std::path::Path) -> HistoryService {
        use crate::history::{FileMigrationRuns, FileQueryHistory};
        HistoryService::new(
            Arc::new(FileQueryHistory::open(&dir.join("query-history.json")).unwrap()),
            Arc::new(FileMigrationRuns::open(&dir.join("migration-runs.json")).unwrap()),
        )
    }

    fn fixture_accepted_transfer(id: &str) -> AcceptedTransferRun {
        let started_at = chrono::DateTime::parse_from_rfc3339("2026-11-29T11:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        AcceptedTransferRun {
            id: id.into(),
            source_connection_id: "owned-source".into(),
            target_connection_id: "owned-target".into(),
            started_at,
            finished_at: started_at + chrono::Duration::seconds(1),
        }
    }

    fn transfer_fixture_result(
        table_outcome: TableExecutionOutcome,
        partial: bool,
        cancelled: bool,
    ) -> TransferExecutionResult {
        use datazen::migration::data_transfer::model::TableExecutionResult;
        TransferExecutionResult {
            tables: vec![TableExecutionResult::database(
                "from",
                "to",
                Some(7),
                table_outcome,
                Some("do not expose raw driver data".into()),
            )],
            rows_inserted: 7,
            cancelled,
            partial,
            ..Default::default()
        }
    }

    #[test]
    fn transfer_worker_observation_preserves_existing_committed_unknown_and_cancel_replies() {
        let mut observer = TransferObservation::default();
        assert_eq!(
            observer.observe(transfer_fixture_result(
                TableExecutionOutcome::Committed,
                false,
                false,
            )),
            Ok(7)
        );
        assert_eq!(
            observer
                .observe(transfer_fixture_result(
                    TableExecutionOutcome::Unknown,
                    true,
                    false,
                ))
                .unwrap_err(),
            "The commit outcome is unknown. Check the target before retrying."
        );
        assert_eq!(
            observer
                .observe(transfer_fixture_result(
                    TableExecutionOutcome::Committed,
                    true,
                    true,
                ))
                .unwrap_err(),
            "The transfer did not commit. Check the mappings and table constraints."
        );
        assert!(matches!(observer.terminal(), TerminalTransfer::Observed(r) if r.cancelled));
    }

    #[test]
    fn transfer_worker_finish_persists_one_typed_attempt_including_uncertain_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-runs.json");
        let service = history_test_service(dir.path());
        let mut observer = TransferObservation::default();
        let reply = observer.observe(transfer_fixture_result(
            TableExecutionOutcome::Committed,
            false,
            false,
        ));
        assert!(!path.exists(), "observation alone does not emit history");
        futures_executor::block_on(async {
            assert_eq!(
                finish_run(
                    &service,
                    fixture_accepted_transfer("completed"),
                    &observer,
                    reply
                )
                .await,
                Ok(7)
            );
            let failed = TransferObservation::default();
            failed.write_observer().store(true, Ordering::SeqCst);
            let expected: Result<u64, String> = Err("existing engine reply".into());
            assert_eq!(
                finish_run(
                    &service,
                    fixture_accepted_transfer("uncertain"),
                    &failed,
                    expected.clone()
                )
                .await,
                expected
            );
        });
        let reopened = history_test_service(dir.path());
        futures_executor::block_on(async {
            let completed = reopened
                .get_migration_run("completed")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                (completed.status.as_str(), completed.outcome.as_str()),
                ("completed", "success")
            );
            assert_eq!(
                (completed.selected_count, completed.committed_count),
                (1, 1)
            );
            assert!(!serde_json::to_string(&completed)
                .unwrap()
                .contains("raw driver"));
            let uncertain = reopened
                .get_migration_run("uncertain")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                (
                    uncertain.status.as_str(),
                    uncertain.outcome.as_str(),
                    uncertain.rollback_outcome.as_str()
                ),
                ("failed", "unknown", "unknown")
            );
            assert_eq!(
                uncertain.source_connection_id.as_deref(),
                Some("owned-source")
            );
        });
    }

    #[test]
    fn transfer_worker_history_write_failure_does_not_reclassify_commit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-runs.json");
        let service = history_test_service(dir.path());
        let corrupt = b"[{synthetic invalid local history";
        std::fs::write(&path, corrupt).unwrap();
        let mut observer = TransferObservation::default();
        let reply = observer.observe(transfer_fixture_result(
            TableExecutionOutcome::Committed,
            false,
            false,
        ));
        assert_eq!(
            futures_executor::block_on(finish_run(
                &service,
                fixture_accepted_transfer("blocked-write"),
                &observer,
                reply,
            )),
            Ok(7),
            "a definite commit remains a definite commit"
        );
        assert_eq!(std::fs::read(path).unwrap(), corrupt);
    }
}
