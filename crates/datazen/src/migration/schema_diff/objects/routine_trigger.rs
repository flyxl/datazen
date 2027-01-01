//! Validate and plan selected routine and trigger migrations.

use super::super::operations::MigrationOperation;
use super::super::types::{normalize_dialect, PlanRequirement, SchemaDiffPlan};
use super::{
    finish_object_plan, object_label, render_object_operations, unsupported_plan,
    with_registered_components, SchemaObjectSnapshot,
};
use datazen_driver_api::{
    validate_object_definition_with_identity, MigrationCapabilities, MigrationRenderer, ObjectKind,
};
use std::collections::{BTreeSet, HashMap};

/// Build a reviewed migration plan for PostgreSQL/MySQL routines and
/// triggers. The operation is intentionally same-dialect only: the source
/// DDL is opaque procedural SQL and the host cannot translate it safely.
pub fn build_routine_trigger_migration_plan(
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
    source_dialect: &str,
    target_dialect: &str,
    allow_destructive: bool,
) -> SchemaDiffPlan {
    with_registered_components(
        source,
        target,
        source_dialect,
        target_dialect,
        allow_destructive,
        "routine/trigger",
        build_routine_trigger_migration_plan_with_components,
    )
}

pub fn build_routine_trigger_migration_plan_with_components(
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
            "routine/trigger",
            "Routine and trigger migration requires matching source and target dialects",
        );
    }

    let mut requirements = Vec::new();
    let mut warnings = Vec::new();
    let mut source_by_key = HashMap::new();
    let mut target_by_key = HashMap::new();
    let valid_kind = |kind: ObjectKind| {
        matches!(
            kind,
            ObjectKind::Function | ObjectKind::Procedure | ObjectKind::Trigger
        )
    };
    let validate = |object: &SchemaObjectSnapshot, requirements: &mut Vec<PlanRequirement>| {
        if !valid_kind(object.kind) {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Only functions, procedures, and triggers are supported".into(),
            });
            return false;
        }
        if object.name.trim().is_empty() {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Schema object name must not be empty".into(),
            });
            return false;
        }
        if object.kind == ObjectKind::Trigger
            && object
                .target_name
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Trigger target relation is required".into(),
            });
            return false;
        }
        let signature = if matches!(object.kind, ObjectKind::Function | ObjectKind::Procedure) {
            object.signature.as_deref()
        } else {
            None
        };
        if let Err(reason) = validate_object_definition_with_identity(
            &object.definition,
            object.kind,
            &object.name,
            signature,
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
        if validate(object, &mut requirements) {
            if source_by_key.insert(object.key(), object).is_some() {
                requirements.push(PlanRequirement::Unsupported {
                    operation: object.name.clone(),
                    reason: "Source contains duplicate routine/trigger identities".into(),
                });
            }
        }
    }
    for object in target {
        if validate(object, &mut requirements) {
            if target_by_key.insert(object.key(), object).is_some() {
                requirements.push(PlanRequirement::Unsupported {
                    operation: object.name.clone(),
                    reason: "Target contains duplicate routine/trigger identities".into(),
                });
            }
        }
    }

    let mut keys = BTreeSet::new();
    keys.extend(source_by_key.keys().cloned());
    keys.extend(target_by_key.keys().cloned());
    let mut tables = Vec::new();
    let mut operations = Vec::new();
    for key in keys {
        let source_object = source_by_key.get(&key).copied();
        let target_object = target_by_key.get(&key).copied();
        let Some(object) = source_object.or(target_object) else {
            continue;
        };
        let label = object_label(object);
        tables.push(label);
        match (source_object, target_object) {
            (Some(desired), None) => match desired.kind {
                ObjectKind::Trigger => match desired.as_migration_trigger() {
                    Ok(trigger) => operations.push(MigrationOperation::CreateTrigger { trigger }),
                    Err(reason) => requirements.push(PlanRequirement::Unsupported {
                        operation: desired.name.clone(),
                        reason,
                    }),
                },
                ObjectKind::Function | ObjectKind::Procedure => {
                    match desired.as_migration_routine() {
                        Ok(routine) => {
                            operations.push(MigrationOperation::CreateRoutine { routine })
                        }
                        Err(reason) => requirements.push(PlanRequirement::Unsupported {
                            operation: desired.name.clone(),
                            reason,
                        }),
                    }
                }
                _ => requirements.push(PlanRequirement::Unsupported {
                    operation: desired.name.clone(),
                    reason: "Only functions, procedures, and triggers are supported".into(),
                }),
            },
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                match desired.kind {
                    ObjectKind::Trigger => match (
                        current.as_migration_trigger(),
                        desired.as_migration_trigger(),
                    ) {
                        (Ok(current), Ok(desired)) => {
                            operations.push(MigrationOperation::ReplaceTrigger { current, desired })
                        }
                        (Err(reason), _) | (_, Err(reason)) => {
                            requirements.push(PlanRequirement::Unsupported {
                                operation: desired.name.clone(),
                                reason,
                            })
                        }
                    },
                    ObjectKind::Function | ObjectKind::Procedure => match (
                        current.as_migration_routine(),
                        desired.as_migration_routine(),
                    ) {
                        (Ok(current), Ok(desired)) => {
                            operations.push(MigrationOperation::ReplaceRoutine { current, desired })
                        }
                        (Err(reason), _) | (_, Err(reason)) => {
                            requirements.push(PlanRequirement::Unsupported {
                                operation: desired.name.clone(),
                                reason,
                            })
                        }
                    },
                    _ => requirements.push(PlanRequirement::Unsupported {
                        operation: desired.name.clone(),
                        reason: "Only functions, procedures, and triggers are supported".into(),
                    }),
                }
            }
            (None, Some(current)) => {
                let operation = match current.kind {
                    ObjectKind::Trigger => current
                        .as_migration_trigger()
                        .map(|trigger| MigrationOperation::DropTrigger { trigger }),
                    ObjectKind::Function | ObjectKind::Procedure => current
                        .as_migration_routine()
                        .map(|routine| MigrationOperation::DropRoutine { routine }),
                    _ => Err("Only functions, procedures, and triggers are supported".into()),
                };
                match operation {
                    Ok(operation) if allow_destructive => operations.push(operation),
                    Ok(operation) => {
                        warnings.push(format!("Skipped destructive operation {}", operation.key()))
                    }
                    Err(reason) => requirements.push(PlanRequirement::Unsupported {
                        operation: current.name.clone(),
                        reason,
                    }),
                }
            }
            _ => {}
        }
    }

    let statements = render_object_operations(
        &operations,
        "routine/trigger migration",
        &target_dialect,
        renderer,
        capabilities,
        &mut requirements,
        |_| Ok(()),
    );

    finish_object_plan(
        "routine/trigger",
        tables,
        source_dialect,
        target_dialect,
        statements,
        warnings,
        requirements,
    )
}
