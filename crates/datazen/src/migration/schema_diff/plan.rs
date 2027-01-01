//! Build SchemaDiffPlan from table schema pairs.

mod assembly;
mod defaults;
mod mapping;
mod table;
mod target_drop;

use super::types::{normalize_dialect, resolve_table_for_dialect, PlanRequirement, SchemaDiffPlan};
use assembly::{detect_type_suggestions, reorder_foreign_key_statements, rollback_completeness};
use datazen_driver_api::TableSchema;
use table::plan_single_table;
use target_drop::{
    plan_target_only_table, render_target_only_tables, selected_target_drop_dependencies,
    target_drop_relation_identity,
};

pub use assembly::is_source_unbounded_text;
pub use table::table_migration_blocker_reason;

/// Optional mapper: (table, source_type_sql, column_name) → native type for target dialect.
pub type TypeMapper<'a> = dyn Fn(&str, &str, &str) -> Result<String, String> + 'a;

pub struct PlanOptions<'a> {
    pub allow_destructive: bool,
    pub include_indexes: bool,
    /// When set, used instead of raw `column.data_type` (cross-dialect / IR).
    pub type_mapper: Option<&'a TypeMapper<'a>>,
    /// Set automatically by build_schema_diff_plan when source ≠ target dialect.
    #[doc(hidden)]
    pub cross_dialect: bool,
}

impl Default for PlanOptions<'_> {
    fn default() -> Self {
        Self {
            allow_destructive: false,
            include_indexes: true,
            type_mapper: None,
            cross_dialect: false,
        }
    }
}

/// Build a plan for source tables plus explicitly selected target-only tables.
/// `pairs` is (table_name, source_schema, target_schema). Target-only entries
/// are rendered as DropTable operations and never represented by an invented
/// empty source snapshot.
pub fn build_schema_diff_plan_with_target_only(
    pairs: &[(String, TableSchema, TableSchema)],
    target_only_tables: &[String],
    source_dialect: &str,
    target_dialect: &str,
    opts: PlanOptions<'_>,
) -> SchemaDiffPlan {
    build_schema_diff_plan_with_target_only_catalog(
        pairs,
        target_only_tables,
        None,
        source_dialect,
        target_dialect,
        opts,
    )
}

/// Build a destructive target-only plan against the complete target table
/// catalog. A missing catalog is fail-closed because it cannot prove that a
/// selected parent has no unselected foreign-key dependents.
pub fn build_schema_diff_plan_with_target_only_catalog(
    pairs: &[(String, TableSchema, TableSchema)],
    target_only_tables: &[String],
    target_dependency_schemas: Option<&[(String, TableSchema)]>,
    source_dialect: &str,
    target_dialect: &str,
    opts: PlanOptions<'_>,
) -> SchemaDiffPlan {
    build_schema_diff_plan_with_target_only_catalog_in_scope(
        pairs,
        target_only_tables,
        target_dependency_schemas,
        source_dialect,
        target_dialect,
        None,
        opts,
    )
}

/// Catalog-aware variant that receives the target database scope for dialects
/// where a database is part of relation identity (MySQL family). Renderer
/// operations still use the target database's unqualified table name.
pub fn build_schema_diff_plan_with_target_only_catalog_in_scope(
    pairs: &[(String, TableSchema, TableSchema)],
    target_only_tables: &[String],
    target_dependency_schemas: Option<&[(String, TableSchema)]>,
    source_dialect: &str,
    target_dialect: &str,
    target_database: Option<&str>,
    opts: PlanOptions<'_>,
) -> SchemaDiffPlan {
    build_schema_diff_plan_with_target_only_catalog_in_schema_scope(
        pairs,
        target_only_tables,
        target_dependency_schemas,
        source_dialect,
        target_dialect,
        target_database,
        None,
        opts,
    )
}

