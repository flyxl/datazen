//! Plan target-only table removal with explicit dependency identity checks.

use super::super::types::{
    normalize_dialect, resolve_table_for_dialect, PlanRequirement, PlanStatement, StatementRisk,
};
use datazen_driver_api::{SchemaMigration, TableSchema};
use std::collections::HashSet;

pub(super) fn plan_target_only_table(
    table: &str,
    target_dialect: &str,
    allow_destructive: bool,
    operations: &mut Vec<super::super::operations::MigrationOperation>,
    warnings: &mut Vec<String>,
    requirements: &mut Vec<PlanRequirement>,
) {
    let table = match datazen_driver_api::validate_migration_identifier(table) {
        Ok(value) => value,
        Err(reason) => {
            requirements.push(PlanRequirement::Unsupported {
                operation: table.to_string(),
                reason: format!("Invalid target table identifier: {reason}"),
            });
            return;
        }
    };
    let Some(driver) = datazen_driver_api::create_driver(target_dialect) else {
        requirements.push(PlanRequirement::Unsupported {
            operation: table.to_string(),
            reason: format!("No registered driver for target database: {target_dialect}"),
        });
        return;
    };
    let operation = super::super::operations::MigrationOperation::DropTable {
        table: table.to_string(),
    };
    if !allow_destructive {
        warnings.push(format!("Skipped destructive operation {}", operation.key()));
        return;
    }
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());
    let Some(capabilities) = migration.migration_capabilities() else {
        requirements.push(PlanRequirement::Unsupported {
            operation: operation.key(),
            reason: format!(
                "Driver {} does not expose schema migration capabilities",
                target_dialect
            ),
        });
        return;
    };
    let driver_operation = operation.to_driver_api();
    if !capabilities.supports(&driver_operation) {
        requirements.push(PlanRequirement::Unsupported {
            operation: operation.key(),
            reason: format!("Operation is not supported by {target_dialect}"),
        });
        return;
    }
    operations.push(operation);
}

