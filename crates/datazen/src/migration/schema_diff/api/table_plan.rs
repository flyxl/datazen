//! Table-only plan preparation through the existing catalog and review ports.
use super::super::{
    reviewed::ReviewedPlanRepository,
    types::{
        normalize_dialect, uses_schema_scope, ColumnTypeOverride, PlanRequirement, SchemaDiffPlan,
    },
};
use super::{
    ensure_distinct_schema_scope, fetch_target_table_dependency_catalog, fetch_target_table_schema,
    resolve_profile_table, schema_catalog_database, schema_catalog_scope, SchemaDiffAdapterHost,
    SchemaDiffApiError, SchemaDiffEndpoint,
};
use crate::shared::scope::OrganizationScope;
use datazen_driver_api::{CatalogReader, LegacyCatalogReader};
use std::collections::HashSet;

/// 表级计划准备请求（source = desired → target）。
#[allow(clippy::struct_field_names)]
pub struct PrepareTablePlanRequest<'a> {
    pub source: &'a SchemaDiffEndpoint,
    pub target: &'a SchemaDiffEndpoint,
    pub source_session_id: &'a str,
    pub target_session_id: &'a str,
    pub table_names: Vec<String>,
    pub target_table_names: Vec<String>,
    pub target_only_table_names: Vec<String>,
    pub allow_destructive: bool,
    pub include_indexes: Option<bool>,
    pub type_overrides: Option<Vec<ColumnTypeOverride>>,
    pub source_schema: Option<&'a str>,
    pub target_schema: Option<&'a str>,
    pub repository: &'a dyn ReviewedPlanRepository,
    pub scope: &'a OrganizationScope,
    pub adapters: &'a dyn SchemaDiffAdapterHost,
}

