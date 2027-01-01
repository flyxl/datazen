//! Consume and revalidate the original reviewed source/target plan before deployment.
use super::super::{
    object_identity::SchemaObjectDependencySnapshot,
    reviewed::{ReviewedPlan, ReviewedPlanRepository},
    types::SchemaDiffPlan,
};
use super::{
    fetch_object_dependency_snapshot, fetch_object_snapshot, fetch_schema_object,
    fetch_target_table_dependency_catalog, fetch_target_table_schema, has_table_drop_statement,
    read_mysql_view_scope_context, read_target_object_catalog, read_target_table_identities,
    resolve_reviewed_table_snapshot, schema_catalog_scope, validate_target_dependency_catalog,
    SchemaDiffApiError, SchemaDiffEndpoint,
};
use crate::shared::scope::OrganizationScope;
use datazen_driver_api::DatabaseObject;

/// 消费复核计划并完成部署前目标侧验证。
///
/// 顺序与桌面原内联实现一致：`reviewed::consume` → 表 DROP 的完整目录
/// 复核（或逐表快照复核）→ 对象快照复核 → 对象目录/表身份复核 → MySQL
/// 视图创建上下文复核。源侧复核在 [`revalidate_source_snapshot`]，由宿主
/// 在本函数之后调用（与原顺序一致）。
pub async fn consume_and_verify_reviewed_plan(
    repository: &dyn ReviewedPlanRepository,
    scope: &OrganizationScope,
    plan: &SchemaDiffPlan,
    target: &SchemaDiffEndpoint,
    target_session_id: &str,
    effective_target_database: Option<&str>,
    effective_target_schema: Option<&str>,
) -> Result<ReviewedPlan, SchemaDiffApiError> {
    let handle = &target.handle;
    let config = &target.config;
    let reviewed = super::super::reviewed::consume(
        repository,
        scope,
        plan,
        target_session_id,
        handle,
        config,
        effective_target_database,
        effective_target_schema,
    )
    .await
    .map_err(SchemaDiffApiError::Validation)?;

    verify_target_reviewed_snapshot(
        target,
        &reviewed,
        effective_target_database,
        effective_target_schema,
    )
    .await?;
    Ok(reviewed)
}

