//! Unified table/object planning, scoped observations and frozen review evidence.
use super::super::{
    object_identity::SchemaObjectDependencySnapshot,
    object_selection::{
        catalog_entry_snapshot, object_identity, resolve_object_selectors,
        table_identity_for_target, unique_object_selectors,
    },
    reviewed::{ReviewedPlanRepository, ReviewedSourceSnapshot},
    types::{normalize_dialect, uses_schema_scope, ColumnTypeOverride, SchemaDiffPlan},
    unified::build_unified_schema_diff_plan_with_source_scope,
};
use super::object_catalog::read_selected_object_catalog;
use super::{
    ensure_distinct_schema_scope, fetch_object_dependency_snapshot, fetch_object_snapshot,
    fetch_target_table_dependency_catalog, fetch_target_table_schema, prepare_table_plan,
    read_mysql_view_scope_context, read_target_object_catalog, read_target_table_identities,
    resolve_profile_table, schema_catalog_database, schema_catalog_scope, PrepareTablePlanRequest,
    SchemaDiffAdapterHost, SchemaDiffApiError, SchemaDiffEndpoint,
};
use crate::shared::scope::OrganizationScope;
use datazen_driver_api::{
    CatalogReader, DatabaseObject, LegacyCatalogReader, ObjectKind, SchemaMigration as _,
};
use std::collections::{BTreeSet, HashMap};

/// 统一（表 + 对象）计划准备请求。
pub struct PrepareUnifiedPlanRequest<'a> {
    pub source: &'a SchemaDiffEndpoint,
    pub target: &'a SchemaDiffEndpoint,
    pub source_session_id: &'a str,
    pub target_session_id: &'a str,
    pub table_names: Vec<String>,
    pub target_table_names: Vec<String>,
    pub target_only_table_names: Vec<String>,
    pub source_objects: Vec<DatabaseObject>,
    pub target_objects: Vec<DatabaseObject>,
    pub source_schema: Option<&'a str>,
    pub target_schema: Option<&'a str>,
    pub allow_destructive: bool,
    pub include_indexes: Option<bool>,
    pub type_overrides: Option<Vec<ColumnTypeOverride>>,
    pub repository: &'a dyn ReviewedPlanRepository,
    pub scope: &'a OrganizationScope,
    pub adapters: &'a dyn SchemaDiffAdapterHost,
}

