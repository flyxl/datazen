//! Read-only review and single-table, insert-only transfer between PostgreSQL and MySQL.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::migration::data_transfer::metadata::load_target_character_metadata;
use datazen::migration::data_transfer::model::{
    ColumnMapping, Endpoint, TableMappingStatus, TransferOptions,
};
use datazen::migration::data_transfer::plan_store::fingerprint_schemas;
use datazen::migration::data_transfer::structure::enrich_source_types;
use datazen::migration::data_transfer::transfer::adapter_registry::SyncAdapterRegistry;
use datazen::migration::data_transfer::{
    build_preview, column_ir_types_by_source, enforce_transfer_pairing,
    execute_transfer_data_with_write_observer, inspect_tables, source_schema_to_target_ir,
    TableInspectResult, TableMapping, TransferJob, TransferMode, TransferPreviewAdapters,
    ValueFormatter, WriteMode,
};
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, IRType, SyncSourceAdapter,
    SyncTargetAdapter, TableInfo, TableSchema, TableType,
};
use datazen_ui_api::native_transfer::{
    NativeDatabaseTransferOptions, NativeSqlScope, NativeTransferRequest, NativeTransferReview,
    TransferCatalog, TransferChoice, TransferEndpoint, TransferSide,
};

pub(super) fn scope(config: &ConnectionConfig) -> Result<NativeSqlScope, String> {
    let required = |value: &Option<String>, error: &str| {
        value
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| error.to_owned())
    };
    let schema = match config.database_type.as_str() {
        "postgresql" => Some(
            config
                .schema
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("public")
                .to_owned(),
        ),
        "mysql" => None,
        _ => return Err("This connection is not supported by native SQL Data Transfer.".into()),
    };
    Ok(NativeSqlScope {
        engine: config.database_type.clone(),
        database: required(
            &config.database,
            "Save an explicit database in the connection profile.",
        )?,
        schema,
    })
}

