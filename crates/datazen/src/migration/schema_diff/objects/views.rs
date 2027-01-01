//! Validate and plan selected view migrations.

use super::super::operations::MigrationOperation;
use super::super::types::{normalize_dialect, PlanRequirement, SchemaDiffPlan};
use super::{
    finish_object_plan, render_object_operations, unsupported_plan, with_registered_components,
    SchemaObjectSnapshot,
};
use datazen_driver_api::{
    validate_view_definition, MigrationCapabilities, MigrationRenderer, ObjectKind,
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
    with_registered_components(
        source,
        target,
        source_dialect,
        target_dialect,
        allow_destructive,
        "view",
        build_view_migration_plan_with_components,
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

    let statements = render_object_operations(
        &operations,
        "view migration",
        &target_dialect,
        renderer,
        capabilities,
        &mut requirements,
        |operation| match operation {
            MigrationOperation::CreateView { view } | MigrationOperation::DropView { view } => {
                validate_view_definition(&view.definition)
            }
            MigrationOperation::ReplaceView { current, desired } => {
                validate_view_definition(&current.definition)
                    .and(validate_view_definition(&desired.definition))
            }
            _ => Ok(()),
        },
    );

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

    finish_object_plan(
        "view",
        tables.into_iter().collect(),
        source_dialect,
        target_dialect,
        statements,
        warnings,
        requirements,
    )
}
