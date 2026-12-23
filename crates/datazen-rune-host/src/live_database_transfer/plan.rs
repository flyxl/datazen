use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::migration::data_transfer::{
    build_database_structure_plan, build_preview, capture_target_fk_dependencies,
    enforce_transfer_pairing, inspect_tables, is_same_family,
    metadata::load_target_character_metadata,
    model::{
        ColumnMapping, Endpoint, TableInspectResult, TableMapping, TransferJob, TransferMode,
        TransferOptions, TransferPreview, WriteMode,
    },
    order_selected_tables,
    plan_store::fingerprint_schemas,
    recordset::{build_source_scope_for_driver, count_scoped_rows_sql, parse_scoped_row_count},
    reorder_inspected_tables, reorder_preview_write_plans, structure,
    transfer::adapter_registry::SyncAdapterRegistry,
    DdlPreviewKind, TransferPreviewAdapters,
};
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, SyncSourceAdapter, SyncTargetAdapter,
    TableInfo, TableSchema, TableType,
};
use datazen_ui_api::{
    native_database_transfer::{PlanRequest, Reviewed, Statement, StatementKind, WritePreview},
    native_transfer::{NativeSqlFileMode, NativeSqlFileWriteMode, TransferEndpoint, TransferSide},
};

use super::super::{live_sql_transfer, live_transfer, live_transfer_scope};

enum Side {
    SQLite {
        config: ConnectionConfig,
        driver: Arc<dyn DatabaseDriver>,
    },
    Server(live_sql_transfer::Side),
}

impl Side {
    async fn load(
        service: &ConnectionService,
        registry: &DriverRegistry,
        endpoint: &TransferEndpoint,
        side: TransferSide,
    ) -> Result<Self, String> {
        if endpoint.sql_scope.is_some() {
            return Ok(Self::Server(
                live_sql_transfer::Side::load(service, registry, endpoint, side).await?,
            ));
        }
        Ok(Self::SQLite {
            config: live_transfer::profile(service, &endpoint.connection_id).await?,
            driver: live_transfer::driver(registry).await?,
        })
    }

    fn driver(&self) -> &dyn DatabaseDriver {
        match self {
            Self::SQLite { driver, .. } => driver.as_ref(),
            Self::Server(side) => side.driver.as_ref(),
        }
    }

    fn driver_arc(&self) -> Arc<dyn DatabaseDriver> {
        match self {
            Self::SQLite { driver, .. } => Arc::clone(driver),
            Self::Server(side) => Arc::clone(&side.driver),
        }
    }

    fn config(&self) -> &ConnectionConfig {
        match self {
            Self::SQLite { config, .. } => config,
            Self::Server(side) => &side.config,
        }
    }

    fn read_only(&self) -> bool {
        match self {
            Self::SQLite { config, .. } => config.read_only,
            Self::Server(side) => side.config.read_only,
        }
    }

    async fn open(
        &self,
        endpoint: &TransferEndpoint,
        read_only: bool,
    ) -> Result<ConnectionHandle, String> {
        match self {
            Self::Server(side) => side.open(endpoint, read_only).await,
            Self::SQLite { config, driver } => {
                live_transfer::validate_named_file(config, &endpoint.identity)?;
                let mut config = config.clone();
                config.read_only = read_only;
                let handle = driver
                    .connect(&config)
                    .await
                    .map_err(|_| "Could not open the selected SQLite database.")?;
                if live_transfer::identity(driver.as_ref(), &handle)
                    .await
                    .as_deref()
                    != Ok(endpoint.identity.as_str())
                    || live_transfer::validate_named_file(&config, &endpoint.identity).is_err()
                {
                    let _ = driver.disconnect(handle).await;
                    return Err(
                        "The selected SQLite file changed. Select the connection again.".into(),
                    );
                }
                Ok(handle)
            }
        }
    }

    fn endpoint(&self, handle: &ConnectionHandle) -> Endpoint {
        match self {
            Self::SQLite { .. } => Endpoint {
                db_session_id: handle.id.clone(),
                database: "main".into(),
                schema: None,
            },
            Self::Server(side) => side.endpoint(handle),
        }
    }

