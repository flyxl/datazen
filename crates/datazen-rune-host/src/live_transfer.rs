//! Migration workers for file-backed databases.
use super::transfer_support::{
    file_driver as driver, read_profile, selected_columns, with_connection, TransferObservation,
};
use datazen_driver_bundle::file as local_db;
use std::collections::HashSet;
use std::sync::Arc;

use crate::history::migration_run_support::{transfer_terminal_record, AcceptedTransferRun};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::HistoryService;
use datazen::migration::schema_diff::{compare::diff_indexes, diff_table_schemas, ColumnChange};
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, IndexInfo, TableInfo, TableSchema,
    TableType,
};
use datazen_ui_api::native_transfer::{
    FileReadComparison, FileSchemaCatalogFailure, NativeNamedDefinitionDiff, NativeSchemaDiff,
    NativeSchemaObjects, NativeTransferRequest, NativeTransferReview, TransferCatalog,
    TransferChoice, TransferEndpoint, TransferSide,
};

#[path = "live_transfer/file_pair.rs"]
mod file_pair;

use local_db::{
    configured_file_identity, validate_named_file, CATALOG as MAIN, ENGINE as FILE_ENGINE, NAME,
    NAMED_FILE_CHANGED,
};

pub(super) fn engines() -> datazen_ui_api::native_transfer::MigrationEngines {
    use datazen_ui_api::native_transfer::{MigrationEngines, MigrationTarget};
    MigrationEngines {
        targets: datazen_driver_api::registered_native_migration_targets()
            .iter()
            .copied()
            .filter_map(|entry| {
                if let Some(catalog) = entry.profile.file_catalog {
                    Some(MigrationTarget::file(entry.driver_id, catalog))
                } else if entry.profile.server.is_some() {
                    Some(MigrationTarget::server(entry.driver_id))
                } else {
                    None
                }
            })
            .collect(),
    }
}

pub(super) async fn profile(
    service: &ConnectionService,
    id: &str,
) -> Result<ConnectionConfig, String> {
    local_db::validate_transfer_profile(read_profile(service, id).await?)
}

pub(super) async fn identity(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<String, String> {
    driver
        .physical_database_identity(handle, MAIN)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| local_db::IDENTITY_UNAVAILABLE.into())
}

pub(super) async fn tables(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<Vec<TableInfo>, String> {
    let mut tables = driver
        .get_tables(handle, MAIN, None)
        .await
        .map_err(|_| CatalogFailure::Tables.message())?;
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
        if !local_db::supports(&config.database_type) {
            return super::live_sql_transfer::catalog(registry, config, choice, side, target_scope)
                .await;
        }
        if choice.requested_scope.is_some() {
            return Err("A navigator SQL scope requires a server connection.".into());
        }
        local_db::validate_transfer_profile(config)?
    } else {
        profile(service, &choice.connection_id).await?
    };
    file_catalog(registry, &config, choice, None)
        .await
        .map_err(|err| err.message())
}

pub(super) fn schema_catalog_reselect() -> FileSchemaCatalogFailure {
    FileSchemaCatalogFailure {
        message: format!("Could not verify the selected {NAME} file. Select the connection again."),
        retry_file: None,
    }
}

pub(super) async fn schema_catalog(
    service: &ConnectionService,
    registry: &DriverRegistry,
    choice: TransferChoice,
    expected_file: Option<&str>,
) -> Result<TransferCatalog, FileSchemaCatalogFailure> {
    // One snapshot per attempt. Never refetch the bare connection ID after verification.
    let config = profile(service, &choice.connection_id)
        .await
        .map_err(|_| schema_catalog_reselect())?;
    let file = configured_file_identity(&config).map_err(|_| schema_catalog_reselect())?;
    if expected_file.is_some_and(|expected| expected != file.as_str()) {
        return Err(schema_catalog_reselect());
    }
    match file_catalog(registry, &config, choice, Some(&file)).await {
        Ok(catalog) => Ok(catalog),
        Err(failure) if failure.retryable() && validate_named_file(&config, &file).is_ok() => {
            Err(FileSchemaCatalogFailure {
                message: failure.message(),
                retry_file: Some(file),
            })
        }
        Err(CatalogFailure::MissingTable) => Err(FileSchemaCatalogFailure {
            message: "The selected table no longer exists. Select the connection again.".into(),
            retry_file: None,
        }),
        Err(_) => Err(schema_catalog_reselect()),
    }
}

#[derive(Clone, Copy)]
enum CatalogFailure {
    FileChanged,
    Driver,
    Open,
    Tables,
    MissingTable,
    Columns,
    Identity,
}

impl CatalogFailure {
    fn retryable(self) -> bool {
        matches!(
            self,
            Self::Driver | Self::Open | Self::Tables | Self::Columns
        )
    }

    fn message(self) -> String {
        match self {
            Self::FileChanged => NAMED_FILE_CHANGED.into(),
            Self::Driver => local_db::DRIVER_UNAVAILABLE.into(),
            Self::Open => format!("Could not open the {NAME} file for preview."),
            Self::Tables => format!("Could not read the {NAME} table catalog."),
            Self::MissingTable => "The selected table no longer exists.".into(),
            Self::Columns => format!("Could not read the {NAME} column catalog."),
            Self::Identity => local_db::IDENTITY_UNAVAILABLE.into(),
        }
    }
}

