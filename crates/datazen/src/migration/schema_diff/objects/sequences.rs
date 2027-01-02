//! Validate and plan selected sequence migrations.

use super::super::types::{normalize_dialect, PlanRequirement, SchemaDiffPlan};
use super::{
    catalog_pairs, collect_compat_object_operations, finish_object_plan, render_object_operations,
    unsupported_plan, with_registered_components, SchemaObjectSnapshot,
};
use datazen_driver_api::{
    validate_sequence_definition_with_identity, MigrationCapabilities, MigrationRenderer,
    ObjectKind,
};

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
    with_registered_components(
        source,
        target,
        source_dialect,
        target_dialect,
        allow_destructive,
        "sequence",
        build_sequence_migration_plan_with_components,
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

    let pairs = catalog_pairs(
        source,
        target,
        "sequence",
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
        "sequence migration",
        &target_dialect,
        renderer,
        capabilities,
        &mut requirements,
        |_| Ok(()),
    );

    finish_object_plan(
        "sequence",
        tables,
        source_dialect,
        target_dialect,
        statements,
        warnings,
        requirements,
    )
}
