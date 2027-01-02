//! Validate and plan selected user-defined type migrations.

use super::super::types::{normalize_dialect, PlanRequirement, SchemaDiffPlan};
use super::{
    catalog_pairs, collect_compat_object_operations, finish_object_plan, render_object_operations,
    unsupported_plan, with_registered_components, SchemaObjectSnapshot,
};
use datazen_driver_api::{
    validate_type_definition_with_identity, MigrationCapabilities, MigrationRenderer, ObjectKind,
};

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
    let (mut tables, operations, warnings) =
        collect_compat_object_operations(pairs.into_values(), allow_destructive, &mut requirements);
    tables.sort_unstable();
    tables.dedup();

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
        tables,
        source_dialect,
        target_dialect,
        statements,
        warnings,
        requirements,
    )
}