async fn verify_target_reviewed_snapshot(
    target: &SchemaDiffEndpoint,
    reviewed: &ReviewedPlan,
    effective_target_database: Option<&str>,
    effective_target_schema: Option<&str>,
) -> Result<(), SchemaDiffApiError> {
    let driver = target.driver.as_ref();
    let handle = &target.handle;
    let config = &target.config;
    if has_table_drop_statement(&reviewed.plan) {
        if !reviewed.has_complete_target_dependency_catalog {
            return Err(SchemaDiffApiError::Validation(
                "Cannot verify the complete target dependency catalog for this table drop; compare again with full catalog visibility".into(),
            ));
        }
        let current_catalog = fetch_target_table_dependency_catalog(
            driver,
            handle,
            effective_target_database.unwrap_or_default(),
            &config.database_type,
            reviewed.target_dependency_schema_scope.as_deref(),
            &[],
        )
        .await?;
        validate_target_dependency_catalog(&reviewed.snapshots, &current_catalog)
            .map_err(SchemaDiffApiError::Validation)?;
    } else {
        for (table, snapshot) in &reviewed.snapshots {
            let (relation, snapshot_database, snapshot_schema) = resolve_reviewed_table_snapshot(
                &config.database_type,
                table,
                effective_target_database.unwrap_or_default(),
                effective_target_schema,
            );
            let current = fetch_target_table_schema(
                driver,
                handle,
                &relation,
                &snapshot_database,
                snapshot_schema.as_deref(),
            )
            .await?;
            super::super::reviewed::validate_snapshot(table, snapshot, &current)
                .map_err(SchemaDiffApiError::Validation)?;
        }
    }
    for snapshot in &reviewed.object_snapshots {
        let object = DatabaseObject {
            kind: snapshot.kind.as_str().into(),
            schema: snapshot.schema.clone(),
            name: snapshot.name.clone(),
            signature: snapshot.signature.clone(),
            target_schema: snapshot.target_schema.clone(),
            target_name: snapshot.target_name.clone(),
        };
        let current = fetch_schema_object(driver, handle, &object).await?;
        super::super::reviewed::validate_object_snapshot(snapshot, &current)
            .map_err(SchemaDiffApiError::Validation)?;
    }
    if reviewed.has_complete_target_object_catalog {
        let mut current_catalog_complete = true;
        let (_, current_object_catalog) = read_target_object_catalog(
            driver,
            handle,
            config.database.as_deref().unwrap_or_default(),
            &config.database_type,
            reviewed.target_dependency_schema_scope.as_deref(),
            &mut current_catalog_complete,
        )
        .await;
        if !current_catalog_complete {
            return Err(SchemaDiffApiError::Validation(
                "Target object dependency catalog can no longer be proved complete; compare again"
                    .into(),
            ));
        }
        super::super::reviewed::validate_object_dependency_catalog(
            &reviewed.object_dependency_catalog,
            &current_object_catalog,
        )
        .map_err(SchemaDiffApiError::Validation)?;
        let current_table_catalog = read_target_table_identities(
            driver,
            handle,
            config.database.as_deref().unwrap_or_default(),
            &config.database_type,
            reviewed.target_dependency_schema_scope.as_deref(),
        )
        .await?;
        super::super::reviewed::validate_table_identity_catalog(
            &reviewed.target_table_identity_catalog,
            &current_table_catalog,
        )
        .map_err(SchemaDiffApiError::Validation)?;
    }
    if let Some(expected_context) = reviewed.target_mysql_view_scope_context.as_ref() {
        let current_context = read_mysql_view_scope_context(driver, handle).await;
        if current_context.as_ref() != Some(expected_context) {
            return Err(SchemaDiffApiError::Validation(
                "Target MySQL view creation context changed after review; compare again".into(),
            ));
        }
    }
    Ok(())
}

/// 部署前对源侧快照的再次验证（源端点由宿主按
/// `reviewed.source_snapshot.session` 解析后传入）。
pub async fn revalidate_source_snapshot(
    source: &SchemaDiffEndpoint,
    reviewed: &ReviewedPlan,
) -> Result<(), SchemaDiffApiError> {
    let Some(snapshot) = reviewed.source_snapshot.as_ref() else {
        return Ok(());
    };
    super::super::reviewed::validate_source_connection_snapshot(
        snapshot,
        &snapshot.session,
        &source.handle.pool_id,
        &source.config,
    )
    .map_err(SchemaDiffApiError::Validation)?;
    revalidate_source_catalog(source, snapshot).await
}

/// Verify the catalog when a detached host has reopened both authorized scopes.
/// The host must consume its review, bind both original physical identities and
/// authorize the new handles before calling this from its deployment guard.
pub async fn verify_reopened_reviewed_plan(
    source: &SchemaDiffEndpoint,
    target: &SchemaDiffEndpoint,
    reviewed: &ReviewedPlan,
) -> Result<(), SchemaDiffApiError> {
    let snapshot = reviewed.source_snapshot.as_ref().ok_or_else(|| {
        SchemaDiffApiError::Validation("The reviewed source scope is unavailable".into())
    })?;
    if reviewed.is_expired()
        || target.config.read_only
        || reviewed.target_identity != super::super::reviewed::identity(&target.config)
        || reviewed.target_database_scope
            != schema_catalog_scope(&target.config.database_type, target.config.database.as_deref())
        || reviewed.target_schema_scope != target.config.schema
        || snapshot.identity != super::super::reviewed::identity(&source.config)
        || snapshot.database_scope != source.config.database
        || snapshot.schema_scope != source.config.schema
    {
        return Err(SchemaDiffApiError::Validation(
            "The reviewed database scope changed; compare again".into(),
        ));
    }
    verify_target_reviewed_snapshot(
        target,
        reviewed,
        target.config.database.as_deref(),
        target.config.schema.as_deref(),
    )
    .await?;
    revalidate_source_catalog(source, snapshot).await
}

