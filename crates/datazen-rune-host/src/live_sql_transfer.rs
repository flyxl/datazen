//! Read-only review and single-table, insert-only transfer for approved server pairs.
#[path = "live_sql_transfer/side.rs"]
mod side;
use super::transfer_insert::{insert_job, Plan};
pub(super) use side::Side;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::migration::data_transfer::metadata::load_target_character_metadata;
use datazen::migration::data_transfer::model::{Endpoint, TableMappingStatus, TransferOptions};
use datazen::migration::data_transfer::plan_store::fingerprint_schemas;
use datazen::migration::data_transfer::structure::enrich_source_types;
use datazen::migration::data_transfer::transfer::adapter_registry::SyncAdapterRegistry;
use datazen::migration::data_transfer::{
    build_preview, enforce_transfer_pairing, inspect_tables, TransferPreviewAdapters,
};
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, IRType, SyncSourceAdapter, TableInfo,
    TableSchema, TableType,
};
use datazen_ui_api::native_transfer::{
    NativeDatabaseTransferOptions, NativeSqlScope, NativeTransferRequest, NativeTransferReview,
    TransferCatalog, TransferChoice, TransferEndpoint, TransferSide,
};

pub(super) fn scope(config: &ConnectionConfig) -> Result<NativeSqlScope, String> {
    let server = datazen_driver_api::driver_server_profile(&config.database_type)
        .ok_or("This connection is not supported by native SQL Data Transfer.")?;
    Ok(NativeSqlScope {
        engine: config.database_type.clone(),
        database: config
            .database
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Save an explicit database in the connection profile.")?,
        schema: server.schema(config.schema.as_deref()).map(str::to_owned),
    })
}

pub(super) fn scope_for_selection(
    config: &ConnectionConfig,
    requested: &NativeSqlScope,
) -> Result<NativeSqlScope, String> {
    if requested.engine != config.database_type || requested.database.trim().is_empty() {
        return Err("The selected database scope is unavailable.".into());
    }
    let schema = datazen_driver_api::driver_server_profile(&requested.engine)
        .ok_or("The selected database scope is unavailable.")?
        .selected_schema(
            config.schema.as_deref(),
            &requested.database,
            requested.schema.as_deref(),
        )?
        .map(str::to_owned);
    Ok(NativeSqlScope {
        schema,
        ..requested.clone()
    })
}

fn config_for_scope(
    mut config: ConnectionConfig,
    scope: &NativeSqlScope,
    read_only: bool,
) -> Result<ConnectionConfig, String> {
    if config.database_type != scope.engine {
        return Err("The selected database driver changed. Select the connection again.".into());
    }
    if !read_only && config.read_only {
        return Err("The target is read-only.".into());
    }
    config.database = Some(scope.database.clone());
    config.schema.clone_from(&scope.schema);
    config.read_only = read_only;
    Ok(config)
}

async fn driver(
    registry: &DriverRegistry,
    scope: &NativeSqlScope,
) -> Result<Arc<dyn DatabaseDriver>, String> {
    registry
        .get(&scope.engine)
        .await
        .ok_or_else(|| "The transfer driver is unavailable.".into())
}

async fn identity(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    scope: &NativeSqlScope,
) -> Result<String, String> {
    driver
        .physical_database_identity(handle, &scope.database)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| "Could not verify the physical database identity.".into())
}

// Keep views in the catalog for target name collision checks. The table
// picker alone narrows the result to physical tables.
async fn catalog_entries(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    scope: &NativeSqlScope,
) -> Result<Vec<TableInfo>, String> {
    let mut tables = driver
        .get_tables(handle, &scope.database, scope.schema.as_deref())
        .await
        .map_err(|_| "Could not read the selected table catalog.")?;
    if let Some(schema) = scope.schema.as_deref() {
        tables.retain(|table| table.schema.as_deref() == Some(schema));
    }
    Ok(tables)
}

