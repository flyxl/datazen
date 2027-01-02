//! Schema object migration planning.
//!
//! Definitions remain driver-owned DDL; this layer compares identities,
//! applies safety gates, and asks the target renderer for statements.

mod routine_trigger;
mod sequences;
mod user_types;
mod views;

use super::object_identity::{SchemaObjectIdentity, SequenceDependencyUsage};
use super::operations::MigrationOperation;
use super::types::{
    normalize_dialect, rendered_risk, PlanRequirement, PlanStatement, RollbackCompleteness,
    SchemaDiffPlan,
};
use datazen_driver_api::{
    MigrationCapabilities, MigrationRenderer, MigrationRoutine, MigrationSequence,
    MigrationTrigger, MigrationType, MigrationView, MySqlViewMetadata, ObjectKind, SchemaMigration,
};

use std::collections::BTreeMap;

pub use routine_trigger::{
    build_routine_trigger_migration_plan, build_routine_trigger_migration_plan_with_components,
};
pub use sequences::{build_sequence_migration_plan, build_sequence_migration_plan_with_components};
pub use user_types::{build_type_migration_plan, build_type_migration_plan_with_components};
pub use views::{build_view_migration_plan, build_view_migration_plan_with_components};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaObjectSnapshot {
    pub kind: ObjectKind,
    pub schema: Option<String>,
    pub name: String,
    pub signature: Option<String>,
    pub target_schema: Option<String>,
    pub target_name: Option<String>,
    /// Query body without the `CREATE VIEW ... AS` wrapper.
    pub definition: String,
    /// `Some` means the driver supplied a complete structured dependency set.
    /// `None` means dependencies are opaque and a unified deploy must block.
    pub dependencies: Option<Vec<SchemaObjectIdentity>>,
    /// Structured sequence usage metadata retained for ownership split and
    /// source-object stale validation.
    pub sequence_dependency_usages: Option<Vec<SequenceDependencyUsage>>,
    /// Creation-semantic metadata for MySQL views. Missing metadata blocks
    /// cross-database view mapping because rendering preserves only the body.
    pub mysql_view_metadata: Option<MySqlViewMetadata>,
}

impl SchemaObjectSnapshot {
    pub fn view(schema: Option<&str>, name: &str, definition: &str) -> Self {
        Self {
            kind: ObjectKind::View,
            schema: schema.map(str::to_owned),
            name: name.to_owned(),
            signature: None,
            target_schema: None,
            target_name: None,
            definition: definition.to_owned(),
            dependencies: None,
            sequence_dependency_usages: None,
            mysql_view_metadata: None,
        }
    }

    pub fn routine(
        kind: ObjectKind,
        schema: Option<&str>,
        name: &str,
        signature: Option<&str>,
        definition: &str,
    ) -> Self {
        Self {
            kind,
            schema: schema.map(str::to_owned),
            name: name.to_owned(),
            signature: signature.map(str::to_owned),
            target_schema: None,
            target_name: None,
            definition: definition.to_owned(),
            dependencies: None,
            sequence_dependency_usages: None,
            mysql_view_metadata: None,
        }
    }

    pub fn trigger(
        schema: Option<&str>,
        name: &str,
        target_schema: Option<&str>,
        target_name: &str,
        definition: &str,
    ) -> Self {
        Self {
            kind: ObjectKind::Trigger,
            schema: schema.map(str::to_owned),
            name: name.to_owned(),
            signature: None,
            target_schema: target_schema.map(str::to_owned),
            target_name: Some(target_name.to_owned()),
            definition: definition.to_owned(),
            dependencies: None,
            sequence_dependency_usages: None,
            mysql_view_metadata: None,
        }
    }

    pub fn sequence(schema: Option<&str>, name: &str, definition: &str) -> Self {
        Self {
            kind: ObjectKind::Sequence,
            schema: schema.map(str::to_owned),
            name: name.to_owned(),
            signature: None,
            target_schema: None,
            target_name: None,
            definition: definition.to_owned(),
            dependencies: None,
            sequence_dependency_usages: None,
            mysql_view_metadata: None,
        }
    }

    pub fn type_definition(schema: Option<&str>, name: &str, definition: &str) -> Self {
        Self {
            kind: ObjectKind::Type,
            schema: schema.map(str::to_owned),
            name: name.to_owned(),
            signature: None,
            target_schema: None,
            target_name: None,
            definition: definition.to_owned(),
            dependencies: None,
            sequence_dependency_usages: None,
            mysql_view_metadata: None,
        }
    }

    pub fn with_dependencies(mut self, dependencies: Vec<SchemaObjectIdentity>) -> Self {
        self.dependencies = Some(dependencies);
        self
    }

