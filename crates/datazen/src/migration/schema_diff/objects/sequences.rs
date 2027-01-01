//! Validate and plan selected sequence migrations.

use super::{object_label, order_object_operations, unsupported_plan, SchemaObjectSnapshot};
use super::super::operations::MigrationOperation;
use super::super::types::{
    normalize_dialect, rendered_risk, PlanRequirement, PlanStatement, RollbackCompleteness,
    SchemaDiffPlan,
};
use datazen_driver_api::{
    validate_sequence_definition_with_identity, MigrationCapabilities, MigrationRenderer,
    ObjectKind, SchemaMigration,
};
use std::collections::{BTreeSet, HashMap};

/// Build a reviewed same-dialect migration plan for PostgreSQL sequences.
/// Sequence definitions are returned by the driver catalog command and are
/// validated again here; the host never accepts client-supplied DDL.
pub fn build_sequence_migration_plan(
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
            "sequence",
            format!("No registered driver for target database: {target_dialect}"),
        );
    };
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());
    let Some(renderer) = migration.migration_renderer() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "sequence",
            format!("Driver {target_dialect} does not expose schema migration rendering"),
        );
    };
    let Some(capabilities) = migration.migration_capabilities() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "sequence",
            format!("Driver {target_dialect} does not expose schema migration capabilities"),
        );
    };
    build_sequence_migration_plan_with_components(
        source,
        target,
        source_dialect,
        &target_dialect,
        allow_destructive,
        renderer.as_ref(),
        capabilities.as_ref(),
    )
}

pub fn build_sequence_migration_plan_with_components(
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
    if source_dialect != target_dialect {
        return unsupported_plan(
            &source_dialect,
            &target_dialect,
            Vec::new(),
            "sequence",
            "Sequence migration requires matching source and target dialects",
        );
    }

    let mut requirements = Vec::new();
    let mut warnings = Vec::new();
    let mut source_by_key = HashMap::new();
    let mut target_by_key = HashMap::new();
    let validate = |object: &SchemaObjectSnapshot, requirements: &mut Vec<PlanRequirement>| {
        if object.kind != ObjectKind::Sequence {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Only sequence objects are supported by this migration slice".into(),
            });
            return false;
        }
        let Some(schema) = object.schema.as_deref().filter(|value| !value.is_empty()) else {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "PostgreSQL sequence schema-qualified identity is required".into(),
            });
            return false;
        };
        if let Err(reason) = validate_sequence_definition_with_identity(
            &object.definition,
            Some(schema),
            &object.name,
        ) {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason,
            });
            return false;
        }
        true
    };

    for object in source {
        if validate(object, &mut requirements)
            && source_by_key.insert(object.key(), object).is_some()
        {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Source contains duplicate sequence identities".into(),
            });
        }
    }
    for object in target {
        if validate(object, &mut requirements)
            && target_by_key.insert(object.key(), object).is_some()
        {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Target contains duplicate sequence identities".into(),
            });
        }
    }

    let mut keys = BTreeSet::new();
    keys.extend(source_by_key.keys().cloned());
    keys.extend(target_by_key.keys().cloned());
    let mut tables = BTreeSet::new();
    let mut operations = Vec::new();
    for key in keys {
        let source_object = source_by_key.get(&key).copied();
        let target_object = target_by_key.get(&key).copied();
        let Some(object) = source_object.or(target_object) else {
            continue;
        };
        tables.insert(object_label(object));
        match (source_object, target_object) {
            (Some(desired), None) => match desired.as_migration_sequence() {
                Ok(sequence) => operations.push(MigrationOperation::CreateSequence { sequence }),
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: desired.name.clone(),
                    reason,
                }),
            },
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                match (
                    current.as_migration_sequence(),
                    desired.as_migration_sequence(),
                ) {
                    (Ok(current), Ok(desired)) => {
                        operations.push(MigrationOperation::ReplaceSequence { current, desired })
                    }
                    (Err(reason), _) | (_, Err(reason)) => {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: desired.name.clone(),
                            reason,
                        })
                    }
                }
            }
            (None, Some(current)) => match current.as_migration_sequence() {
                Ok(sequence) => {
                    let operation = MigrationOperation::DropSequence { sequence };
                    if allow_destructive {
                        operations.push(operation);
                    } else {
                        warnings.push(format!("Skipped destructive operation {}", operation.key()));
                    }
                }
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: current.name.clone(),
                    reason,
                }),
            },
            _ => {}
        }
    }

    let operations = order_object_operations(&operations, "sequence migration", &mut requirements);
    let mut statements = Vec::new();
    for operation in operations {
        let key = operation.key();
        let driver_operation = operation.to_driver_api();
        if !capabilities.supports(&driver_operation) {
            requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason: format!("Operation is not supported by {target_dialect}"),
            });
            continue;
        }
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
    let missing = statements
        .iter()
        .filter(|statement| statement.rollback_sql.is_none())
        .map(|statement| statement.summary.clone())
        .collect::<Vec<_>>();
    SchemaDiffPlan {
        plan_id: None,
        table: tables.first().cloned().unwrap_or_else(|| "sequence".into()),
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