pub(super) async fn tables(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    scope: &NativeSqlScope,
) -> Result<Vec<TableInfo>, String> {
    let mut tables = catalog_entries(driver, handle, scope).await?;
    tables.retain(|table| matches!(table.table_type, TableType::Table));
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(tables)
}

pub(super) async fn schema(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    scope: &NativeSqlScope,
    table: &str,
) -> Result<TableSchema, String> {
    driver
        .get_table_schema(handle, table, &scope.database, scope.schema.as_deref())
        .await
        .map_err(|_| "Could not read the selected table structure.".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetScope {
    Fixed,
    Database,
    Namespace,
}

pub(super) async fn catalog(
    registry: &DriverRegistry,
    config: ConnectionConfig,
    choice: TransferChoice,
    side: TransferSide,
    target_scope: TargetScope,
) -> Result<TransferCatalog, String> {
    let mut choice = choice;
    let database_only = side == TransferSide::Target && target_scope == TargetScope::Database;
    let scope = match &choice.requested_scope {
        Some(requested) if database_only => {
            let scope = transfer_target_scope(&config, requested)?;
            choice.requested_scope = Some(scope.clone());
            scope
        }
        Some(requested) => scope_for_selection(&config, requested)?,
        None => scope(&config)?,
    };
    let mut catalog = catalog_in_scope(
        registry,
        config,
        choice,
        scope,
        side == TransferSide::Source || target_scope != TargetScope::Fixed,
    )
    .await?;
    if database_only {
        catalog.scope_schemas.clear();
    }
    Ok(catalog)
}

fn transfer_target_scope(
    config: &ConnectionConfig,
    requested: &NativeSqlScope,
) -> Result<NativeSqlScope, String> {
    let selected = scope_for_selection(config, requested)?;
    let configured = scope(config)?;
    if selected.schema != configured.schema {
        return Err("The target schema changed. Select the target again.".into());
    }
    Ok(selected)
}

pub(super) async fn catalog_in_scope(
    registry: &DriverRegistry,
    config: ConnectionConfig,
    mut choice: TransferChoice,
    mut scope: NativeSqlScope,
    discover_namespaces: bool,
) -> Result<TransferCatalog, String> {
    let read_only = config.read_only;
    let config = config_for_scope(config, &scope, true)?;
    let driver = driver(registry, &scope).await?;
    super::transfer_support::with_connection(
        driver.as_ref(),
        &config,
        "Could not open the database for catalog review.".into(),
        async |opened| {
            let identity = identity(driver.as_ref(), opened, &scope).await?;
            let (scope_databases, scope_schemas) = if discover_namespaces {
                let (databases, schemas) = tokio::join!(
                    driver.get_databases(opened),
                    driver.get_schemas(opened, &scope.database),
                );
                let databases = databases.unwrap_or_default();
                let schemas = schemas.ok().flatten().unwrap_or_default();
                if let Some(requested) = &choice.requested_scope {
                    if let Some(schema) = &requested.schema {
                        if scope.schema.is_some() && !schemas.contains(schema) {
                            return Err("The selected schema is unavailable.".into());
                        }
                    } else if scope
                        .schema
                        .as_ref()
                        .is_some_and(|schema| !schemas.contains(schema))
                    {
                        let preferred = datazen_driver_api::driver_server_profile(&scope.engine)
                            .and_then(|server| server.default_schema);
                        scope.schema = schemas
                            .iter()
                            .find(|schema| Some(schema.as_str()) == preferred)
                            .or_else(|| schemas.first())
                            .cloned();
                        if scope.schema.is_none() {
                            return Err("The selected database has no available schema.".into());
                        }
                    }
                }
                (databases, schemas)
            } else {
                (Vec::new(), Vec::new())
            };
            let tables: Vec<_> = tables(driver.as_ref(), opened, &scope)
                .await?
                .into_iter()
                .map(|table| table.name)
                .collect();
            let (columns, column_types, primary_keys) = super::transfer_support::selected_columns(
                driver.as_ref(),
                &mut choice,
                &tables,
                String::from("The selected table no longer exists."),
                async |table| schema(driver.as_ref(), opened, &scope, table).await,
            )
            .await?;
            if choice.requested_scope.is_some() {
                choice.requested_scope = Some(scope.clone());
            }
            Ok(TransferCatalog {
                scope_databases,
                scope_schemas,
                choice,
                tables,
                columns,
                column_types,
                primary_keys,
                identity,
                read_only,
                sql_scope: Some(scope),
            })
        },
    )
    .await
}

pub(super) fn database_options(
    request: NativeDatabaseTransferOptions,
) -> Result<TransferOptions, String> {
    let options = TransferOptions {
        batch_size: request.batch_size,
        stop_on_error: request.stop_on_error,
        ..TransferOptions::default()
    };
    options.validate().map_err(|error| error.to_string())?;
    Ok(options)
}

async fn prepare<'a>(
    source: &'a Side,
    sh: &'a ConnectionHandle,
    target: &'a Side,
    th: &'a ConnectionHandle,
    request: &NativeTransferRequest,
) -> Result<Plan<'a>, String> {
    let options = database_options(request.options)?;
    if target.config.read_only {
        return Err("The target is read-only.".into());
    }
    let src = source.driver.as_ref();
    let tgt = target.driver.as_ref();
    let source_tables = tables(src, sh, &source.scope).await?;
    let target_tables = tables(tgt, th, &target.scope).await?;
    if !source_tables.iter().any(|t| t.name == request.source.table)
        || !target_tables.iter().any(|t| t.name == request.target.table)
    {
        return Err("Both selected tables must still exist.".into());
    }
    let source_table = schema(src, sh, &source.scope, &request.source.table).await?;
    let mut target_table = schema(tgt, th, &target.scope, &request.target.table).await?;
    if target_table.table_options.supports_consistent_snapshot != Some(true) {
        let engine = datazen_driver_api::driver_server_profile(&target.scope.engine)
            .ok_or("The selected database scope is unavailable.")?
            .label;
        return Err(format!(
            "The selected {engine} table is not proven transactional."
        ));
    }
    let job = insert_job(
        request,
        source.endpoint(sh),
        target.endpoint(th),
        &source_table,
        &target_table,
        options,
    )?;
    let adapters = SyncAdapterRegistry::new();
    adapters.ensure_pair(&source.scope.engine, &target.scope.engine)?;
    let src_adapter = adapters
        .get_source(&source.scope.engine)
        .ok_or("The source transfer adapter is unavailable.")?;
    let tgt_adapter = adapters
        .get_target(&target.scope.engine)
        .ok_or("The target transfer adapter is unavailable.")?;
    let mut source_schemas = HashMap::from([(request.source.table.clone(), source_table)]);
    enrich_source_types(
        src_adapter.as_ref(),
        src,
        sh,
        &job.source,
        &mut source_schemas,
    )
    .await
    .map_err(|_| "Could not verify the source column types.")?;
    if datazen_driver_api::driver_server_profile(&target.scope.engine)
        .is_some_and(|server| server.verify_column_modifiers)
    {
        // If the catalog suppresses type modifiers, validate against the exact
        // declaration, not an apparently unbounded numeric or varchar.
        let target_types = adapters
            .get_source(&target.scope.engine)
            .ok_or("The target type adapter is unavailable.")?;
        let mut schemas = HashMap::from([(request.target.table.clone(), target_table)]);
        enrich_source_types(
            target_types.as_ref(),
            tgt,
            th,
            &target.endpoint(th),
            &mut schemas,
        )
        .await
        .map_err(|_| "Could not verify the target column types.")?;
        target_table = schemas
            .remove(&request.target.table)
            .ok_or("Target table structure is unavailable.")?;
        let source_table = source_schemas
            .get(&request.source.table)
            .ok_or("Source table structure is unavailable.")?;
        validate_reverse_columns(
            source_table,
            &target_table,
            src_adapter.as_ref(),
            target_types.as_ref(),
            &request.columns,
        )?;
    }
    let schema_fingerprint = fingerprint_schemas([
        (
            "source".into(),
            source_schemas.get(&request.source.table).cloned(),
        ),
        ("target".into(), Some(target_table.clone())),
    ])
    .map_err(|_| "Could not identify the reviewed table structures.")?;
    let targets = HashMap::from([(request.target.table.clone(), target_table)]);
    let mut inspected = inspect_tables(
        &source_tables,
        &target_tables,
        &job.tables,
        &source_schemas,
        &targets,
        job.mode,
        &HashMap::new(),
    );
    let metadata = load_target_character_metadata(
        tgt_adapter.as_ref(),
        tgt,
        th,
        &target.endpoint(th),
        &request.target.table,
    )
    .await
    .map_err(|_| "Could not verify target character metadata.")?
    .into_iter()
    .collect::<BTreeMap<_, _>>();
    let scope = super::live_transfer_scope::validate(
        &job.tables[0],
        source_schemas
            .get(&request.source.table)
            .ok_or("Source table structure is unavailable.")?,
        src,
    )?;
    let fingerprint = super::transfer_support::fingerprint(&(
        schema_fingerprint,
        &metadata,
        &job.tables,
        &job.options,
    ))?;
    if request
        .reviewed_schema
        .as_ref()
        .is_some_and(|reviewed| reviewed != &fingerprint)
    {
        return Err("A table structure changed. Review the transfer again.".into());
    }
    for entry in &mut inspected {
        for (name, (charset, collation)) in &metadata {
            if let Some(column) = entry.target_column_types.get_mut(name) {
                column.character_set.clone_from(charset);
                column.collation.clone_from(collation);
            }
        }
    }
    let pairing = enforce_transfer_pairing(&source.scope.engine, &target.scope.engine)
        .map_err(|_| "The SQL transfer pairing is unavailable.")?;
    let preview = build_preview(
        &job,
        &inspected,
        &pairing,
        &source_schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: src_adapter.as_ref(),
            tgt_adapter: tgt_adapter.as_ref(),
        }),
    )
    .map_err(|e| e.to_string())?;
    if !preview.can_execute
        || !inspected
            .iter()
            .any(|t| t.enabled && t.status == TableMappingStatus::Matched)
    {
        return Err(preview
            .block_reason
            .unwrap_or_else(|| "The transfer plan cannot execute.".into()));
    }
    Ok(Plan {
        source: (src, sh),
        target: (tgt, th),
        failed: "Data Transfer failed before reporting a commit.",
        job,
        inspected,
        source_schemas,
        adapters: Some((src_adapter, tgt_adapter)),
        fingerprint,
        scope,
    })
}