    pub fn with_mysql_view_metadata(mut self, metadata: MySqlViewMetadata) -> Self {
        self.mysql_view_metadata = Some(metadata);
        self
    }

    pub fn with_sequence_dependency_usages(mut self, usages: Vec<SequenceDependencyUsage>) -> Self {
        self.sequence_dependency_usages = Some(usages);
        self
    }

    pub fn identity(&self) -> SchemaObjectIdentity {
        SchemaObjectIdentity {
            kind: self.kind,
            schema: self.schema.clone(),
            name: self.name.clone(),
            signature: self.signature.clone(),
            target_schema: self.target_schema.clone(),
            target_name: self.target_name.clone(),
        }
    }

    fn key(
        &self,
    ) -> (
        Option<&str>,
        &str,
        Option<&str>,
        Option<&str>,
        Option<&str>,
        ObjectKind,
    ) {
        (
            self.schema.as_deref(),
            self.name.as_str(),
            self.signature.as_deref(),
            self.target_schema.as_deref(),
            self.target_name.as_deref(),
            self.kind,
        )
    }

    pub(super) fn as_migration_view(&self) -> MigrationView {
        MigrationView {
            schema: self.schema.clone(),
            name: self.name.clone(),
            definition: self.definition.clone(),
        }
    }

    pub(super) fn as_migration_routine(&self) -> Result<MigrationRoutine, String> {
        if !matches!(self.kind, ObjectKind::Function | ObjectKind::Procedure) {
            return Err("schema object is not a routine".into());
        }
        Ok(MigrationRoutine {
            kind: self.kind,
            schema: self.schema.clone(),
            name: self.name.clone(),
            signature: self.signature.clone(),
            definition: self.definition.clone(),
        })
    }

    pub(super) fn as_migration_trigger(&self) -> Result<MigrationTrigger, String> {
        if self.kind != ObjectKind::Trigger {
            return Err("schema object is not a trigger".into());
        }
        Ok(MigrationTrigger {
            schema: self.schema.clone(),
            name: self.name.clone(),
            target_schema: self.target_schema.clone(),
            target_name: self
                .target_name
                .clone()
                .ok_or("trigger target relation is missing")?,
            definition: self.definition.clone(),
        })
    }

    pub(super) fn as_migration_sequence(&self) -> Result<MigrationSequence, String> {
        if self.kind != ObjectKind::Sequence {
            return Err("schema object is not a sequence".into());
        }
        Ok(MigrationSequence {
            schema: self.schema.clone(),
            name: self.name.clone(),
            definition: self.definition.clone(),
        })
    }

    pub(super) fn as_migration_type(&self) -> Result<MigrationType, String> {
        if self.kind != ObjectKind::Type {
            return Err("schema object is not a user-defined type".into());
        }
        Ok(MigrationType {
            schema: self.schema.clone(),
            name: self.name.clone(),
            definition: self.definition.clone(),
        })
    }
}

fn unsupported_plan(
    source_dialect: &str,
    target_dialect: &str,
    tables: Vec<String>,
    operation: impl Into<String>,
    reason: impl Into<String>,
) -> SchemaDiffPlan {
    let operation = operation.into();
    SchemaDiffPlan {
        plan_id: None,
        table: tables.first().cloned().unwrap_or_else(|| operation.clone()),
        tables,
        source_dialect: normalize_dialect(source_dialect),
        target_dialect: normalize_dialect(target_dialect),
        same_dialect: normalize_dialect(source_dialect) == normalize_dialect(target_dialect),
        statements: Vec::new(),
        warnings: Vec::new(),
        requirements: vec![PlanRequirement::Unsupported {
            operation,
            reason: reason.into(),
        }],
        rollback_completeness: RollbackCompleteness {
            complete: true,
            missing: Vec::new(),
        },
        type_suggestions: Vec::new(),
        expected_target_schemas: Vec::new(),
    }
}

/// Pair the selected catalog entries in exact key order while borrowing identity
/// fields from their authoritative snapshots. Visit source before target and
/// retain the last duplicate on each side, as the original map inserts did.
fn catalog_pairs<'a, K: Ord>(
    source: &'a [SchemaObjectSnapshot],
    target: &'a [SchemaObjectSnapshot],
    object_kind: &str,
    identity: impl Fn(&'a SchemaObjectSnapshot) -> K,
    validate: impl Fn(&SchemaObjectSnapshot, &mut Vec<PlanRequirement>) -> bool,
    requirements: &mut Vec<PlanRequirement>,
) -> BTreeMap<
    K,
    (
        Option<&'a SchemaObjectSnapshot>,
        Option<&'a SchemaObjectSnapshot>,
    ),