pub async fn prepare_unified_plan(
    request: PrepareUnifiedPlanRequest<'_>,
) -> Result<SchemaDiffPlan, SchemaDiffApiError> {
    let PrepareUnifiedPlanRequest {
        source,
        target,
        source_session_id,
        target_session_id,
        table_names,
        target_table_names,
        target_only_table_names,
        source_objects,
        target_objects,
        source_schema,
        target_schema,
        allow_destructive,
        include_indexes,
        type_overrides,
        repository,
        scope,
        adapters,
    } = request;
    super::super::plan_request::validate_plan_selection(
        &table_names,
        &target_table_names,
        &target_only_table_names,
        &source_objects,
        &target_objects,
    )
    .map_err(|error| SchemaDiffApiError::Validation(error.to_string()))?;

    let src_config = &source.config;
    let tgt_config = &target.config;
    if normalize_dialect(&src_config.database_type) != normalize_dialect(&tgt_config.database_type)
        && source_objects.is_empty()
        && target_objects.is_empty()
    {
        // 跨方言且未选对象：回退表级计划（类型映射需要适配器对）。
        return prepare_table_plan(PrepareTablePlanRequest {
            source,
            target,
            source_session_id,
            target_session_id,
            table_names,
            target_table_names,
            target_only_table_names,
            allow_destructive,
            include_indexes,
            type_overrides,
            source_schema,
            target_schema,
            repository,
            scope,
            adapters,
        })
        .await;
    }

    if tgt_config.read_only {
        return Err(SchemaDiffApiError::Validation(
            "Target connection is read-only".into(),
        ));
    }
    let source_schema_scope = source_schema.or(src_config.schema.as_deref());
    let target_schema_scope = target_schema.or(tgt_config.schema.as_deref());
    if super::super::reviewed::same_endpoint(src_config, tgt_config)
        && source_schema_scope.map(str::trim) == target_schema_scope.map(str::trim)
    {
        return Err(SchemaDiffApiError::Validation(
            "Source and target must identify different database scopes".into(),
        ));
    }

    let source_driver = source.driver.as_ref();
    let source_handle = &source.handle;
    let target_driver = target.driver.as_ref();
    let target_handle = &target.handle;
    // 表结构读取走窄契约，而不是整块驱动。
    let source_catalog_reader = LegacyCatalogReader::new(source_driver);
    let target_catalog_reader = LegacyCatalogReader::new(target_driver);
    let target_dependency_schema_scope = if uses_schema_scope(&tgt_config.database_type) {
        target_schema_scope.or(target_driver.default_schema())
    } else {
        None
    };
    ensure_distinct_schema_scope(
        source_driver,
        source_handle,
        src_config,
        target_driver,
        target_handle,
        tgt_config,
        source_schema_scope,
        target_schema_scope,
    )
    .await?;

    let source_selectors = unique_object_selectors(&source_objects, "source")
        .map_err(|error| SchemaDiffApiError::Validation(error.to_string()))?;
    let target_selectors = unique_object_selectors(&target_objects, "target")
        .map_err(|error| SchemaDiffApiError::Validation(error.to_string()))?;
    let source_catalog =
        read_selected_object_catalog(source_driver, source_handle, &source_selectors).await?;
    let mut target_catalog_complete = true;
    let (target_object_list, target_object_catalog) = read_target_object_catalog(
        target_driver,
        target_handle,
        schema_catalog_database(&tgt_config.database_type, tgt_config.database.as_deref()),
        &tgt_config.database_type,
        target_dependency_schema_scope,
        &mut target_catalog_complete,
    )
    .await;
    let selected_source = resolve_object_selectors(&source_selectors, &source_catalog, "source")
        .map_err(|error| SchemaDiffApiError::Validation(error.to_string()))?;
    let selected_target =
        resolve_object_selectors(&target_selectors, &target_object_list, "target")
            .map_err(|error| SchemaDiffApiError::Validation(error.to_string()))?;
    let target_mysql_view_scope_context = if normalize_dialect(&src_config.database_type) == "mysql"
        && normalize_dialect(&tgt_config.database_type) == "mysql"
        && (selected_source
            .iter()
            .any(|object| ObjectKind::parse(&object.kind) == Some(ObjectKind::View))
            || selected_target
                .iter()
                .any(|object| ObjectKind::parse(&object.kind) == Some(ObjectKind::View)))
    {
        read_mysql_view_scope_context(target_driver, target_handle).await
    } else {
        None
    };

    let mut source_snapshots = Vec::with_capacity(selected_source.len());
    for object in &selected_source {
        source_snapshots.push(fetch_object_snapshot(source_driver, source_handle, object).await?);
    }
    let mut target_snapshots = Vec::with_capacity(selected_target.len());
    for object in &selected_target {
        target_snapshots.push(fetch_object_snapshot(target_driver, target_handle, object).await?);
    }

    let mut table_pairs = Vec::new();
    let mut source_table_snapshots = Vec::new();
    let mut source_table_dependency_catalog = Vec::new();
    let mut planner_source_table_dependencies = Vec::new();
    let mut source_to_target_table = HashMap::new();
    for (source_table, target_table) in table_names.iter().zip(&target_table_names) {
        let source_table =
            resolve_profile_table(&src_config.database_type, source_table, source_schema);
        let target_table =
            resolve_profile_table(&tgt_config.database_type, target_table, target_schema);
        let source_schema_snapshot = source_catalog_reader
            .get_table_schema(
                source_handle,
                &source_table,
                schema_catalog_database(&src_config.database_type, src_config.database.as_deref()),
                source_schema_scope,
            )
            .await?;
        source_table_snapshots.push((source_table.clone(), source_schema_snapshot.clone()));
        let source_table_identity = table_identity_for_target(
            &source_table,
            &src_config.database_type,
            source_schema_scope,
            Some(schema_catalog_database(
                &src_config.database_type,
                src_config.database.as_deref(),
            )),
        );
        let target_table_identity = table_identity_for_target(
            &target_table,
            &tgt_config.database_type,
            target_dependency_schema_scope,
            Some(schema_catalog_database(
                &tgt_config.database_type,
                tgt_config.database.as_deref(),
            )),
        );
        source_to_target_table.insert(source_table_identity.clone(), target_table_identity.clone());
        let source_table_object = DatabaseObject {
            kind: ObjectKind::Table.as_str().into(),
            schema: source_table_identity.schema.clone(),
            name: source_table_identity.name.clone(),
            signature: None,
            target_schema: None,
            target_name: None,
        };
        let source_dependency_snapshot =
            fetch_object_dependency_snapshot(source_driver, source_handle, &source_table_object)
                .await;
        let source_dependencies = source_dependency_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.dependencies.clone());
        let sequence_dependency_usages = source_dependency_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.sequence_dependency_usages.clone());
        let type_dependency_usages =
            source_dependency_snapshot.and_then(|snapshot| snapshot.type_dependency_usages);
        source_table_dependency_catalog.push(SchemaObjectDependencySnapshot {
            identity: source_table_identity.clone(),
            dependencies: source_dependencies.clone(),
            type_dependency_usages: type_dependency_usages.clone(),
            sequence_dependency_usages: sequence_dependency_usages.clone(),
        });
        planner_source_table_dependencies.push(SchemaObjectDependencySnapshot {
            identity: target_table_identity,
            dependencies: source_dependencies,
            type_dependency_usages,
            sequence_dependency_usages,
        });
        let target_schema_snapshot = fetch_target_table_schema(
            target_driver,
            target_handle,
            &target_table,
            tgt_config.database.as_deref().unwrap_or_default(),
            target_schema_scope,
        )
        .await?;
        table_pairs.push((target_table, source_schema_snapshot, target_schema_snapshot));
    }

    for snapshot in &mut planner_source_table_dependencies {
        if let Some(dependencies) = snapshot.dependencies.as_mut() {
            for dependency in dependencies {
                if let Some(target_identity) = source_to_target_table.get(dependency) {
                    *dependency = target_identity.clone();
                }
            }
        }
        if let Some(usages) = snapshot.sequence_dependency_usages.as_mut() {
            for usage in usages {
                if let Some(target_identity) = source_to_target_table.get(&usage.owner_table) {
                    usage.owner_table = target_identity.clone();
                }
            }
        }
    }

    let mut planner_source_snapshots = source_snapshots.clone();
    for snapshot in &mut planner_source_snapshots {
        let target_object_scope = if uses_schema_scope(&tgt_config.database_type) {
            target_dependency_schema_scope
        } else {
            Some(schema_catalog_database(
                &tgt_config.database_type,
                tgt_config.database.as_deref(),
            ))
        };
        if snapshot.kind == ObjectKind::View && snapshot.schema.as_deref() != target_object_scope {
            // Cross-scope view dependencies must retain their source identities
            // until the target driver's scope mapper returns exact mapped pairs.
            continue;
        }
        if let Some(dependencies) = snapshot.dependencies.as_mut() {
            for dependency in dependencies {
                if let Some(target_identity) = source_to_target_table.get(dependency) {
                    *dependency = target_identity.clone();
                }
            }
        }
        if let Some(usages) = snapshot.sequence_dependency_usages.as_mut() {
            for usage in usages {
                if let Some(target_identity) = source_to_target_table.get(&usage.owner_table) {
                    usage.owner_table = target_identity.clone();
                }
            }
        }
    }

    let mut target_only_tables = Vec::new();
    let mut selected_target_table_snapshots = table_pairs
        .iter()
        .map(|(table, _, schema)| (table.clone(), schema.clone()))
        .collect::<Vec<_>>();
    for table in &target_only_table_names {
        let table = resolve_profile_table(&tgt_config.database_type, table, target_schema);
        let snapshot = target_catalog_reader
            .get_table_schema(
                target_handle,
                &table,
                schema_catalog_database(&tgt_config.database_type, tgt_config.database.as_deref()),
                target_schema_scope,
            )
            .await?;
        if table_pairs.iter().any(|(paired, _, _)| paired == &table) {
            return Err(SchemaDiffApiError::Validation(format!(
                "Table `{table}` cannot be selected both as a source table and target-only table"
            )));
        }
        target_only_tables.push(table.clone());
        selected_target_table_snapshots.push((table.clone(), snapshot.clone()));
    }

    let has_selected_type_drop = selected_target.iter().any(|target| {
        ObjectKind::parse(&target.kind) == Some(ObjectKind::Type)
            && !selected_source
                .iter()
                .any(|source| object_identity(source) == object_identity(target))
    });
    let needs_full_table_catalog = !target_only_tables.is_empty() || has_selected_type_drop;
    let mut target_dependency_tables = selected_target_table_snapshots.clone();
    let mut target_table_identity_catalog = Vec::new();
    let mut has_complete_target_dependency_catalog = false;
    if needs_full_table_catalog {
        match fetch_target_table_dependency_catalog(
            target_driver,
            target_handle,
            tgt_config.database.as_deref().unwrap_or_default(),
            &tgt_config.database_type,
            target_dependency_schema_scope,
            &selected_target_table_snapshots,
        )
        .await
        {
            Ok(catalog) => {
                target_table_identity_catalog = catalog
                    .iter()
                    .map(|(table, _)| {
                        table_identity_for_target(
                            table,
                            &tgt_config.database_type,
                            target_dependency_schema_scope,
                            Some(schema_catalog_database(
                                &tgt_config.database_type,
                                tgt_config.database.as_deref(),
                            )),
                        )
                    })
                    .collect();
                target_dependency_tables = catalog;
                has_complete_target_dependency_catalog = true;
            }
            Err(error) => {
                target_catalog_complete = false;
                tracing::warn!(%error, "Unified plan could not read complete target table catalog");
            }
        }
    }
    if target_table_identity_catalog.is_empty() {
        match read_target_table_identities(
            target_driver,
            target_handle,
            schema_catalog_database(&tgt_config.database_type, tgt_config.database.as_deref()),
            &tgt_config.database_type,
            target_dependency_schema_scope,
        )
        .await
        {
            Ok(identities) => target_table_identity_catalog = identities,
            Err(error) => {
                target_catalog_complete = false;
                tracing::warn!(%error, "Unified plan could not read target table identities");
            }
        }
    }

    let mut target_object_snapshots = Vec::with_capacity(target_object_catalog.len());
    for dependency_snapshot in &target_object_catalog {
        target_object_snapshots.push(catalog_entry_snapshot(dependency_snapshot));
    }
    for (object, snapshot) in selected_target.iter().zip(target_snapshots.iter()) {
        let identity = object_identity(object);
        if let Some(entry) = target_object_snapshots
            .iter_mut()
            .find(|entry| entry.identity() == identity)
        {
            entry.definition = snapshot.definition.clone();
            entry.dependencies = snapshot.dependencies.clone();
            entry.sequence_dependency_usages = snapshot.sequence_dependency_usages.clone();
        }
    }

    let mut target_identity_set = target_table_identity_catalog
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    target_identity_set.extend(
        target_object_catalog
            .iter()
            .map(|snapshot| snapshot.identity.clone()),
    );

    let migration = datazen_driver_api::LegacySchemaMigration::new(target_driver);
    let Some(renderer) = migration.migration_renderer() else {
        return Err(SchemaDiffApiError::Validation(format!(
            "Driver {} does not expose schema migration rendering",
            tgt_config.database_type
        )));
    };
    let Some(capabilities) = migration.migration_capabilities() else {
        return Err(SchemaDiffApiError::Validation(format!(
            "Driver {} does not expose schema migration capabilities",
            tgt_config.database_type
        )));
    };
    let source_object_scope = if uses_schema_scope(&src_config.database_type) {
        source_schema_scope.or(source_driver.default_schema())
    } else {
        Some(schema_catalog_database(
            &src_config.database_type,
            src_config.database.as_deref(),
        ))
    };
    let mut plan = build_unified_schema_diff_plan_with_source_scope(
        &table_pairs,
        &target_only_tables,
        &planner_source_snapshots,
        &target_snapshots,
        &target_object_snapshots,
        &planner_source_table_dependencies,
        &target_identity_set.into_iter().collect::<Vec<_>>(),
        target_catalog_complete,
        &target_dependency_tables,
        &src_config.database_type,
        &tgt_config.database_type,
        target_dependency_schema_scope,
        Some(schema_catalog_database(
            &tgt_config.database_type,
            tgt_config.database.as_deref(),
        )),
        allow_destructive,
        include_indexes.unwrap_or(true),
        type_overrides.as_deref().unwrap_or_default(),
        renderer.as_ref(),
        capabilities.as_ref(),
        source_object_scope,
        target_mysql_view_scope_context.as_ref(),
    );
    super::super::reviewed::freeze_with_unified_catalog(
        repository,
        scope,
        &mut plan,
        target_session_id.to_string(),
        target_handle,
        tgt_config,
        target_dependency_tables,
        target_snapshots,
        target_object_catalog,
        target_table_identity_catalog,
        has_complete_target_dependency_catalog,
        target_catalog_complete,
        schema_catalog_scope(&tgt_config.database_type, tgt_config.database.as_deref()),
        target_schema_scope.map(str::to_owned),
        target_dependency_schema_scope.map(str::to_owned),
        ReviewedSourceSnapshot {
            session: source_session_id.to_string(),
            pool: source_handle.pool_id.clone(),
            identity: super::super::reviewed::identity(src_config),
            database_scope: src_config.database.clone(),
            schema_scope: source_schema_scope.map(str::to_owned),
            table_snapshots: source_table_snapshots,
            object_snapshots: source_snapshots,
            table_dependency_catalog: source_table_dependency_catalog,
        },
        target_mysql_view_scope_context,
    )
    .await
    .map_err(SchemaDiffApiError::Validation)?;
    Ok(plan)
}