/// The shared Pg target adapter does not yet prove arbitrary narrowing safe.
pub(super) fn validate_reverse_columns(
    source: &TableSchema,
    target: &TableSchema,
    source_adapter: &dyn SyncSourceAdapter,
    target_types: &dyn SyncSourceAdapter,
    columns: &[(String, String)],
) -> Result<(), String> {
    for (left, right) in columns {
        let src = source
            .columns
            .iter()
            .find(|c| &c.name == left)
            .ok_or("Source column is unavailable.")?;
        let dst = target
            .columns
            .iter()
            .find(|c| &c.name == right)
            .ok_or("Target column is unavailable.")?;
        let from = source_adapter.column_to_ir(src, None).ir_type;
        let to = target_types.column_to_ir(dst, None).ir_type;
        let target_name = dst.data_type.to_ascii_lowercase();
        let signed_target = matches!(target_name.as_str(), "smallint" | "integer" | "bigint");
        let signed_source = !src
            .data_type
            .split_ascii_whitespace()
            .any(|s| s.eq_ignore_ascii_case("unsigned") || s.eq_ignore_ascii_case("zerofill"));
        let safe = match (&from, &to) {
            (IRType::Int8 | IRType::Int16, IRType::Int16 | IRType::Int32 | IRType::Int64)
            | (IRType::Int32, IRType::Int32 | IRType::Int64)
            | (IRType::Int64, IRType::Int64) => signed_source && signed_target,
            (
                IRType::Decimal {
                    precision: p,
                    scale: s,
                },
                IRType::Decimal {
                    precision: q,
                    scale: t,
                },
            ) => {
                *p > 0
                    && *p >= *s
                    && (target_name == "numeric" || (*q >= *t && *t >= *s && q - t >= p - s))
            }
            (IRType::Varchar { length: Some(p) }, IRType::Varchar { length: Some(q) }) => {
                target_name.starts_with("character varying(") && q >= p
            }
            (IRType::Varchar { length: Some(_) }, IRType::Text) => target_name == "text",
            (IRType::Varchar { length: Some(_) }, IRType::Varchar { length: None }) => {
                target_name == "character varying"
            }
            _ => false,
        };
        if !safe {
            return Err(format!(
                "Cannot prove a lossless conversion from {left} ({}) to {right} ({}).",
                src.data_type, dst.data_type
            ));
        }
    }
    Ok(())
}