/// Catalog-aware variant that receives both target database and schema
/// context. Context is used only for dependency identity matching; rendered
/// operations retain the table identifier supplied by the caller.
pub fn build_schema_diff_plan_with_target_only_catalog_in_schema_scope(
    pairs: &[(String, TableSchema, TableSchema)],
    target_only_tables: &[String],
    target_dependency_schemas: Option<&[(String, TableSchema)]>,
    source_dialect: &str,
    target_dialect: &str,
    target_database: Option<&str>,
    target_schema: Option<&str>,
    opts: PlanOptions<'_>,
) -> SchemaDiffPlan {
    let mut statements = Vec::new();
    let mut warnings = Vec::new();
    let mut requirements = Vec::new();
    let src_d = normalize_dialect(source_dialect);
    let tgt_d = normalize_dialect(target_dialect);
    let same_dialect = src_d == tgt_d;

    if !same_dialect && opts.type_mapper.is_none() {
        warnings.push(
            "Cross-dialect plan without IR type mapper: using source native types as-is (may fail)"
                .into(),
        );
    }

    let opts = PlanOptions {
        cross_dialect: !same_dialect,
        ..opts
    };

    let mut tables = Vec::new();
    let mut migration_layout_blocked = false;
    let selected_drop_identities = target_only_tables
        .iter()
        .map(|table| target_drop_relation_identity(&tgt_d, table, target_database, target_schema))
        .collect::<Vec<_>>();
    let selected_pair_tables = pairs
        .iter()
        .filter_map(|(table, source, _)| {
            let source_retains_drop_dependency = source.foreign_keys.iter().any(|foreign_key| {
                let reference = target_drop_relation_identity(
                    &tgt_d,
                    &foreign_key.referenced_table,
                    target_database,
                    target_schema,
                );
                selected_drop_identities
                    .iter()
                    .any(|drop_identity| reference == *drop_identity)
            });
            (!source_retains_drop_dependency).then(|| {
                target_drop_relation_identity(&tgt_d, table, target_database, target_schema)
            })
        })
        .collect::<Vec<_>>();
    let mut target_only_operations = Vec::new();
    for (table, src, tgt) in pairs {
        tables.push(table.clone());
        let deploy_table = resolve_table_for_dialect(&tgt_d, table);
        plan_single_table(
            &deploy_table,
            src,
            tgt,
            &src_d,
            &tgt_d,
            &opts,
            &mut statements,
            &mut warnings,
            &mut requirements,
            &mut migration_layout_blocked,
        );
    }

    for table in target_only_tables {
        let deploy_table = resolve_table_for_dialect(&tgt_d, table);
        tables.push(deploy_table.clone());
        plan_target_only_table(
            &deploy_table,
            &tgt_d,
            opts.allow_destructive,
            &mut target_only_operations,
            &mut warnings,
            &mut requirements,
        );
    }

    if !target_only_operations.is_empty() {
        let dependencies = target_dependency_schemas
            .ok_or_else(|| {
                "Cannot verify the target foreign-key dependency boundary. Confirm catalog access, then retry; select dependent tables or remove their foreign keys before dropping a parent.".to_string()
            })
            .and_then(|catalog| {
                selected_target_drop_dependencies(
                    target_only_tables,
                    &selected_pair_tables,
                    catalog,
                    &tgt_d,
                    target_database,
                    target_schema,
                )
            });
        match dependencies {
            Ok(dependencies) => {
                match super::dependencies::try_resolve_dependencies_with_table_drop_edges(
                    &target_only_operations,
                    &dependencies,
                ) {
                    Ok(ordered) => render_target_only_tables(
                        &ordered,
                        &tgt_d,
                        &mut statements,
                        &mut requirements,
                    ),
                    Err(reason) => {
                        statements.clear();
                        requirements.push(PlanRequirement::Unsupported {
                            operation: "target-only-table-drop-order".into(),
                            reason: format!(
                                "Could not determine a safe target-only table drop order: {reason}"
                            ),
                        });
                    }
                }
            }
            Err(reason) => {
                statements.clear();
                requirements.push(PlanRequirement::Unsupported {
                    operation: "target-only-table-drop-order".into(),
                    reason,
                });
            }
        }
    }

    if migration_layout_blocked {
        // A blocker on any selected table invalidates the complete reviewed
        // plan. Do not leave executable statements for other tables or
        // target-only drops in a partially renderable plan.
        statements.clear();
    }

    statements = reorder_foreign_key_statements(statements);
    let primary = tables.first().cloned().unwrap_or_default();
    let completeness = rollback_completeness(&statements);
    let type_suggestions = detect_type_suggestions(pairs, source_dialect, target_dialect, &opts);
    let expected_target_schemas = if statements
        .iter()
        .any(|statement| statement.requires_transaction)
    {
        pairs.iter().map(|(_, _, target)| target.clone()).collect()
    } else {
        Vec::new()
    };

    SchemaDiffPlan {
        plan_id: None,
        table: primary,
        tables,
        source_dialect: src_d,
        target_dialect: tgt_d,
        same_dialect,
        statements,
        warnings,
        rollback_completeness: completeness,
        requirements,
        type_suggestions,
        expected_target_schemas,
    }
}

/// Build a plan for one or more source tables. `pairs` is
/// (table_name, source_schema, target_schema).
pub fn build_schema_diff_plan(
    pairs: &[(String, TableSchema, TableSchema)],
    source_dialect: &str,
    target_dialect: &str,
    opts: PlanOptions<'_>,
) -> SchemaDiffPlan {
    build_schema_diff_plan_with_target_only(pairs, &[], source_dialect, target_dialect, opts)
}

/// Convenience for single-table same-dialect plans (P1 tests).
pub fn build_column_plan(
    table: &str,
    src: &TableSchema,
    tgt: &TableSchema,
    dialect: &str,
) -> Result<SchemaDiffPlan, String> {
    Ok(build_schema_diff_plan(
        &[(table.to_string(), src.clone(), tgt.clone())],
        dialect,
        dialect,
        PlanOptions {
            allow_destructive: true,
            include_indexes: false,
            type_mapper: None,
            cross_dialect: false,
        },
    ))
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
