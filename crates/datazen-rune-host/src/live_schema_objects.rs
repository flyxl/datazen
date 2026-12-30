//! Scoped object discovery and deployment through the schema-diff use cases.
use super::{live_sql_transfer, live_transfer, schema_deploy};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::HistoryService;
use datazen::migration::data_transfer::transfer::adapter_registry::SyncAdapterRegistry;
use datazen::migration::schema_diff::{
    api::{
        list_schema_objects, prepare_unified_plan, schema_catalog_database,
        verify_reopened_reviewed_plan, ComparisonSyncAdapters, PlanSyncAdapters,
        PrepareUnifiedPlanRequest, SchemaDiffAdapterHost, SchemaDiffApiError, SchemaDiffEndpoint,
    },
    deploy::{
        execute_schema_diff_deploy_with_verification, plan_has_destructive,
        DESTRUCTIVE_CONFIRM_TOKEN,
    },
    reviewed::{identity, InMemoryReviewedPlanRepository, ReviewedPlan, ReviewedPlanRepository},
    DeployOptions,
};
use datazen::shared::scope::OrganizationScope;
use datazen_driver_api::{
    ConnectionConfig, DatabaseObject, DdlAtomicity, LegacySchemaMigration, ObjectKind,
    SchemaMigration, SqlTarget, TableType,
};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::native_schema_deploy::{
    DeployResult, ObjectCatalog, ReviewedPlan as VisiblePlan, SchemaEndpoint, SchemaEndpoints,
    SchemaObject, UnifiedDeployRequest, UnifiedPlanRequest,
};
use std::sync::{Arc, Mutex};

const STALE: &str = "The reviewed schema changed. Compare again and review a new plan.";
const OPEN: &str = "Could not open the selected schema scope.";
const READ_ONLY: &str = "The target connection is read-only.";
const KINDS: [ObjectKind; 6] = [
    ObjectKind::View,
    ObjectKind::Type,
    ObjectKind::Sequence,
    ObjectKind::Function,
    ObjectKind::Procedure,
    ObjectKind::Trigger,
];

pub(super) type ReviewSlot = Arc<Mutex<Option<Prepared>>>;

pub(super) struct Prepared {
    request: UnifiedPlanRequest,
    visible: VisiblePlan,
    reviewed: ReviewedPlan,
    transactional: bool,
}

impl Prepared {
    pub(super) fn admits(&self, request: &UnifiedDeployRequest) -> bool {
        self.request == request.plan
            && self.visible.token == request.token
            && !self.reviewed.is_expired()
            && !self.visible.statements.is_empty()
            && self.visible.requirements.is_empty()
            && ((self.transactional && request.use_transaction)
                || !self
                    .visible
                    .statements
                    .iter()
                    .any(|s| s.requires_transaction))
            && (!request.require_rollback
                || (request.use_transaction && self.visible.rollback_complete))
            && (!plan_has_destructive(&self.reviewed.plan)
                || (self.request.allow_destructive
                    && request.confirmation == DESTRUCTIVE_CONFIRM_TOKEN))
    }
}

struct Adapters(SyncAdapterRegistry);

impl SchemaDiffAdapterHost for Adapters {
    fn resolve_plan_pair(&self, source: &str, target: &str) -> Result<PlanSyncAdapters, String> {
        let (source, target) = (source.to_owned(), target.to_owned());
        self.0.ensure_pair(&source, &target)?;
        Ok(PlanSyncAdapters {
            source: self
                .0
                .get_source(&source)
                .ok_or("The source adapter is unavailable.")?,
            target: self
                .0
                .get_target(&target)
                .ok_or("The target adapter is unavailable.")?,
        })
    }

    fn comparison_adapters(&self, source: &str, target: &str) -> Option<ComparisonSyncAdapters> {
        let (source, target) = (source.to_owned(), target.to_owned());
        self.0.ensure_pair(&source, &target).ok()?;
        Some(ComparisonSyncAdapters {
            source_of_source: self.0.get_source(&source)?,
            source_of_target: self.0.get_source(&target)?,
            target_of_source: self.0.get_target(&source)?,
            target_of_target: self.0.get_target(&target)?,
        })
    }
}