pub(super) fn scope_for_selection(
    config: &ConnectionConfig,
    requested: &NativeSqlScope,
) -> Result<NativeSqlScope, String> {
    if requested.engine != config.database_type || requested.database.trim().is_empty() {
        return Err("The selected database scope is unavailable.".into());
    }
    let schema = match (requested.engine.as_str(), requested.schema.as_deref()) {
        ("postgresql", Some(schema)) if !schema.trim().is_empty() => Some(schema.to_owned()),
        ("postgresql", None) => Some(
            config
                .schema
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("public")
                .to_owned(),
        ),
        ("mysql", None) => None,
        ("mysql", Some(schema)) if schema == requested.database => None,
        _ => return Err("The selected database scope is unavailable.".into()),
    };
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

pub(super) async fn tables(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    scope: &NativeSqlScope,
) -> Result<Vec<TableInfo>, String> {
    let mut tables = driver
        .get_tables(handle, &scope.database, scope.schema.as_deref())
        .await
        .map_err(|_| "Could not read the selected table catalog.")?;
    tables.retain(|table| {
        matches!(table.table_type, TableType::Table)
            && scope
                .schema
                .as_ref()
                .is_none_or(|name| table.schema.as_ref() == Some(name))
    });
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
    let opened = driver
        .connect(&config)
        .await
        .map_err(|_| "Could not open the database for catalog review.")?;
    let result = async {
        let identity = identity(driver.as_ref(), &opened, &scope).await?;
        let (scope_databases, scope_schemas) = if discover_namespaces {
            let (databases, schemas) = tokio::join!(
                driver.get_databases(&opened),
                driver.get_schemas(&opened, &scope.database),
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
                    scope.schema = schemas
                        .iter()
                        .find(|schema| schema.as_str() == "public")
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
        let tables: Vec<_> = tables(driver.as_ref(), &opened, &scope)
            .await?
            .into_iter()
            .map(|table| table.name)
            .collect();
        if choice
            .table
            .as_ref()
            .is_some_and(|table| !tables.contains(table))
        {
            return Err("The selected table no longer exists.".into());
        }
        choice.table = choice.table.or_else(|| tables.first().cloned());
        let (columns, column_types, primary_keys) = match &choice.table {
            Some(table) => {
                let table = schema(driver.as_ref(), &opened, &scope, table).await?;
                let keys = table.effective_primary_keys();
                let types = super::live_transfer::transfer_column_types(driver.as_ref(), &table);
                (
                    table
                        .columns
                        .into_iter()
                        .map(|column| column.name)
                        .collect(),
                    types,
                    keys,
                )
            }
            None => (Vec::new(), Vec::new(), Vec::new()),
        };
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
    }
    .await;
    let _ = driver.disconnect(opened).await;
    result
}

pub(super) struct Side {
    pub(super) scope: NativeSqlScope,
    pub(super) config: ConnectionConfig,
    pub(super) driver: Arc<dyn DatabaseDriver>,
    read_source: bool,
}

impl Side {
    pub(super) async fn load(
        service: &ConnectionService,
        registry: &DriverRegistry,
        reviewed: &TransferEndpoint,
        side: TransferSide,
    ) -> Result<Self, String> {
        let config = super::live_transfer::read_profile(service, &reviewed.connection_id).await?;
        let read_source = side == TransferSide::Source;
        let scope = match (&reviewed.sql_scope, reviewed.explicit_scope) {
            (Some(requested), true) if !read_source => transfer_target_scope(&config, requested)?,
            (Some(requested), true) => scope_for_selection(&config, requested)?,
            _ => scope(&config)?,
        };
        if Some(&scope) != reviewed.sql_scope.as_ref() {
            return Err("The selected connection scope changed. Select the table again.".into());
        }
        let driver = driver(registry, &scope).await?;
        Ok(Self {
            scope,
            config,
            driver,
            read_source,
        })
    }

    pub(super) async fn open(
        &self,
        endpoint: &TransferEndpoint,
        read_only: bool,
    ) -> Result<ConnectionHandle, String> {
        if self.read_source && !read_only {
            return Err("The transfer source can only be opened read-only.".into());
        }
        let config = config_for_scope(self.config.clone(), &self.scope, read_only)?;
        let handle = self
            .driver
            .connect(&config)
            .await
            .map_err(|_| "Could not open the selected database.")?;
        if identity(self.driver.as_ref(), &handle, &self.scope)
            .await
            .as_deref()
            != Ok(endpoint.identity.as_str())
        {
            let _ = self.driver.disconnect(handle).await;
            return Err(
                "The selected database identity could not be reverified. Select it again.".into(),
            );
        }
        Ok(handle)
    }

    pub(super) fn endpoint(&self, handle: &ConnectionHandle) -> Endpoint {
        Endpoint {
            db_session_id: handle.id.clone(),
            database: self.scope.database.clone(),
            schema: self.scope.schema.clone(),
        }
    }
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

struct Plan {
    job: TransferJob,
    inspected: Vec<TableInspectResult>,
    source_schemas: HashMap<String, TableSchema>,
    src_adapter: Arc<dyn SyncSourceAdapter>,
    tgt_adapter: Arc<dyn SyncTargetAdapter>,
    fingerprint: String,
    scope: datazen::migration::data_transfer::recordset::SourceScope,
}

async fn prepare(
    source: &Side,
    sh: &ConnectionHandle,
    target: &Side,
    th: &ConnectionHandle,
    request: &NativeTransferRequest,
) -> Result<Plan, String> {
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
        let engine = if target.scope.engine == "mysql" {
            "MySQL"
        } else {
            "PostgreSQL"
        };
        return Err(format!(
            "The selected {engine} table is not proven transactional."
        ));
    }
    let mut seen_source = HashSet::new();
    let mut seen_target = HashSet::new();
    if request.columns.is_empty()
        || request.columns.iter().any(|(left, right)| {
            !seen_source.insert(left)
                || !seen_target.insert(right)
                || !source_table.columns.iter().any(|c| &c.name == left)
                || !target_table.columns.iter().any(|c| &c.name == right)
        })
    {
        return Err("Review the column mappings before transfer.".into());
    }
    let mut mapping = TableMapping::auto(request.source.table.clone());
    mapping.target_table = request.target.table.clone();
    mapping.column_mappings = request
        .columns
        .iter()
        .map(|(left, right)| ColumnMapping {
            source_column: left.clone(),
            target_column: right.clone(),
            skip: false,
            target_native_type: None,
        })
        .collect();
    super::live_transfer_scope::apply(&mut mapping, &request.source_selection)?;
    let job = TransferJob {
        source: source.endpoint(sh),
        target: Some(target.endpoint(th)),
        sql_file_target: None,
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![mapping],
        options,
    };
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
    if target.scope.engine == "postgresql" {
        // The regular Pg catalog suppresses typmods. Validate against the exact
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
    let fingerprint = super::live_transfer::fingerprint(&(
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
        job,
        inspected,
        source_schemas,
        src_adapter,
        tgt_adapter,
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
    if !matches!(
        (from, to),
        (Some("postgresql"), Some("mysql")) | (Some("mysql"), Some("postgresql"))
    ) {
        return Err(
            "Server transfer currently supports PostgreSQL and MySQL in either direction.".into(),
        );
    }
    Ok((
        Side::load(service, registry, &request.source, TransferSide::Source).await?,
        Side::load(service, registry, &request.target, TransferSide::Target).await?,
    ))
}

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeTransferRequest,
) -> Result<NativeTransferReview, String> {
    let (source, target) = sides(service, registry, &request).await?;
    let sh = source.open(&request.source, true).await?;
    let result = async {
        let th = target.open(&request.target, true).await?;
        let result = async {
            let plan = prepare(&source, &sh, &target, &th, &request).await?;
            let source_selection = super::live_transfer_scope::summarize(
                source.driver.as_ref(),
                &sh,
                &plan.job.source,
                &plan.job.tables[0],
                plan.scope,
                plan.inspected
                    .first()
                    .and_then(|table| table.source_row_count),
            )
            .await?;
            Ok(NativeTransferReview {
                fingerprint: plan.fingerprint,
                source_selection,
            })
        }
        .await;
        let _ = target.driver.disconnect(th).await;
        result
    }
    .await;
    let _ = source.driver.disconnect(sh).await;
    result
}

pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeTransferRequest,
    observation: &mut super::live_transfer::TransferObservation,
) -> Result<u64, String> {
    if request.reviewed_schema.is_none() {
        return Err("Review the transfer before inserting rows.".into());
    }
    // Recheck on a non-writing connection before opening the writable target.
    review(service, registry, request.clone()).await?;
    let (source, target) = sides(service, registry, &request).await?;
    let sh = source.open(&request.source, true).await?;
    let result = async {
        let th = target.open(&request.target, false).await?;
        let result = async {
            let plan = prepare(&source, &sh, &target, &th, &request).await?;
            let source_table = plan
                .source_schemas
                .get(&request.source.table)
                .ok_or("Source table structure is unavailable.")?;
            let ir = source_schema_to_target_ir(
                plan.src_adapter.as_ref(),
                source_table,
                None,
                &request.target.table,
            );
            let ir_types =
                HashMap::from([(request.source.table.clone(), column_ir_types_by_source(&ir))]);
            let formatter = ValueFormatter::Ir {
                tgt_adapter: plan.tgt_adapter.as_ref(),
                source_column_ir_types: &ir_types,
            };
            let result = execute_transfer_data_with_write_observer(
                source.driver.as_ref(),
                &sh,
                target.driver.as_ref(),
                &th,
                &plan.job,
                &plan.inspected,
                &plan.source_schemas,
                &formatter,
                None,
                false,
                None,
                None,
                Some(observation.write_observer()),
            )
            .await
            .map_err(|_| "Data Transfer failed before reporting a commit.")?;
            observation.observe(result)
        }
        .await;
        let _ = target.driver.disconnect(th).await;
        result
    }
    .await;
    let _ = source.driver.disconnect(sh).await;
    result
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