> {
    let mut pairs = BTreeMap::new();
    for (objects, is_source, side) in [(source, true, "Source"), (target, false, "Target")] {
        for object in objects {
            if !validate(object, requirements) {
                continue;
            }
            let (desired, current) = pairs.entry(identity(object)).or_insert((None, None));
            let slot = if is_source { desired } else { current };
            if slot.replace(object).is_some() {
                requirements.push(PlanRequirement::Unsupported {
                    operation: object.name.clone(),
                    reason: format!("{side} contains duplicate {object_kind} identities"),
                });
            }
        }
    }
    pairs
}

/// Resolve registered target components in the same order for every object planner.
/// Keep the driver alive for the duration of the planning callback.
fn with_registered_components(
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
    source_dialect: &str,
    target_dialect: &str,
    allow_destructive: bool,
    object_kind: &str,
    build: fn(
        &[SchemaObjectSnapshot],
        &[SchemaObjectSnapshot],
        &str,
        &str,
        bool,
        &dyn MigrationRenderer,
        &dyn MigrationCapabilities,
    ) -> SchemaDiffPlan,
) -> SchemaDiffPlan {
    let target_dialect = normalize_dialect(target_dialect);
    let Some(driver) = datazen_driver_api::create_driver(&target_dialect) else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            object_kind,
            format!("No registered driver for target database: {target_dialect}"),
        );
    };
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());
    let Some(renderer) = migration.migration_renderer() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            object_kind,
            format!("Driver {target_dialect} does not expose schema migration rendering"),
        );
    };
    let Some(capabilities) = migration.migration_capabilities() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            object_kind,
            format!("Driver {target_dialect} does not expose schema migration capabilities"),
        );
    };
    build(
        source,
        target,
        source_dialect,
        &target_dialect,
        allow_destructive,
        renderer.as_ref(),
        capabilities.as_ref(),
    )
}

fn order_object_operations(
    operations: &[MigrationOperation],
    object_scope: &str,
    requirements: &mut Vec<PlanRequirement>,
) -> Vec<MigrationOperation> {
    match super::dependencies::try_resolve_dependencies(operations) {
        Ok(ordered) => ordered,
        Err(reason) => {
            requirements.push(PlanRequirement::Unsupported {
                operation: object_scope.to_owned(),
                reason: format!("Could not determine a safe operation order: {reason}"),
            });
            Vec::new()
        }
    }
}

/// Run the object-specific validation before capability checks and rendering.
/// Reuse the same driver operation for both consumers instead of cloning its
/// DDL into two separately converted operations.
fn render_object_operations(
    operations: &[MigrationOperation],
    scope: &str,
    target_dialect: &str,
    renderer: &dyn MigrationRenderer,
    capabilities: &dyn MigrationCapabilities,
    requirements: &mut Vec<PlanRequirement>,
    validate: impl Fn(&MigrationOperation) -> Result<(), String>,
) -> Vec<PlanStatement> {
    let operations = order_object_operations(operations, scope, requirements);
    let mut statements = Vec::new();
    for operation in operations {
        let key = operation.key();
        if let Err(reason) = validate(&operation) {
            requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason,
            });
            continue;
        }
        let driver_operation = operation.to_driver_api();
        if !capabilities.supports(&driver_operation) {
            requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason: format!("Operation is not supported by {target_dialect}"),
            });
            continue;
        }
        match renderer.render(&driver_operation) {
            Ok(statement) => statements.push(PlanStatement {
                sql: statement.sql,
                risk: rendered_risk(statement.risk),
                rollback_sql: statement.rollback_sql,
                summary: statement.summary,
                requires_transaction: false,
            }),
            Err(reason) => requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason,
            }),
        }
    }
    statements
}