async fn config(
    service: &ConnectionService,
    endpoint: &SchemaEndpoint,
) -> Result<ConnectionConfig, String> {
    if endpoint.explicit_scope && endpoint.sql_scope.is_none() {
        return Err(STALE.into());
    }
    match &endpoint.sql_scope {
        Some(scope) => {
            let mut config =
                crate::live::transfer_support::read_profile(service, &endpoint.connection_id)
                    .await?;
            let current = if endpoint.explicit_scope {
                live_sql_transfer::scope_for_selection(&config, scope)?
            } else {
                live_sql_transfer::scope(&config)?
            };
            if &current != scope {
                return Err(STALE.into());
            }
            config.database = Some(current.database);
            config.schema = current.schema;
            Ok(config)
        }
        None => {
            let mut config = live_transfer::profile(service, &endpoint.connection_id).await?;
            local_db::validate_named_file(&config, &endpoint.identity)?;
            if config
                .schema
                .as_deref()
                .is_some_and(|s| !matches!(s, "" | local_db::CATALOG))
            {
                return Err(local_db::WRONG_CATALOG.into());
            }
            config.schema = None;
            Ok(config)
        }
    }
}

fn database(config: &ConnectionConfig) -> &str {
    schema_catalog_database(&config.database_type, config.database.as_deref())
}

async fn open(
    registry: &DriverRegistry,
    endpoint: &SchemaEndpoint,
    config: ConnectionConfig,
    read_only: bool,
) -> Result<SchemaDiffEndpoint, String> {
    if !read_only && config.read_only {
        return Err(READ_ONLY.into());
    }
    let driver = registry.get(&config.database_type).await.ok_or(OPEN)?;
    let mut open_config = config.clone();
    open_config.read_only = read_only;
    let handle = driver.connect(&open_config).await.map_err(|_| OPEN)?;
    let live_identity = driver
        .physical_database_identity(&handle, database(&config))
        .await;
    if !matches!(live_identity, Ok(Some(value)) if value == endpoint.identity) {
        let _ = driver.disconnect(handle).await;
        return Err(STALE.into());
    }
    Ok(SchemaDiffEndpoint {
        driver,
        handle,
        config,
    })
}

async fn with_pair<T>(
    service: &ConnectionService,
    registry: &DriverRegistry,
    endpoints: &SchemaEndpoints,
    target_read_only: bool,
    run: impl AsyncFnOnce(&SchemaDiffEndpoint, &SchemaDiffEndpoint) -> Result<T, String>,
) -> Result<T, String> {
    let source_config = config(service, &endpoints.source).await?;
    let target_config = config(service, &endpoints.target).await?;
    if source_config.database_type != target_config.database_type {
        return Err("Choose connections with the same database dialect for schema objects.".into());
    }
    if endpoints.source.identity == endpoints.target.identity
        && source_config.schema == target_config.schema
    {
        return Err("Select two different database scopes.".into());
    }
    let source = open(registry, &endpoints.source, source_config, true).await?;
    let result = async {
        let target = open(registry, &endpoints.target, target_config, target_read_only).await?;
        let result = run(&source, &target).await;
        let _ = target.driver.disconnect(target.handle).await;
        result
    }
    .await;
    let _ = source.driver.disconnect(source.handle).await;
    result
}

fn scoped(object: &DatabaseObject, endpoint: &SchemaDiffEndpoint) -> bool {
    let namespace = endpoint
        .config
        .schema
        .as_deref()
        .unwrap_or_else(|| database(&endpoint.config));
    let in_scope = |value: &str| value == namespace;
    object.schema.as_deref().is_none_or(in_scope)
        && (object.kind != "trigger" || object.target_schema.as_deref().is_none_or(in_scope))
}

async fn catalog(endpoint: &SchemaDiffEndpoint) -> ObjectCatalog {
    let mut result = ObjectCatalog::default();
    for kind in KINDS {
        match list_schema_objects(endpoint.driver.as_ref(), &endpoint.handle, kind).await {
            Ok(objects) => result.objects.extend(
                objects
                    .into_iter()
                    .filter(|object| scoped(object, endpoint))
                    .map(|object| SchemaObject {
                        kind: kind.as_str().into(),
                        schema: object.schema,
                        name: object.name,
                        signature: object.signature,
                        target_schema: object.target_schema,
                        target_name: object.target_name,
                    }),
            ),
            Err(_) => result.errors.push((
                kind.as_str().into(),
                "Could not read this object catalog.".into(),
            )),
        }
    }
    result
}