    async fn catalog(
        &self,
        handle: &ConnectionHandle,
        endpoint: &Endpoint,
    ) -> Result<Vec<TableInfo>, String> {
        let mut tables = self
            .driver()
            .get_tables(handle, &endpoint.database, endpoint.schema.as_deref())
            .await
            .map_err(|_| "Could not read the selected table catalog.")?;
        if let Some(scope) = endpoint.schema.as_deref() {
            tables.retain(|table| table.schema.as_deref() == Some(scope));
        }
        Ok(tables)
    }

    async fn schema(
        &self,
        handle: &ConnectionHandle,
        endpoint: &Endpoint,
        name: &str,
    ) -> Result<TableSchema, String> {
        self.driver()
            .get_table_schema(handle, name, &endpoint.database, endpoint.schema.as_deref())
            .await
            .map_err(|_| "Could not read the selected table structure.".into())
    }
}

pub(super) struct Sides {
    source: Side,
    target: Side,
}

pub(super) struct Handles {
    pub source: ConnectionHandle,
    pub target: ConnectionHandle,
}

impl Sides {
    pub(super) async fn load(
        service: &ConnectionService,
        registry: &DriverRegistry,
        request: &PlanRequest,
    ) -> Result<Self, String> {
        if request.source.connection_id == request.target.connection_id
            || (request.source.identity == request.target.identity
                && request.source.sql_scope == request.target.sql_scope)
        {
            return Err("Choose different source and target database scopes.".into());
        }
        let target = Side::load(service, registry, &request.target, TransferSide::Target).await?;
        if target.read_only() {
            return Err("The target is read-only.".into());
        }
        Ok(Self {
            source: Side::load(service, registry, &request.source, TransferSide::Source).await?,
            target,
        })
    }

    pub(super) async fn open(
        &self,
        request: &PlanRequest,
        writable: bool,
    ) -> Result<Handles, String> {
        let source = self.source.open(&request.source, true).await?;
        match self.target.open(&request.target, !writable).await {
            Ok(target) => Ok(Handles { source, target }),
            Err(error) => {
                let _ = self.source.driver().disconnect(source).await;
                Err(error)
            }
        }
    }

    pub(super) fn source_driver(&self) -> &dyn DatabaseDriver {
        self.source.driver()
    }

    pub(super) fn target_driver(&self) -> &dyn DatabaseDriver {
        self.target.driver()
    }

    pub(super) fn source_driver_arc(&self) -> Arc<dyn DatabaseDriver> {
        self.source.driver_arc()
    }

    pub(super) fn target_driver_arc(&self) -> Arc<dyn DatabaseDriver> {
        self.target.driver_arc()
    }

    pub(super) fn endpoint_identities(
        &self,
    ) -> Result<
        (
            datazen::services::migration_endpoint::EndpointIdentity,
            datazen::services::migration_endpoint::EndpointIdentity,
        ),
        String,
    > {
        use datazen::services::migration_endpoint::checked_identify;

        let source = checked_identify(self.source.config(), self.source_driver())
            .map_err(|_| "Could not verify the source service identity.")?;
        let target = checked_identify(self.target.config(), self.target_driver())
            .map_err(|_| "Could not verify the target service identity.")?;
        Ok((source, target))
    }

    pub(super) fn target_endpoint(&self, handle: &ConnectionHandle) -> Endpoint {
        self.target.endpoint(handle)
    }
}

impl Handles {
    pub(super) async fn close(self, sides: &Sides) {
        let _ = sides.source_driver().disconnect(self.source).await;
        let _ = sides.target_driver().disconnect(self.target).await;
    }
}

pub(super) struct Prepared {
    pub job: TransferJob,
    pub inspected: Vec<TableInspectResult>,
    pub schemas: HashMap<String, TableSchema>,
    pub target_schemas: HashMap<String, TableSchema>,
    pub source_adapter: Arc<dyn SyncSourceAdapter>,
    pub target_adapter: Arc<dyn SyncTargetAdapter>,
    pub preview: TransferPreview,
    pub fingerprint: String,
    pub generated_scope: String,
    pub direct: bool,
    pub local_transactional_targets: bool,
}