async fn revalidate_source_catalog(
    source: &SchemaDiffEndpoint,
    snapshot: &super::super::reviewed::ReviewedSourceSnapshot,
) -> Result<(), SchemaDiffApiError> {
    let driver = source.driver.as_ref();
    let handle = &source.handle;
    let config = &source.config;
    for (table, table_snapshot) in &snapshot.table_snapshots {
        let (relation, database, schema) = resolve_reviewed_table_snapshot(
            &config.database_type,
            table,
            config.database.as_deref().unwrap_or_default(),
            snapshot.schema_scope.as_deref(),
        );
        let current =
            fetch_target_table_schema(driver, handle, &relation, &database, schema.as_deref())
                .await?;
        super::super::reviewed::validate_snapshot(table, table_snapshot, &current)
            .map_err(SchemaDiffApiError::Validation)?;
    }

    for object_snapshot in &snapshot.object_snapshots {
        let object = DatabaseObject {
            kind: object_snapshot.kind.as_str().into(),
            schema: object_snapshot.schema.clone(),
            name: object_snapshot.name.clone(),
            signature: object_snapshot.signature.clone(),
            target_schema: object_snapshot.target_schema.clone(),
            target_name: object_snapshot.target_name.clone(),
        };
        let current = fetch_object_snapshot(driver, handle, &object).await?;
        super::super::reviewed::validate_object_snapshot(object_snapshot, &current)
            .map_err(SchemaDiffApiError::Validation)?;
        super::super::reviewed::validate_object_dependency_catalog(
            &[SchemaObjectDependencySnapshot {
                identity: object_snapshot.identity(),
                dependencies: object_snapshot.dependencies.clone(),
                type_dependency_usages: None,
                sequence_dependency_usages: object_snapshot.sequence_dependency_usages.clone(),
            }],
            &[SchemaObjectDependencySnapshot {
                identity: current.identity(),
                dependencies: current.dependencies,
                type_dependency_usages: None,
                sequence_dependency_usages: current.sequence_dependency_usages,
            }],
        )
        .map_err(SchemaDiffApiError::Validation)?;
    }

    let mut current_table_dependencies =
        Vec::with_capacity(snapshot.table_dependency_catalog.len());
    for catalog_snapshot in &snapshot.table_dependency_catalog {
        let object = DatabaseObject {
            kind: catalog_snapshot.identity.kind.as_str().into(),
            schema: catalog_snapshot.identity.schema.clone(),
            name: catalog_snapshot.identity.name.clone(),
            signature: catalog_snapshot.identity.signature.clone(),
            target_schema: catalog_snapshot.identity.target_schema.clone(),
            target_name: catalog_snapshot.identity.target_name.clone(),
        };
        let mut current = fetch_object_dependency_snapshot(driver, handle, &object).await;
        if catalog_snapshot.dependencies.is_some() && current.is_none() {
            return Err(SchemaDiffApiError::Validation(format!(
                "Source dependency visibility for `{}` is no longer complete; compare again",
                catalog_snapshot.identity.display_key()
            )));
        }
        if let Some(current) = current.as_mut() {
            current.identity = catalog_snapshot.identity.clone();
        }
        current_table_dependencies.push(current.unwrap_or_else(|| {
            SchemaObjectDependencySnapshot {
                identity: catalog_snapshot.identity.clone(),
                dependencies: None,
                type_dependency_usages: None,
                sequence_dependency_usages: None,
            }
        }));
    }
    super::super::reviewed::validate_object_dependency_catalog(
        &snapshot.table_dependency_catalog,
        &current_table_dependencies,
    )
    .map_err(SchemaDiffApiError::Validation)?;
    Ok(())
}