/// Prepare a DDL deploy plan (source = desired → target).
pub async fn prepare_table_plan(
    request: PrepareTablePlanRequest<'_>,
) -> Result<SchemaDiffPlan, SchemaDiffApiError> {
    let PrepareTablePlanRequest {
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
    } = request;
    tracing::info!(
        %source_session_id,
        %target_session_id,
        tables = table_names.len(),
        allow_destructive,
        "prepare_schema_diff_plan"
    );

    if table_names.is_empty() && target_only_table_names.is_empty() {
        return Err(SchemaDiffApiError::Validation(
            "table_names and target_only_table_names must not both be empty".into(),
        ));
    }
    if table_names.len() != target_table_names.len() {
        return Err(SchemaDiffApiError::Validation(
            "table_names and target_table_names must have the same length".into(),
        ));
    }

    let src_config = &source.config;
    let tgt_config = &target.config;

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

    let src_driver = source.driver.as_ref();
    let src_handle = &source.handle;
    let tgt_driver = target.driver.as_ref();
    let tgt_handle = &target.handle;
    // 表结构读取走窄契约，而不是整块驱动。
    let src_catalog = LegacyCatalogReader::new(src_driver);
    let tgt_catalog = LegacyCatalogReader::new(tgt_driver);
    let target_dependency_schema_scope = if uses_schema_scope(&tgt_config.database_type) {
        target_schema_scope.or(tgt_driver.default_schema())
    } else {
        None
    };
    ensure_distinct_schema_scope(
        src_driver,
        src_handle,
        src_config,
        tgt_driver,
        tgt_handle,
        tgt_config,
        source_schema_scope,
        target_schema_scope,
    )
    .await?;

    let mut pairs = Vec::new();
    for (table, target_table) in table_names.iter().zip(&target_table_names) {
        let src_table = resolve_profile_table(&src_config.database_type, table, source_schema);
        let tgt_table =
            resolve_profile_table(&tgt_config.database_type, target_table, target_schema);
        let src_schema_snapshot = src_catalog
            .get_table_schema(
                src_handle,
                &src_table,
                schema_catalog_database(&src_config.database_type, src_config.database.as_deref()),
                source_schema.or(src_config.schema.as_deref()),
            )
            .await?;
        let tgt_schema_snapshot = fetch_target_table_schema(
            tgt_driver,
            tgt_handle,
            &tgt_table,
            tgt_config.database.as_deref().unwrap_or_default(),
            target_schema.or(tgt_config.schema.as_deref()),
        )
        .await?;
        // DDL in the plan targets the target dialect, so the pair's table identifier must be
        // target-resolved. Using `table` here leaks the source's schema qualification into the
        // target DDL (e.g. `public.table` on MySQL) and breaks deploy.
        pairs.push((tgt_table, src_schema_snapshot, tgt_schema_snapshot));
    }

    let mut target_only_snapshots = Vec::new();
    let mut target_only_tables = Vec::new();
    let source_target_tables = pairs
        .iter()
        .map(|(table, _, _)| table.as_str())
        .collect::<HashSet<_>>();
    let mut seen_target_only_tables = HashSet::new();
    for table in &target_only_table_names {
        let tgt_table = resolve_profile_table(&tgt_config.database_type, table, target_schema);
        // Target-only selection is an explicit destructive request. Read the
        // real target schema and fail closed if the selected table disappeared;
        // do not turn it into an empty source schema sentinel.
        let tgt_schema_snapshot = tgt_catalog
            .get_table_schema(
                tgt_handle,
                &tgt_table,
                schema_catalog_database(&tgt_config.database_type, tgt_config.database.as_deref()),
                target_schema.or(tgt_config.schema.as_deref()),
            )
            .await?;
        if source_target_tables.contains(tgt_table.as_str()) {
            return Err(SchemaDiffApiError::Validation(format!(
                "Table `{tgt_table}` cannot be selected as both a source table and target-only table"
            )));
        }
        if !seen_target_only_tables.insert(tgt_table.clone()) {
            return Err(SchemaDiffApiError::Validation(format!(
                "Target-only table `{tgt_table}` was selected more than once"
            )));
        }
        target_only_tables.push(tgt_table.clone());
        target_only_snapshots.push((tgt_table, tgt_schema_snapshot));
    }

    let mut selected_target_snapshots = pairs
        .iter()
        .map(|(table, _, target)| (table.clone(), target.clone()))
        .collect::<Vec<_>>();
    selected_target_snapshots.extend(target_only_snapshots.iter().cloned());

    let (target_dependency_catalog, target_dependency_catalog_error) =
        if allow_destructive && !target_only_tables.is_empty() {
            match fetch_target_table_dependency_catalog(
                tgt_driver,
                tgt_handle,
                tgt_config.database.as_deref().unwrap_or_default(),
                &tgt_config.database_type,
                target_dependency_schema_scope,
                &selected_target_snapshots,
            )
            .await
            {
                Ok(catalog) => (Some(catalog), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, None)
        };

    let src_d = normalize_dialect(&src_config.database_type);
    let tgt_d = normalize_dialect(&tgt_config.database_type);
    let include_indexes = include_indexes.unwrap_or(true);

    let mut plan = if src_d != tgt_d {
        let pair = adapters
            .resolve_plan_pair(&src_config.database_type, &tgt_config.database_type)
            .map_err(SchemaDiffApiError::Validation)?;
        let src_adapter = pair.source;
        let tgt_adapter = pair.target;

        let tgt_is_mysql = tgt_d == "mysql";
        let mapper = |table: &str, source_type: &str, col_name: &str| -> Result<String, String> {
            for (tgt_tbl, src, _) in pairs.iter().filter(|(t, _, _)| t == table) {
                let matching_col = src
                    .columns
                    .iter()
                    .find(|c| c.name == col_name && c.data_type == source_type)
                    .or_else(|| src.columns.iter().find(|c| c.name == col_name));
                if let Some(col) = matching_col {
                    // 1. User explicit column type overrides take highest priority
                    if let Some(ref overrides) = type_overrides {
                        if let Some(ov) = overrides.iter().find(|o| {
                            resolve_profile_table(
                                &tgt_config.database_type,
                                &o.table,
                                target_schema,
                            ) == *tgt_tbl
                                && o.column == col_name
                        }) {
                            return Ok(ov.target_type.clone());
                        }
                    }

                    // 2. MySQL target: unbounded text columns default to pre-filled suggested VARCHAR(255)
                    if tgt_is_mysql && super::super::plan::is_source_unbounded_text(&col.data_type) {
                        return Ok("VARCHAR(255)".into());
                    }

                    let ir = src_adapter.column_to_ir(col, Some(source_type));
                    if col.default_value.is_some()
                        && !tgt_adapter.allows_column_default(&ir.ir_type)
                    {
                        if let Some(fallback) = tgt_adapter.default_capable_type_for(&ir.ir_type) {
                            return Ok(tgt_adapter.ir_type_to_native(&fallback));
                        }
                    }
                    return Ok(tgt_adapter.ir_type_to_native(&ir.ir_type));
                }
            }
            Err(format!(
                "cannot map type `{source_type}` for column `{col_name}`"
            ))
        };

        super::super::plan::build_schema_diff_plan_with_target_only_catalog_in_schema_scope(
            &pairs,
            &target_only_tables,
            target_dependency_catalog.as_deref(),
            &src_d,
            &tgt_d,
            Some(schema_catalog_database(
                &tgt_config.database_type,
                tgt_config.database.as_deref(),
            )),
            target_dependency_schema_scope,
            super::super::plan::PlanOptions {
                allow_destructive,
                include_indexes,
                type_mapper: Some(&mapper),
                cross_dialect: true,
            },
        )
    } else {
        super::super::plan::build_schema_diff_plan_with_target_only_catalog_in_schema_scope(
            &pairs,
            &target_only_tables,
            target_dependency_catalog.as_deref(),
            &src_d,
            &tgt_d,
            Some(schema_catalog_database(
                &tgt_config.database_type,
                tgt_config.database.as_deref(),
            )),
            target_dependency_schema_scope,
            super::super::plan::PlanOptions {
                allow_destructive,
                include_indexes,
                type_mapper: None,
                cross_dialect: false,
            },
        )
    };

    if let Some(error) = target_dependency_catalog_error.as_deref() {
        for requirement in &mut plan.requirements {
            if let PlanRequirement::Unsupported { operation, reason } = requirement {
                if operation == "target-only-table-drop-order" {
                    *reason = format!(
                        "Could not inspect the target foreign-key dependency catalog ({error}). Confirm catalog access, select dependent tables, or remove their foreign keys before dropping a parent."
                    );
                }
            }
        }
        plan.statements.clear();
    }

    let has_complete_target_dependency_catalog =
        allow_destructive && !target_only_tables.is_empty() && target_dependency_catalog.is_some();
    let frozen_target_snapshots = target_dependency_catalog
        .clone()
        .unwrap_or_else(|| selected_target_snapshots.clone());

    if has_complete_target_dependency_catalog {
        super::super::reviewed::freeze_with_dependency_catalog(
            repository,
            scope,
            &mut plan,
            target_session_id.to_string(),
            tgt_handle,
            tgt_config,
            frozen_target_snapshots,
            schema_catalog_scope(&tgt_config.database_type, tgt_config.database.as_deref()),
            target_schema_scope.map(str::to_owned),
            target_dependency_schema_scope.map(str::to_owned),
        )
        .await
        .map_err(SchemaDiffApiError::Validation)?;
    } else {
        super::super::reviewed::freeze(
            repository,
            scope,
            &mut plan,
            target_session_id.to_string(),
            tgt_handle,
            tgt_config,
            frozen_target_snapshots,
            schema_catalog_scope(&tgt_config.database_type, tgt_config.database.as_deref()),
            target_schema_scope.map(str::to_owned),
        )
        .await
        .map_err(SchemaDiffApiError::Validation)?;
    }

    tracing::info!(
        statements = plan.statements.len(),
        warnings = plan.warnings.len(),
        "prepare_schema_diff_plan OK"
    );
    Ok(plan)
}