async fn sides(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeTransferRequest,
) -> Result<(Side, Side), String> {
    if request.source.connection_id == request.target.connection_id
        || request.source.identity == request.target.identity
    {
        return Err("Select two different databases.".into());
    }
    let from = request.source.sql_scope.as_ref().map(|s| s.engine.as_str());
    let to = request.target.sql_scope.as_ref().map(|s| s.engine.as_str());
    if !from
        .zip(to)
        .is_some_and(|(source, target)| {
            datazen_driver_api::server_transfer_supported(source, target)
        })
    {
        return Err(datazen_driver_api::UNSUPPORTED_SERVER_TRANSFER_PAIR.into());
    }
    Ok((
        Side::load(service, registry, &request.source, TransferSide::Source).await?,
        Side::load(service, registry, &request.target, TransferSide::Target).await?,
    ))
}

async fn with_plan<T>(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeTransferRequest,
    read_only: bool,
    use_plan: impl AsyncFnOnce(Plan<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let (source, target) = sides(service, registry, request).await?;
    let sh = source.open(&request.source, true).await?;
    let result = async {
        let th = target.open(&request.target, read_only).await?;
        let result = match prepare(&source, &sh, &target, &th, request).await {
            Ok(plan) => use_plan(plan).await,
            Err(message) => Err(message),
        };
        let _ = target.driver.disconnect(th).await;
        result
    }
    .await;
    let _ = source.driver.disconnect(sh).await;
    result
}

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeTransferRequest,
) -> Result<NativeTransferReview, String> {
    with_plan(service, registry, request, true, async |plan| {
        plan.review().await
    })
    .await
}

pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeTransferRequest,
    observation: &mut super::transfer_support::TransferObservation,
) -> Result<u64, String> {
    if request.reviewed_schema.is_none() {
        return Err("Review the transfer before inserting rows.".into());
    }
    // Recheck on a non-writing connection before opening the writable target.
    review(service, registry, &request).await?;
    with_plan(service, registry, &request, false, async |plan| {
        plan.execute(observation).await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_transfer_uses_bounded_core_options_without_destructive_consent() {
        let request = NativeDatabaseTransferOptions {
            batch_size: 13,
            stop_on_error: false,
        };
        let options = database_options(request).unwrap();
        assert_eq!(options.batch_size, 13);
        assert!(!options.stop_on_error);
        assert!(!options.confirmed_destructive);
        assert!(!options.use_target_default_collation);
        for batch_size in [0, u32::MAX] {
            assert!(database_options(NativeDatabaseTransferOptions {
                batch_size,
                ..request
            })
            .is_err());
        }
    }
}