pub(super) fn selected_target_drop_dependencies(
    target_only_tables: &[String],
    selected_pair_tables: &[String],
    target_dependency_schemas: &[(String, TableSchema)],
    target_dialect: &str,
    target_database: Option<&str>,
    target_schema: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    let mut catalog_identities = Vec::with_capacity(target_dependency_schemas.len());
    let mut seen_catalog_identities = HashSet::new();
    for (table, _) in target_dependency_schemas {
        let identity =
            target_drop_relation_identity(target_dialect, table, target_database, target_schema);
        if !seen_catalog_identities.insert(identity.clone()) {
            return Err(format!(
                "Complete target dependency snapshot contains duplicate relation identity `{identity}`"
            ));
        }
        catalog_identities.push(identity);
    }

    let mut selected_tables = Vec::with_capacity(target_only_tables.len());
    let mut seen_selected_identities = HashSet::new();
    for table in target_only_tables {
        let identity = resolve_snapshot_relation_identity(
            target_dialect,
            table,
            target_database,
            target_schema,
            &catalog_identities,
        )?;
        if !seen_selected_identities.insert(identity.clone()) {
            return Err(format!(
                "Target-only table identity `{identity}` was selected more than once"
            ));
        }
        selected_tables.push((identity, resolve_table_for_dialect(target_dialect, table)));
    }
    let selected_pair_tables = selected_pair_tables
        .iter()
        .map(|table| {
            resolve_snapshot_relation_identity(
                target_dialect,
                table,
                target_database,
                target_schema,
                &catalog_identities,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut dependencies = Vec::new();
    for (raw_child_table, schema) in target_dependency_schemas {
        let child_table = target_drop_relation_identity(
            target_dialect,
            raw_child_table,
            target_database,
            target_schema,
        );
        let selected_child_operation = selected_tables
            .iter()
            .find(|(identity, _)| identity == &child_table)
            .map(|(_, operation)| operation.as_str());
        let child_is_selected = selected_child_operation.is_some();
        for foreign_key in &schema.foreign_keys {
            let reference = foreign_key.referenced_table.as_str();
            if reference.trim().is_empty() {
                return Err(format!(
                    "foreign key {} on `{child_table}` has no resolvable referenced-table identity",
                    foreign_key.name
                ));
            }
            let reference_identity = target_drop_relation_identity(
                target_dialect,
                reference,
                target_database,
                target_schema,
            );
            if normalize_dialect(target_dialect) == "postgresql"
                && !reference.contains('.')
                && selected_tables.iter().any(|(identity, _)| {
                    identity.contains('.')
                        && identity.rsplit('.').next() == reference.rsplit('.').next()
                })
            {
                return Err(format!(
                    "Cannot verify whether foreign key {} on `{child_table}` references `{reference}` because the PostgreSQL relation identity is not schema-qualified; basename-only matches are not accepted",
                    foreign_key.name
                ));
            }
            let exact = selected_tables
                .iter()
                .filter(|(candidate, _)| candidate == &reference_identity)
                .cloned()
                .collect::<Vec<_>>();
            let basename_matches = if exact.is_empty() {
                selected_tables
                    .iter()
                    .filter(|(candidate, _)| {
                        if reference_identity.contains('.') && candidate.contains('.') {
                            return false;
                        }
                        candidate.rsplit('.').next() == reference_identity.rsplit('.').next()
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            match exact.as_slice() {
                [] if !basename_matches.is_empty() => {
                    return Err(format!(
                        "foreign key {} references `{reference}`, which only matches selected target-only tables by basename ({})",
                        foreign_key.name,
                        basename_matches
                            .iter()
                            .map(|(identity, _)| identity.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                [] => {}
                [(referenced_table, referenced_operation)]
                    if referenced_table != &child_table && child_is_selected =>
                {
                    dependencies.push((
                        selected_child_operation.unwrap_or_default().to_string(),
                        referenced_operation.clone(),
                    ));
                }
                [(referenced_table, _)]
                    if referenced_table != &child_table
                        && selected_pair_tables.contains(&child_table) =>
                {
                    // The paired source/target table diff is selected too.
                    // Its DDL is planned before the target-only drops, so it
                    // can remove its FK before the referenced parent drops.
                }
                [(referenced_table, _)] if referenced_table != &child_table => {
                    return Err(format!(
                        "foreign key {} on unselected target table `{child_table}` references selected drop `{referenced_table}`; select the dependent table too or remove the foreign key before dropping the parent",
                        foreign_key.name
                    ));
                }
                [_] => {}
                _ => {
                    return Err(format!(
                        "foreign key {} references `{reference}`, which matches multiple selected target-only tables",
                        foreign_key.name
                    ));
                }
            }
        }
    }
    dependencies.sort();
    dependencies.dedup();
    Ok(dependencies)
}

fn resolve_snapshot_relation_identity(
    dialect: &str,
    table: &str,
    target_database: Option<&str>,
    target_schema: Option<&str>,
    catalog_identities: &[String],
) -> Result<String, String> {
    let requested = target_drop_relation_identity(dialect, table, target_database, target_schema);
    if catalog_identities
        .iter()
        .any(|identity| identity == &requested)
    {
        return Ok(requested);
    }

    if normalize_dialect(dialect) == "postgresql" && !table.contains('.') {
        let candidates = catalog_identities
            .iter()
            .filter(|identity| {
                identity.rsplit('.').next() == Some(table.trim())
                    && target_schema
                        .map(str::trim)
                        .filter(|schema| !schema.is_empty())
                        .map(|schema| identity.starts_with(&format!("{schema}.")))
                        .unwrap_or(true)
            })
            .collect::<Vec<_>>();
        return match candidates.as_slice() {
            [identity] => Ok((*identity).clone()),
            [] => Err(format!(
                "Target table `{table}` is absent from the complete target dependency snapshot"
            )),
            _ => Err(format!(
                "Target table `{table}` has an ambiguous PostgreSQL schema identity in the complete target dependency snapshot; select it with an explicit schema"
            )),
        };
    }

    Err(format!(
        "Target table `{table}` is absent from the complete target dependency snapshot"
    ))
}

pub(super) fn target_drop_relation_identity(
    dialect: &str,
    table: &str,
    target_database: Option<&str>,
    target_schema: Option<&str>,
) -> String {
    match normalize_dialect(dialect).as_str() {
        "mysql" => {
            let table = table.trim();
            if table.contains('.') {
                table.to_string()
            } else if let Some(database) = target_database.filter(|value| !value.trim().is_empty())
            {
                format!("{}.{}", database.trim(), table)
            } else {
                table.to_string()
            }
        }
        "postgresql" | "sqlserver" => {
            let table = table.trim();
            if table.contains('.') {
                table.to_string()
            } else if let Some(schema) = target_schema.filter(|value| !value.trim().is_empty()) {
                format!("{}.{}", schema.trim(), table)
            } else {
                table.to_string()
            }
        }
        _ => resolve_table_for_dialect(dialect, table),
    }
}

pub(super) fn render_target_only_tables(
    operations: &[super::super::operations::MigrationOperation],
    target_dialect: &str,
    statements: &mut Vec<PlanStatement>,
    requirements: &mut Vec<PlanRequirement>,
) {
    let initial_statement_count = statements.len();
    let initial_requirement_count = requirements.len();
    let Some(driver) = datazen_driver_api::create_driver(target_dialect) else {
        return;
    };
    let Some(renderer) =
        datazen_driver_api::LegacySchemaMigration::new(driver.as_ref()).migration_renderer()
    else {
        for operation in operations {
            requirements.push(PlanRequirement::Unsupported {
                operation: operation.key(),
                reason: format!(
                    "Driver {} does not expose schema migration rendering",
                    target_dialect
                ),
            });
        }
        return;
    };
    for operation in operations {
        match operation.render_with(renderer.as_ref()) {
            Ok(statement) => statements.push(PlanStatement {
                sql: statement.sql,
                risk: StatementRisk::Destructive,
                rollback_sql: statement.rollback_sql,
                summary: statement.summary,
                requires_transaction: false,
            }),
            Err(reason) => requirements.push(PlanRequirement::Unsupported {
                operation: operation.key(),
                reason,
            }),
        }
    }
    if requirements.len() > initial_requirement_count {
        statements.truncate(initial_statement_count);
    }
}
