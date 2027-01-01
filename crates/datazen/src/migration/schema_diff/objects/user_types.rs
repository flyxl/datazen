//! Validate and plan selected user-defined type migrations.

use super::super::operations::MigrationOperation;
use super::super::types::{normalize_dialect, PlanRequirement, SchemaDiffPlan};
use super::{
    catalog_pairs, finish_object_plan, object_label, render_object_operations, unsupported_plan,
    with_registered_components, SchemaObjectSnapshot,
};
use datazen_driver_api::{
    validate_type_definition_with_identity, MigrationCapabilities, MigrationRenderer, ObjectKind,
};
use std::collections::BTreeSet;

/// Build a reviewed same-dialect migration plan for user-defined types.
/// Definitions are opaque driver-owned DDL; no cross-dialect translation is
/// attempted because enum/domain/composite/range semantics are not portable.
pub fn build_type_migration_plan(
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
        "type",
        build_type_migration_plan_with_components,
    )
}

pub fn build_type_migration_plan_with_components(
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
            "type",
            "User-defined type migration requires matching source and target dialects",
        );
    }

    let mut requirements = Vec::new();
    let mut warnings = Vec::new();
    let validate = |object: &SchemaObjectSnapshot, requirements: &mut Vec<PlanRequirement>| {
        if object.kind != ObjectKind::Type {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Only user-defined type objects are supported by this migration slice"
                    .into(),
            });
            return false;
        }
        if object.name.trim().is_empty() {
            requirements.push(PlanRequirement::Unsupported {
                operation: "type".into(),
                reason: "Type name must not be empty".into(),
            });
            return false;
        }
        if let Err(reason) = validate_type_definition_with_identity(
            &object.definition,
            object.schema.as_deref(),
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

    let pairs = catalog_pairs(
        source,
        target,
        "type",
        SchemaObjectSnapshot::key,
        validate,
        &mut requirements,
    );
    let mut tables = BTreeSet::new();
    let mut operations = Vec::new();
    for (source_object, target_object) in pairs.into_values() {
        let Some(object) = source_object.or(target_object) else {
            continue;
        };
        tables.insert(object_label(object));
        match (source_object, target_object) {
            (Some(desired), None) => match desired.as_migration_type() {
                Ok(type_definition) => {
                    operations.push(MigrationOperation::CreateType { type_definition })
                }
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: desired.name.clone(),
                    reason,
                }),
            },
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                match (current.as_migration_type(), desired.as_migration_type()) {
                    (Ok(current), Ok(desired)) => {
                        operations.push(MigrationOperation::ReplaceType { current, desired })
                    }
                    (Err(reason), _) | (_, Err(reason)) => {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: desired.name.clone(),
                            reason,
                        })
                    }
                }
            }
            (None, Some(current)) => match current.as_migration_type() {
                Ok(type_definition) => {
                    let operation = MigrationOperation::DropType { type_definition };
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

    let statements = render_object_operations(
        &operations,
        "type migration",
        &target_dialect,
        renderer,
        capabilities,
        &mut requirements,
        |_| Ok(()),
    );

    finish_object_plan(
        "type",
        tables.into_iter().collect(),
        source_dialect,
        target_dialect,
        statements,
        warnings,
        requirements,
    )
}
