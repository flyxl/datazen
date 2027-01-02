//! Validate and plan selected routine and trigger migrations.

use super::super::types::{normalize_dialect, PlanRequirement, SchemaDiffPlan};
use super::{
    catalog_pairs, collect_compat_object_operations, finish_object_plan, render_object_operations,
    unsupported_plan, with_registered_components, SchemaObjectSnapshot,
};
use datazen_driver_api::{
    validate_object_definition_with_identity, MigrationCapabilities, MigrationRenderer, ObjectKind,
};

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

    let pairs = catalog_pairs(
        source,
        target,
        "routine/trigger",
        SchemaObjectSnapshot::key,
        validate,
        &mut requirements,
    );
    let (tables, operations, warnings) =
        collect_compat_object_operations(pairs.into_values(), allow_destructive, &mut requirements);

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