impl Prepared {
    pub(super) async fn estimate_preview_rows(
        &mut self,
        sides: &Sides,
        handle: &ConnectionHandle,
        cancelled: &AtomicBool,
    ) {
        let driver = sides.source_driver();
        for entry in &mut self.preview.write_plans {
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            let (Some(schema), Some(mapping)) = (
                self.schemas.get(&entry.source_table),
                self.job
                    .tables
                    .iter()
                    .find(|table| table.source_table == entry.source_table),
            ) else {
                continue;
            };
            let Ok(scope) = build_source_scope_for_driver(
                schema,
                mapping.source_filter.as_ref(),
                mapping.recordset.as_ref(),
                driver,
            ) else {
                continue;
            };
            let sql = count_scoped_rows_sql(driver, &self.job.source, &entry.source_table, &scope);
            if let Ok(result) = driver
                .query_with_params(handle, &sql, &scope.count_params)
                .await
            {
                let value = result
                    .rows
                    .first()
                    .and_then(|row| row.first())
                    .and_then(Option::as_ref);
                let limit = mapping
                    .recordset
                    .as_ref()
                    .and_then(|recordset| recordset.limit);
                entry.estimated_rows = parse_scoped_row_count(value, limit).ok();
            }
        }
    }

    pub(super) fn review(&self, token: String, destructive: bool) -> Reviewed {
        let write_plans = &self.preview.write_plans;
        let statements = self
            .preview
            .ddl
            .iter()
            .map(|entry| Statement {
                source: entry.source_table.clone(),
                target: entry.target_table.clone(),
                kind: match entry.kind {
                    DdlPreviewKind::Table => StatementKind::CreateTable,
                    DdlPreviewKind::Index => StatementKind::CreateIndex,
                    DdlPreviewKind::ForeignKey => StatementKind::AddForeignKey,
                    DdlPreviewKind::DropTable => StatementKind::DropTable,
                },
                sql: entry.ddl.clone(),
            })
            .chain(write_plans.iter().flat_map(|entry| {
                entry.preamble.iter().map(|sql| Statement {
                    source: entry.source_table.clone(),
                    target: entry.target_table.clone(),
                    kind: StatementKind::TruncateTable,
                    sql: sql.clone(),
                })
            }))
            .collect();
        Reviewed {
            token,
            generated_scope: self.generated_scope.clone(),
            destructive,
            warnings: self.preview.warnings.clone(),
            statements,
            tables: write_plans
                .iter()
                .map(|entry| WritePreview {
                    source: entry.source_table.clone(),
                    target: entry.target_table.clone(),
                    mapped_columns: entry.mapped_columns.len(),
                    estimated_rows: entry.estimated_rows,
                    source_filter: entry.source_filter_preview.clone(),
                    recordset: entry.recordset_preview.clone(),
                })
                .collect(),
        }
    }
}

