//! Validate and plan selected view migrations.

use super::{order_object_operations, unsupported_plan, SchemaObjectSnapshot};
use super::super::operations::MigrationOperation;
use super::super::types::{
    normalize_dialect, rendered_risk, PlanRequirement, PlanStatement, RollbackCompleteness,
    SchemaDiffPlan,
};
use datazen_driver_api::{
    validate_view_definition, MigrationCapabilities, MigrationRenderer,
    ObjectKind, SchemaMigration,
};
use std::collections::{BTreeSet, HashMap};

/// Build a reviewed-plan-compatible migration plan for selected views.
///
/// Source and target must be the same normalized dialect. The source DDL is
/// metadata, but cross-family SQL cannot be translated safely without a
/// driver-owned view dependency/type contract, so this function fails closed.
pub fn build_view_migration_plan(
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
    source_dialect: &str,
    target_dialect: &str,
    allow_destructive: bool,
) -> SchemaDiffPlan {
    let target_dialect = normalize_dialect(target_dialect);
    let Some(driver) = datazen_driver_api::create_driver(&target_dialect) else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "view",
            format!("No registered driver for target database: {target_dialect}"),
        );
    };
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());
    let Some(renderer) = migration.migration_renderer() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "view",
            format!("Driver {target_dialect} does not expose schema migration rendering"),
        );
    };
    let Some(capabilities) = migration.migration_capabilities() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "view",
            format!("Driver {target_dialect} does not expose schema migration capabilities"),
        );
    };
    build_view_migration_plan_with_components(
        source,
        target,
        source_dialect,
        &target_dialect,
        allow_destructive,
        renderer.as_ref(),
        capabilities.as_ref(),
    )
}

/// Component form used by host tests and driver-specific acceptance tests.
pub fn build_view_migration_plan_with_components(
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
    source_dialect: &str,
    target_dialect: &str,
    allow_destructive: bool,
    renderer: &dyn MigrationRenderer,
    capabilities: &dyn MigrationCapabilities,
) -> SchemaDiffPlan {
    let source_dialect = normalize_dialect(source_dialect);
    let target_dialect = normalize_dialect(target_dialect);
    let mut tables = BTreeSet::new();
    let mut requirements = Vec::new();
    let mut warnings = Vec::new();

    if source_dialect != target_dialect {
        return unsupported_plan(
            &source_dialect,
            &target_dialect,
            Vec::new(),
            "view",
            "View migration requires matching source and target dialects",
        );
    }

    let mut source_by_key = HashMap::new();
    for object in source {
        if object.kind != ObjectKind::View {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Only view objects are supported by this migration slice".into(),
            });
            continue;
        }
        if object.name.trim().is_empty() {
            requirements.push(PlanRequirement::Unsupported {
                operation: "view".into(),
                reason: "View name must not be empty".into(),
            });
            continue;
        }
        let key = (object.schema.clone(), object.name.clone());
        if source_by_key.insert(key, object).is_some() {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Source contains duplicate view identities".into(),
            });
        }
    }

    let mut target_by_key = HashMap::new();
    for object in target {
        if object.kind != ObjectKind::View {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Only view objects are supported by this migration slice".into(),
            });
            continue;
        }
        if object.name.trim().is_empty() {
            requirements.push(PlanRequirement::Unsupported {
                operation: "view".into(),
                reason: "View name must not be empty".into(),
            });
            continue;
        }
        let key = (object.schema.clone(), object.name.clone());
        if target_by_key.insert(key, object).is_some() {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Target contains duplicate view identities".into(),
            });
        }
    }

    let mut operations = Vec::new();
    let mut keys = BTreeSet::new();
    keys.extend(source_by_key.keys().cloned());
    keys.extend(target_by_key.keys().cloned());
    for (schema, name) in keys {
        let display = schema
            .as_deref()
            .map(|schema| format!("{schema}.{name}"))
            .unwrap_or_else(|| name.clone());
        tables.insert(display);
        match (
            source_by_key.get(&(schema.clone(), name.clone())),
            target_by_key.get(&(schema, name)),
        ) {
            (Some(desired), None) => operations.push(MigrationOperation::CreateView {
                view: desired.as_migration_view(),
            }),
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                operations.push(MigrationOperation::ReplaceView {
                    current: current.as_migration_view(),
                    desired: desired.as_migration_view(),
                });
            }
            (None, Some(current)) => {
                let operation = MigrationOperation::DropView {
                    view: current.as_migration_view(),
                };
                if allow_destructive {
                    operations.push(operation);
                } else {
                    warnings.push(format!("Skipped destructive operation {}", operation.key()));
                }
            }
            _ => {}
        }
    }

    let operations = order_object_operations(&operations, "view migration", &mut requirements);
    let mut statements = Vec::new();
    for operation in operations {
        let key = operation.key();
        let definition_validation = match &operation {
            MigrationOperation::CreateView { view } | MigrationOperation::DropView { view } => {
                validate_view_definition(&view.definition)
            }
            MigrationOperation::ReplaceView { current, desired } => {
                validate_view_definition(&current.definition)
                    .and(validate_view_definition(&desired.definition))
            }
            _ => Ok(()),
        };
        if let Err(reason) = definition_validation {
            requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason,
            });
            continue;
        }
        if !capabilities.supports(&operation.to_driver_api()) {
            requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason: format!("Operation is not supported by {target_dialect}"),
            });
            continue;
        }
        let driver_operation = operation.to_driver_api();
        match renderer.render(&driver_operation) {
            Ok(statement) => {
                let risk = rendered_risk(statement.risk);
                statements.push(PlanStatement {
                    sql: statement.sql,
                    risk,
                    rollback_sql: statement.rollback_sql,
                    summary: statement.summary,
                    requires_transaction: false,
                });
            }
            Err(reason) => requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason,
            }),
        }
    }

    // Validate all source/target definitions even when no operation is emitted
    // (for example an unchanged view). Invalid metadata must not silently
    // become a successful migration plan.
    for object in source.iter().chain(target.iter()) {
        if object.kind == ObjectKind::View {
            if let Err(reason) = validate_view_definition(&object.definition) {
                requirements.push(PlanRequirement::Unsupported {
                    operation: object.name.clone(),
                    reason,
                });
            }
        }
    }

    let missing = statements
        .iter()
        .filter(|statement| statement.rollback_sql.is_none())
        .map(|statement| statement.summary.clone())
        .collect::<Vec<_>>();
    SchemaDiffPlan {
        plan_id: None,
        table: tables.first().cloned().unwrap_or_else(|| "view".into()),
        tables: tables.into_iter().collect(),
        source_dialect,
        target_dialect,
        same_dialect: true,
        statements,
        warnings,
        requirements,
        rollback_completeness: RollbackCompleteness {
            complete: missing.is_empty(),
            missing,
        },
        type_suggestions: Vec::new(),
        expected_target_schemas: Vec::new(),
    }
}