fn finish_object_plan(
    object_kind: &str,
    tables: Vec<String>,
    source_dialect: String,
    target_dialect: String,
    statements: Vec<PlanStatement>,
    warnings: Vec<String>,
    requirements: Vec<PlanRequirement>,
) -> SchemaDiffPlan {
    let missing = statements
        .iter()
        .filter(|statement| statement.rollback_sql.is_none())
        .map(|statement| statement.summary.clone())
        .collect::<Vec<_>>();
    SchemaDiffPlan {
        plan_id: None,
        table: tables
            .first()
            .cloned()
            .unwrap_or_else(|| object_kind.into()),
        tables,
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

fn object_label(object: &SchemaObjectSnapshot) -> String {
    let schema = object.schema.as_deref().filter(|value| !value.is_empty());
    match object.kind {
        ObjectKind::Function | ObjectKind::Procedure => format!(
            "{}:{}:{}:{}",
            object.kind.as_str(),
            schema.unwrap_or_default(),
            object.name,
            object.signature.as_deref().unwrap_or_default()
        ),
        ObjectKind::Trigger => format!(
            "trigger:{}:{}:{}:{}",
            schema.unwrap_or_default(),
            object.name,
            object.target_schema.as_deref().unwrap_or_default(),
            object.target_name.as_deref().unwrap_or_default()
        ),
        ObjectKind::Sequence => format!("sequence:{}:{}", schema.unwrap_or_default(), object.name),
        ObjectKind::Type => format!("type:{}:{}", schema.unwrap_or_default(), object.name),
        _ => object.name.clone(),
    }
}

pub(super) fn create_operation(object: &SchemaObjectSnapshot) -> Result<MigrationOperation, String> {
    match object.kind {
        ObjectKind::View => Ok(MigrationOperation::CreateView {
            view: object.as_migration_view(),
        }),
        ObjectKind::Function | ObjectKind::Procedure => Ok(MigrationOperation::CreateRoutine {
            routine: object.as_migration_routine()?,
        }),
        ObjectKind::Trigger => Ok(MigrationOperation::CreateTrigger {
            trigger: object.as_migration_trigger()?,
        }),
        ObjectKind::Sequence => Ok(MigrationOperation::CreateSequence {
            sequence: object.as_migration_sequence()?,
        }),
        ObjectKind::Type => Ok(MigrationOperation::CreateType {
            type_definition: object.as_migration_type()?,
        }),
        ObjectKind::Table => Err("Tables must be supplied as table schema snapshots".into()),
    }
}

pub(super) fn replace_operation(
    current: &SchemaObjectSnapshot,
    desired: &SchemaObjectSnapshot,
) -> Result<MigrationOperation, String> {
    Ok(match desired.kind {
        ObjectKind::View => MigrationOperation::ReplaceView {
            current: current.as_migration_view(),
            desired: desired.as_migration_view(),
        },
        ObjectKind::Function | ObjectKind::Procedure => MigrationOperation::ReplaceRoutine {
            current: current.as_migration_routine()?,
            desired: desired.as_migration_routine()?,
        },
        ObjectKind::Trigger => MigrationOperation::ReplaceTrigger {
            current: current.as_migration_trigger()?,
            desired: desired.as_migration_trigger()?,
        },
        ObjectKind::Sequence => MigrationOperation::ReplaceSequence {
            current: current.as_migration_sequence()?,
            desired: desired.as_migration_sequence()?,
        },
        ObjectKind::Type => MigrationOperation::ReplaceType {
            current: current.as_migration_type()?,
            desired: desired.as_migration_type()?,
        },
        ObjectKind::Table => return Err("Tables must be supplied as table schema snapshots".into()),
    })
}

pub(super) fn drop_operation(object: &SchemaObjectSnapshot) -> Result<MigrationOperation, String> {
    match object.kind {
        ObjectKind::View => Ok(MigrationOperation::DropView {
            view: object.as_migration_view(),
        }),
        ObjectKind::Function | ObjectKind::Procedure => Ok(MigrationOperation::DropRoutine {
            routine: object.as_migration_routine()?,
        }),
        ObjectKind::Trigger => Ok(MigrationOperation::DropTrigger {
            trigger: object.as_migration_trigger()?,
        }),
        ObjectKind::Sequence => Ok(MigrationOperation::DropSequence {
            sequence: object.as_migration_sequence()?,
        }),
        ObjectKind::Type => Ok(MigrationOperation::DropType {
            type_definition: object.as_migration_type()?,
        }),
        ObjectKind::Table => Err("Tables must be supplied as table schema snapshots".into()),
    }
}

fn collect_compat_object_operations<'a>(
    pairs: impl IntoIterator<
        Item = (
            Option<&'a SchemaObjectSnapshot>,
            Option<&'a SchemaObjectSnapshot>,
        ),
    >,
    allow_destructive: bool,
    requirements: &mut Vec<PlanRequirement>,
) -> (Vec<String>, Vec<MigrationOperation>, Vec<String>) {
    let mut tables = Vec::new();
    let mut operations = Vec::new();
    let mut warnings = Vec::new();
    for (desired, current) in pairs {
        let Some(object) = desired.or(current) else {
            continue;
        };
        tables.push(object_label(object));
        let operation = match (desired, current) {
            (Some(desired), None) => create_operation(desired),
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                replace_operation(current, desired)
            }
            (None, Some(current)) => match drop_operation(current) {
                Ok(operation) if !allow_destructive => {
                    warnings.push(format!("Skipped destructive operation {}", operation.key()));
                    continue;
                }
                other => other,
            },
            _ => continue,
        };
        match operation {
            Ok(operation) => operations.push(operation),
            Err(reason) => requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason,
            }),
        }
    }
    (tables, operations, warnings)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod compat_collection_tests;