pub(super) async fn prepare(
    sides: &Sides,
    handles: &Handles,
    request: &PlanRequest,
) -> Result<Prepared, String> {
    if request.tables.is_empty() {
        return Err("Select at least one source table.".into());
    }
    let source = sides.source.endpoint(&handles.source);
    let target = sides.target.endpoint(&handles.target);
    let src = sides.source_driver();
    let tgt = sides.target_driver();
    let source_engine = src.driver_type();
    let target_engine = tgt.driver_type();
    let adapters = SyncAdapterRegistry::new();
    let pairing = enforce_transfer_pairing(&source_engine, &target_engine)
        .map_err(|_| "The selected database pairing does not support transfer.")?;
    adapters
        .ensure_pair(&source_engine, &target_engine)
        .map_err(|_| "The selected database drivers have no transfer adapter.")?;
    let source_adapter = adapters
        .get_source(&source_engine)
        .ok_or("The source transfer adapter is unavailable.")?;
    let target_adapter = adapters
        .get_target(&target_engine)
        .ok_or("The target transfer adapter is unavailable.")?;
    let write_mode = match request.write_mode {
        NativeSqlFileWriteMode::Insert => WriteMode::Insert,
        NativeSqlFileWriteMode::TruncateInsert => WriteMode::TruncateInsert,
        NativeSqlFileWriteMode::DropCreateInsert => WriteMode::DropCreateInsert,
    };
    if matches!(&sides.target, Side::SQLite { .. }) && write_mode == WriteMode::TruncateInsert {
        return Err(
            "SQLite does not support Truncate + Insert. Choose Insert or Drop + Create + Insert."
                .into(),
        );
    }
    let mode = match (request.mode, write_mode) {
        (NativeSqlFileMode::Structure, WriteMode::Insert) => TransferMode::Structure,
        (NativeSqlFileMode::Structure, _) => {
            return Err("Choose Insert for a structure-only transfer.".into());
        }
        (NativeSqlFileMode::Data, WriteMode::DropCreateInsert)
        | (NativeSqlFileMode::StructureAndData, _) => TransferMode::StructureAndData,
        (NativeSqlFileMode::Data, _) => TransferMode::Data,
    };
    let options = TransferOptions {
        batch_size: request.batch_size,
        stop_on_error: request.stop_on_error,
        use_target_default_collation: request.use_target_default_collation,
        // This enables rendering the requested operations. The execution token
        // separately requires an explicit confirmation for destructive modes.
        confirmed_destructive: write_mode.is_destructive(),
    };
    options.validate().map_err(|err| err.to_string())?;
    let source_catalog = sides.source.catalog(&handles.source, &source).await?;
    let target_catalog = sides.target.catalog(&handles.target, &target).await?;
    let mut schemas = HashMap::new();
    let mut targets = HashMap::new();
    let mut names = HashSet::new();
    let mut mappings = Vec::new();
    let key = |name: &str| {
        if target_adapter.object_names_are_case_sensitive() {
            name.to_owned()
        } else {
            name.to_ascii_lowercase()
        }
    };
    for selected in &request.tables {
        if !source_catalog.iter().any(|table| {
            table.name == selected.source_table && matches!(table.table_type, TableType::Table)
        }) || schemas.contains_key(&selected.source_table)
        {
            return Err("Review the selected source tables against the current catalog.".into());
        }
        let name = &selected.target_table;
        if name.trim().is_empty() || name.chars().any(char::is_control) || !names.insert(key(name))
        {
            return Err("Enter a distinct target name for each selected table.".into());
        }
        if selected.create_new {
            if mode == TransferMode::Data || write_mode == WriteMode::TruncateInsert {
                return Err("Creating a target table requires a structure transfer.".into());
            }
            if target_catalog
                .iter()
                .any(|table| key(&table.name) == key(name))
            {
                return Err(
                    "A selected new target already exists. Review the mapping again.".into(),
                );
            }
        } else {
            if mode == TransferMode::Structure {
                return Err("Structure-only transfer requires creating a new target table.".into());
            }
            if !target_catalog
                .iter()
                .any(|table| table.name == *name && matches!(table.table_type, TableType::Table))
            {
                return Err("A selected target table no longer exists.".into());
            }
            let schema = sides.target.schema(&handles.target, &target, name).await?;
            if matches!(&sides.target, Side::Server(_))
                && schema.table_options.supports_consistent_snapshot != Some(true)
            {
                return Err("The selected target table is not proven transactional.".into());
            }
            targets.insert(name.clone(), schema);
        }
        let schema = sides
            .source
            .schema(&handles.source, &source, &selected.source_table)
            .await?;
        let mut mapping = TableMapping::auto(&selected.source_table);
        mapping.target_table.clone_from(name);
        mapping.create_new = selected.create_new;
        if let Some(columns) = &selected.columns {
            let mut seen_source = HashSet::new();
            let mut seen_target = HashSet::new();
            if columns.is_empty()
                || columns.iter().any(|(from, to)| {
                    !seen_source.insert(from)
                        || !seen_target.insert(key(to))
                        || !schema.columns.iter().any(|column| &column.name == from)
                        || to.trim().is_empty()
                        || to.chars().any(char::is_control)
                        || (write_mode != WriteMode::DropCreateInsert
                            && targets.get(name).is_some_and(|target| {
                                !target.columns.iter().any(|column| &column.name == to)
                            }))
                })
            {
                return Err("Review the column mappings against the selected tables.".into());
            }
            mapping.column_mappings = columns
                .iter()
                .map(|(from, to)| ColumnMapping {
                    source_column: from.clone(),
                    target_column: to.clone(),
                    skip: false,
                    target_native_type: None,
                })
                .collect();
        } else if write_mode == WriteMode::DropCreateInsert {
            mapping.column_mappings = schema
                .columns
                .iter()
                .map(|column| ColumnMapping {
                    source_column: column.name.clone(),
                    target_column: column.name.clone(),
                    skip: false,
                    target_native_type: None,
                })
                .collect();
        }
        if !selected.target_type_overrides.is_empty()
            && !selected.create_new
            && write_mode != WriteMode::DropCreateInsert
        {
            return Err("Target type overrides require creating the target table.".into());
        }
        for override_ in &selected.target_type_overrides {
            let binding = mapping
                .column_mappings
                .iter_mut()
                .find(|binding| binding.source_column == override_.source_column)
                .ok_or("Target type overrides must name an active column mapping.")?;
            if binding.target_native_type.is_some() {
                return Err("A column may only have one target data type.".into());
            }
            let native = datazen_driver_api::transfer_column_type::canonical_transfer_column_type(
                &override_.native_type,
            )?;
            binding.target_native_type = Some(native);
        }
        live_transfer_scope::apply(&mut mapping, &selected.source_selection)?;
        live_transfer_scope::validate(&mapping, &schema, src)?;
        schemas.insert(selected.source_table.clone(), schema);
        mappings.push(mapping);
    }
    structure::enrich_source_types(
        source_adapter.as_ref(),
        src,
        &handles.source,
        &source,
        &mut schemas,
    )
    .await
    .map_err(|_| "Could not verify the source column types.")?;
    let target_types = adapters
        .get_source(&target_engine)
        .ok_or("The target type adapter is unavailable.")?;
    structure::enrich_source_types(
        target_types.as_ref(),
        tgt,
        &handles.target,
        &target,
        &mut targets,
    )
    .await
    .map_err(|_| "Could not verify the target column types.")?;
    let schema_fingerprint = fingerprint_schemas(mappings.iter().flat_map(|mapping| {
        [
            (
                format!("source:{}", mapping.source_table),
                schemas.get(&mapping.source_table).cloned(),
            ),
            (
                format!("target:{}", mapping.target_table),
                targets.get(&mapping.target_table).cloned(),
            ),
        ]
    }))
    .map_err(|_| "Could not verify the reviewed table structures.")?;
    let job = TransferJob {
        source,
        target: Some(target),
        sql_file_target: None,
        mode,
        write_mode,
        tables: mappings,
        options,
    };
    let target = job
        .database_target()
        .map_err(|_| "Choose the target database.")?;
    let mut inspected = inspect_tables(
        &source_catalog,
        &target_catalog,
        &job.tables,
        &schemas,
        &targets,
        mode,
        &HashMap::new(),
    );
    structure::enrich_create_new_target_types(
        &mut inspected,
        &schemas,
        source_adapter.as_ref(),
        target_adapter.as_ref(),
    );
    let mut character_metadata = BTreeMap::new();
    for entry in &mut inspected {
        if !entry.enabled || entry.create_new || write_mode == WriteMode::DropCreateInsert {
            continue;
        }
        let metadata = load_target_character_metadata(
            target_adapter.as_ref(),
            tgt,
            &handles.target,
            target,
            &entry.target_table,
        )
        .await
        .map_err(|_| "Could not verify target character metadata.")?;
        for (name, (charset, collation)) in &metadata {
            if let Some(column) = entry.target_column_types.get_mut(name) {
                column.character_set.clone_from(charset);
                column.collation.clone_from(collation);
            }
        }
        character_metadata.insert(
            entry.target_table.clone(),
            metadata.into_iter().collect::<BTreeMap<_, _>>(),
        );
        if source_engine == "mysql" && target_engine == "postgresql" {
            let columns: Vec<_> = entry
                .column_mappings
                .iter()
                .filter(|column| !column.skip)
                .map(|column| (column.source_column.clone(), column.target_column.clone()))
                .collect();
            live_sql_transfer::validate_reverse_columns(
                schemas
                    .get(&entry.source_table)
                    .ok_or("The source schema is missing.")?,
                targets
                    .get(&entry.target_table)
                    .ok_or("The target schema is missing.")?,
                source_adapter.as_ref(),
                target_types.as_ref(),
                &columns,
            )?;
        }
    }
    let mut preview = build_preview(
        &job,
        &inspected,
        &pairing,
        &schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: source_adapter.as_ref(),
            tgt_adapter: target_adapter.as_ref(),
        }),
    )
    .map_err(|_| "The selected columns and transfer options are incompatible.")?;
    if !preview.can_execute {
        return Err(preview
            .block_reason
            .unwrap_or_else(|| "The transfer plan cannot execute.".into()));
    }
    if mode != TransferMode::Data {
        let creating: Vec<_> = inspected
            .iter()
            .filter(|entry| entry.create_new || write_mode == WriteMode::DropCreateInsert)
            .cloned()
            .collect();
        structure::validate_source_structure_metadata(
            source_adapter.as_ref(),
            src,
            &handles.source,
            &job.source,
            &schemas,
            &creating,
        )
        .await
        .map_err(|_| "The source contains structure the target cannot reproduce.")?;
        preview.ddl = build_database_structure_plan(
            source_adapter.as_ref(),
            target_adapter.as_ref(),
            &job,
            &inspected,
            &schemas,
        )
        .map_err(|_| "The target cannot reproduce the reviewed source structure.")?;
        if write_mode == WriteMode::DropCreateInsert {
            preview.ddl.retain(|statement| {
                statement.kind != DdlPreviewKind::DropTable
                    || targets.contains_key(&statement.target_table)
            });
            structure::validate_drop_create_target_dependencies(
                tgt,
                &handles.target,
                target,
                &preview.ddl,
            )
            .await
            .map_err(|_| {
                "Could not verify that the selected target tables can be safely replaced."
            })?;
            for plan in &mut preview.write_plans {
                plan.preamble.clear();
            }
        }
    }
    let selected: Vec<_> = job
        .tables
        .iter()
        .map(|mapping| mapping.source_table.clone())
        .collect();
    let dependencies =
        capture_target_fk_dependencies(&preview.write_plans, &targets, &target_catalog, target);
    let order = order_selected_tables(&selected, &dependencies, write_mode)
        .map_err(|_| "The selected target tables have an unsupported foreign-key dependency.")?;
    reorder_inspected_tables(&mut inspected, &order);
    reorder_preview_write_plans(&mut preview, &dependencies);
    // Keep a digest of the generated plan before applying any editor changes.
    // The window can then distinguish a DDL edit from catalog or scope drift.
    let generated_scope = live_transfer::fingerprint(&(
        &schema_fingerprint,
        &character_metadata,
        &job.tables,
        &job.options,
        &preview,
    ))?;
    for selected in &request.tables {
        let Some(edited) = selected.ddl_override.as_deref() else {
            continue;
        };
        let statement = preview
            .ddl
            .iter_mut()
            .find(|item| {
                item.kind == DdlPreviewKind::Table && item.source_table == selected.source_table
            })
            .ok_or("DDL edits require creating the selected target table.")?;
        let relation =
            structure::target_relation_ref(&job, &statement.target_table, target_adapter.as_ref());
        statement.ddl = datazen_driver_api::transfer_create_ddl::reviewed_transfer_create_ddl(
            &tgt.sync_family(),
            &relation,
            &statement.ddl,
            edited,
        )
        .map_err(|message| format!("{}: {message}", statement.source_table))?;
    }
    let fingerprint = live_transfer::fingerprint(&(
        schema_fingerprint,
        character_metadata,
        &job.tables,
        &job.options,
        &preview,
    ))?;
    let direct = is_same_family(&pairing);
    let local_transactional_targets = job.tables.iter().all(|mapping| {
        targets
            .get(&mapping.target_table)
            .is_some_and(|schema| schema.table_options.supports_consistent_snapshot == Some(true))
    });
    Ok(Prepared {
        job,
        inspected,
        schemas,
        target_schemas: targets,
        source_adapter,
        target_adapter,
        preview,
        fingerprint,
        generated_scope,
        direct,
        local_transactional_targets,
    })
}