pub(super) async fn read(
    service: &ConnectionService,
    registry: &DriverRegistry,
    endpoints: SchemaEndpoints,
) -> Result<(ObjectCatalog, ObjectCatalog), String> {
    with_pair(
        service,
        registry,
        &endpoints,
        true,
        async |source, target| Ok(tokio::join!(catalog(source), catalog(target))),
    )
    .await
}

async fn selected_objects(
    endpoint: &SchemaDiffEndpoint,
    selected: &[SchemaObject],
) -> Result<Vec<DatabaseObject>, String> {
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let current = catalog(endpoint).await;
    selected
        .iter()
        .map(|object| {
            if !current.objects.contains(object) {
                return Err(STALE.into());
            }
            Ok(DatabaseObject {
                kind: object.kind.clone(),
                schema: object.schema.clone(),
                name: object.name.clone(),
                signature: object.signature.clone(),
                target_schema: object.target_schema.clone(),
                target_name: object.target_name.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Copy)]
enum TableExpectation {
    Present,
    AbsentTable,
    AbsentRelation,
}

async fn verify_tables<'a>(
    endpoint: &SchemaDiffEndpoint,
    selected: impl Iterator<Item = (&'a String, TableExpectation)>,
) -> Result<(), String> {
    let names: Vec<_> = selected.collect();
    if names.is_empty() {
        return Ok(());
    }
    // The shared planner interprets dots as namespace separators and trims
    // names. Reject a literal identifier whose target would be reinterpreted.
    if names
        .iter()
        .any(|(name, _)| name.contains('.') || name.trim() != name.as_str())
    {
        return Err(
            "Could not preserve the exact table name in the selected database scope.".into(),
        );
    }
    let catalog = endpoint
        .driver
        .get_tables(
            &endpoint.handle,
            database(&endpoint.config),
            endpoint.config.schema.as_deref(),
        )
        .await
        .map_err(|_| STALE)?;
    if names.iter().all(|(name, expected)| {
        let mut matching = catalog.iter().filter(|table| {
            table.name == name.as_str()
                && endpoint
                    .config
                    .schema
                    .as_ref()
                    .is_none_or(|schema| table.schema.as_ref() == Some(schema))
        });
        let is_table =
            |table: &datazen_driver_api::TableInfo| matches!(table.table_type, TableType::Table);
        match expected {
            TableExpectation::Present => matching.any(is_table),
            TableExpectation::AbsentTable => !matching.any(is_table),
            TableExpectation::AbsentRelation => matching.next().is_none(),
        }
    }) {
        Ok(())
    } else {
        Err(STALE.into())
    }
}

pub(super) async fn compare_table(
    service: &ConnectionService,
    registry: &DriverRegistry,
    endpoints: SchemaEndpoints,
    source_table: String,
    target_table: String,
    target_exists: bool,
) -> Result<datazen_ui_api::native_transfer::NativeSchemaDiff, String> {
    with_pair(
        service,
        registry,
        &endpoints,
        true,
        async |source, target| {
            let (source_schema, target_schema) = tokio::try_join!(
                read_table(source, &source_table, true),
                read_table(target, &target_table, target_exists),
            )?;
            Ok(live_transfer::schema_diff(
                target.driver.as_ref(),
                source_schema,
                target_schema,
            ))
        },
    )
    .await
}

async fn read_table(
    endpoint: &SchemaDiffEndpoint,
    table: &String,
    exists: bool,
) -> Result<datazen_driver_api::TableSchema, String> {
    let expected = if exists {
        TableExpectation::Present
    } else {
        TableExpectation::AbsentRelation
    };
    verify_tables(endpoint, std::iter::once((table, expected))).await?;
    if !exists {
        return Ok(datazen_driver_api::TableSchema {
            table_name: table.to_owned(),
            columns: Vec::new(),
            primary_keys: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            check_constraints: Vec::new(),
            table_options: Default::default(),
        });
    }
    endpoint
        .driver
        .get_table_schema(
            &endpoint.handle,
            table,
            database(&endpoint.config),
            endpoint.config.schema.as_deref(),
        )
        .await
        .map_err(|_| "Could not read the selected table structure.".into())
}

fn plan_error(error: SchemaDiffApiError) -> String {
    match error {
        SchemaDiffApiError::Validation(message) => message,
        _ => "Could not verify the selected objects and their dependencies.".into(),
    }
}

pub(super) async fn prepare(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: UnifiedPlanRequest,
    slot: ReviewSlot,
) -> Result<VisiblePlan, String> {
    let (reviewed, transactional) = with_pair(
        service,
        registry,
        &request.endpoints,
        true,
        async |source, target| {
            let (source_objects, target_objects) = tokio::try_join!(
                selected_objects(source, &request.source_objects),
                selected_objects(target, &request.target_objects),
            )?;
            let source_tables = request
                .table_pairs
                .iter()
                .map(|(name, _)| (name, TableExpectation::Present))
                .chain(
                    request
                        .target_only_tables
                        .iter()
                        .map(|name| (name, TableExpectation::AbsentTable)),
                );
            let target_tables = request
                .table_pairs
                .iter()
                .map(|(_, name)| {
                    let expectation = if request.missing_target_tables.contains(name) {
                        TableExpectation::AbsentRelation
                    } else {
                        TableExpectation::Present
                    };
                    (name, expectation)
                })
                .chain(
                    request
                        .target_only_tables
                        .iter()
                        .map(|name| (name, TableExpectation::Present)),
                );
            tokio::try_join!(
                verify_tables(source, source_tables),
                verify_tables(target, target_tables)
            )?;
            let repository = InMemoryReviewedPlanRepository::new();
            let scope = OrganizationScope::from_context(crate::host_request_context());
            let (table_names, target_table_names) = request.table_pairs.iter().cloned().unzip();
            let adapters = Adapters(SyncAdapterRegistry::new());
            let plan = prepare_unified_plan(PrepareUnifiedPlanRequest {
                source,
                target,
                source_session_id: &source.handle.pool_id,
                target_session_id: &target.handle.pool_id,
                table_names,
                target_table_names,
                target_only_table_names: request.target_only_tables.clone(),
                source_objects,
                target_objects,
                source_schema: source.config.schema.as_deref(),
                target_schema: target.config.schema.as_deref(),
                allow_destructive: request.allow_destructive,
                include_indexes: Some(request.include_indexes),
                type_overrides: None,
                repository: &repository,
                scope: &scope,
                adapters: &adapters,
            })
            .await
            .map_err(plan_error)?;
            let id = plan
                .plan_id
                .as_deref()
                .ok_or("The reviewed plan is unavailable.")?;
            let reviewed = repository
                .get(&scope, id)
                .await
                .ok()
                .flatten()
                .ok_or("The reviewed plan is unavailable.")?;
            let transactional = LegacySchemaMigration::new(target.driver.as_ref()).ddl_atomicity()
                == DdlAtomicity::Transactional;
            Ok((reviewed, transactional))
        },
    )
    .await?;
    let mut visible = schema_deploy::public_plan(&reviewed.plan, transactional);
    if !transactional {
        visible
            .warnings
            .push("The target database applies DDL without an atomic rollback.".into());
    }
    *slot
        .lock()
        .map_err(|_| "Could not retain the reviewed plan.")? = Some(Prepared {
        request,
        visible: visible.clone(),
        reviewed,
        transactional,
    });
    Ok(visible)
}

async fn verify(
    service: &ConnectionService,
    request: &UnifiedPlanRequest,
    source: &SchemaDiffEndpoint,
    target: &SchemaDiffEndpoint,
    reviewed: &ReviewedPlan,
) -> Result<(), String> {
    let (current_source, current_target) = tokio::try_join!(
        config(service, &request.endpoints.source),
        config(service, &request.endpoints.target),
    )?;
    if current_target.read_only {
        return Err(READ_ONLY.into());
    }
    if identity(&current_source) != identity(&source.config)
        || identity(&current_target) != identity(&target.config)
    {
        return Err(STALE.into());
    }
    let source_tables = request
        .target_only_tables
        .iter()
        .map(|name| (name, TableExpectation::AbsentTable));
    tokio::try_join!(verify_tables(source, source_tables), async {
        verify_reopened_reviewed_plan(source, target, reviewed)
            .await
            .map_err(|_| STALE.to_owned())
    },)?;
    Ok(())
}

pub(super) async fn deploy(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    request: UnifiedDeployRequest,
    prepared: Prepared,
) -> Result<DeployResult, String> {
    if !prepared.admits(&request) {
        return Err("Review a new deployment plan.".into());
    }
    let started = chrono::Utc::now();
    let endpoints = &prepared.request.endpoints;
    let reviewed = &prepared.reviewed;
    let result = async {
        with_pair(
            service,
            registry,
            endpoints,
            true,
            async |source, target| {
                verify(service, &prepared.request, source, target, reviewed).await
            },
        )
        .await?;
        with_pair(
            service,
            registry,
            endpoints,
            false,
            async |source, target| {
                let kernel = execute_schema_diff_deploy_with_verification(
                    target.driver.as_ref(),
                    &target.handle,
                    &reviewed.plan,
                    DeployOptions {
                        use_transaction: request.use_transaction,
                        ..DeployOptions::default()
                    },
                    None,
                    SqlTarget::new(
                        Some(database(&target.config)),
                        target.config.schema.as_deref(),
                    ),
                    async || verify(service, &prepared.request, source, target, reviewed).await,
                )
                .await;
                Ok(schema_deploy::deployment_result(kernel, STALE, READ_ONLY))
            },
        )
        .await
    }
    .await;
    schema_deploy::save_history(
        history,
        &endpoints.source.connection_id,
        &endpoints.target.connection_id,
        u64::try_from(
            prepared.request.table_pairs.len()
                + prepared.request.target_only_tables.len()
                + prepared.request.source_objects.len()
                + prepared.request.target_objects.len(),
        )
        .unwrap_or(u64::MAX),
        started,
        &result,
    )
    .await;
    result
}

fn local_table_name(endpoint: &SchemaDiffEndpoint, name: &str) -> String {
    endpoint
        .config
        .schema
        .as_deref()
        .and_then(|schema| name.strip_prefix(schema))
        .and_then(|suffix| suffix.strip_prefix('.'))
        .unwrap_or(name)
        .to_owned()
}

pub(super) async fn save_config(
    service: &ConnectionService,
    registry: &DriverRegistry,
    endpoints: SchemaEndpoints,
    config: datazen_ui_api::native_schema_config::Config,
    mut destination: std::path::PathBuf,
) -> Result<(), String> {
    for (endpoint, database, schema) in [
        (
            &endpoints.source,
            &config.source_database,
            &config.source_schema,
        ),
        (
            &endpoints.target,
            &config.target_database,
            &config.target_schema,
        ),
    ] {
        let selected = endpoint
            .sql_scope
            .as_ref()
            .filter(|_| endpoint.explicit_scope);
        if database.as_deref() != selected.map(|scope| scope.database.as_str())
            || schema.as_deref() != selected.and_then(|scope| scope.schema.as_deref())
        {
            return Err(STALE.into());
        }
    }
    with_pair(
        service,
        registry,
        &endpoints,
        true,
        async |source, target| {
            let source_tables: Vec<_> = config
                .tables
                .iter()
                .map(|name| local_table_name(source, name))
                .collect();
            let target_only_tables: Vec<_> = config
                .target_only_tables
                .iter()
                .map(|name| local_table_name(target, name))
                .collect();
            tokio::try_join!(
                selected_objects(source, &config.source_objects),
                selected_objects(target, &config.target_objects),
                verify_tables(
                    source,
                    source_tables
                        .iter()
                        .map(|name| (name, TableExpectation::Present))
                        .chain(
                            target_only_tables
                                .iter()
                                .map(|name| (name, TableExpectation::AbsentTable))
                        )
                ),
                verify_tables(
                    target,
                    target_only_tables
                        .iter()
                        .map(|name| (name, TableExpectation::Present))
                ),
            )?;
            Ok(())
        },
    )
    .await?;
    match destination.extension().and_then(|value| value.to_str()) {
        None if destination.extension().is_none() => {
            destination.set_extension("json");
        }
        Some(extension) if extension.eq_ignore_ascii_case("json") => {}
        _ => return Err("Choose a JSON file for the Schema Compare configuration.".into()),
    }
    let bytes = serde_json::to_vec_pretty(&config)
        .map_err(|_| "Could not encode the Schema Compare configuration.".to_owned())?;
    if bytes.len() > datazen_ui_api::native_schema_config::MAX_BYTES {
        return Err("The Schema Compare configuration is too large to save.".into());
    }
    crate::jobs::save_new_bytes(&destination, &bytes)
        .map_err(|_| "Could not save the Schema Compare configuration.".into())
}