pub(super) async fn named_file_catalog(
    service: &ConnectionService,
    registry: &DriverRegistry,
    choice: TransferChoice,
    expected: &str,
) -> Result<TransferCatalog, String> {
    if expected.is_empty() || !choice.table.as_ref().is_some_and(|name| !name.is_empty()) {
        return Err(format!("Select an existing named {NAME} table."));
    }
    // Read exactly once. Never reconnect through a second bare-ID lookup.
    let config = profile(service, &choice.connection_id).await?;
    file_catalog(registry, &config, choice, Some(expected))
        .await
        .map_err(|err| err.message())
}

pub(super) async fn sync_recovery_catalog(
    registry: &DriverRegistry,
    config: &ConnectionConfig,
    choice: TransferChoice,
) -> Result<TransferCatalog, String> {
    let config = local_db::validate_transfer_profile(config.clone())?;
    let identity = configured_file_identity(&config)?;
    file_catalog(registry, &config, choice, Some(&identity))
        .await
        .map_err(|error| error.message())
}

async fn file_catalog(
    registry: &DriverRegistry,
    config: &ConnectionConfig,
    mut choice: TransferChoice,
    expected: Option<&str>,
) -> Result<TransferCatalog, CatalogFailure> {
    let read_only = config.read_only;
    if let Some(expected) = expected {
        validate_named_file(config, expected).map_err(|_| CatalogFailure::FileChanged)?;
    }
    let mut config = config.clone();
    config.read_only = true;
    let driver = driver(registry).await.map_err(|_| CatalogFailure::Driver)?;
    with_connection(
        driver.as_ref(),
        &config,
        CatalogFailure::Open,
        async |handle| {
            let identity = identity(driver.as_ref(), handle)
                .await
                .map_err(|_| CatalogFailure::Identity)?;
            if expected.is_some_and(|expected| identity != expected) {
                return Err(CatalogFailure::FileChanged);
            }
            let tables: Vec<_> = tables(driver.as_ref(), handle)
                .await
                .map_err(|_| CatalogFailure::Tables)?
                .into_iter()
                .map(|table| table.name)
                .collect();

            let (columns, column_types, primary_keys) = selected_columns(
                driver.as_ref(),
                &mut choice,
                &tables,
                CatalogFailure::MissingTable,
                async |table| {
                    driver
                        .get_table_schema(handle, table, MAIN, None)
                        .await
                        .map_err(|_| CatalogFailure::Columns)
                },
            )
            .await?;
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
        },
    )
    .await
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
        return Err(format!("A selected {NAME} file changed. Select it again."));
    }
    // A schema lookup may also resolve a view or a case variant. Only the
    // exact base table name from the original catalog is admissible.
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

pub(super) fn require_distinct_files(
    source: &TransferEndpoint,
    target: &TransferEndpoint,
) -> Result<(), String> {
    if source.connection_id == target.connection_id || source.identity == target.identity {
        return Err(format!("Select two different {NAME} files."));
    }
    Ok(())
}

pub(super) async fn with_read_tables<T>(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: FileReadComparison,
    compare: impl AsyncFnOnce(
        &Arc<dyn DatabaseDriver>,
        ReadTable<'_>,
        ReadTable<'_>,
    ) -> Result<T, String>,
) -> Result<T, String> {
    require_distinct_files(&request.source, &request.target)?;
    let mut source = profile(service, &request.source.connection_id).await?;
    let mut target = profile(service, &request.target.connection_id).await?;
    source.read_only = true;
    target.read_only = true;
    let driver = driver(registry).await?;

    let db = driver.as_ref();
    with_connection(
        db,
        &source,
        format!("Could not reopen the source {NAME} file read-only."),
        async |left| {
            with_connection(
                db,
                &target,
                format!("Could not reopen the target {NAME} file read-only."),
                async |right| {
                    let source = selected_table(db, left, &request.source, "source").await?;
                    let target = selected_table(db, right, &request.target, "target").await?;
                    compare(&driver, source, target).await
                },
            )
            .await
        },
    )
    .await
}

pub(super) async fn compare_schema(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: FileReadComparison,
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
        // Internal backing indexes are not independent secondary indexes.
        for schema in [&mut source, &mut target] {
            schema
                .indexes
                .retain(|index| !index.is_primary && local_db::transferable_index(&index.name));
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
        if local_db::ambiguous_check_name(&name) {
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

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeTransferRequest,
) -> Result<NativeTransferReview, String> {
    if request.source.sql_scope.is_some() || request.target.sql_scope.is_some() {
        return super::live_sql_transfer::review(service, registry, &request).await;
    }
    file_pair::review(service, registry, &request).await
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
    file_pair::run(service, registry, &request, observation).await
}

#[cfg(test)]
#[path = "live_transfer/sqlite_scope_tests.rs"]
mod sqlite_scope_tests;

#[cfg(test)]
#[path = "live_transfer/tests.rs"]
mod tests;
