//! Schema object migration planning.
//!
//! Schema object migration planning. Definitions remain driver-owned DDL; the
//! host only compares identities, applies safety gates, and asks the target
//! renderer for statements.

use super::object_identity::{SchemaObjectIdentity, SequenceDependencyUsage};
use super::operations::MigrationOperation;
use super::types::{
    normalize_dialect, PlanRequirement, PlanStatement, RollbackCompleteness, SchemaDiffPlan,
    StatementRisk,
};
use datazen_driver_api::{
    validate_object_definition_with_identity, validate_sequence_definition_with_identity,
    validate_type_definition_with_identity, validate_view_definition, MigrationCapabilities,
    MigrationRenderer, MigrationRoutine, MigrationSequence, MigrationTrigger, MigrationType,
    MigrationView, MySqlViewMetadata, ObjectKind, SchemaMigration,
};
use std::collections::{BTreeSet, HashMap};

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

    pub(super) fn key(
        &self,
    ) -> (
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        ObjectKind,
    ) {
        (
            self.schema.clone(),
            self.name.clone(),
            self.signature.clone(),
            self.target_schema.clone(),
            self.target_name.clone(),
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
                let risk = match statement.risk {
                    datazen_driver_api::MigrationRisk::Additive => StatementRisk::Additive,
                    datazen_driver_api::MigrationRisk::Rewrite => StatementRisk::Rewrite,
                    datazen_driver_api::MigrationRisk::Destructive => StatementRisk::Destructive,
                };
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
    let target_dialect = normalize_dialect(target_dialect);
    let Some(driver) = datazen_driver_api::create_driver(&target_dialect) else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "routine/trigger",
            format!("No registered driver for target database: {target_dialect}"),
        );
    };
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());
    let Some(renderer) = migration.migration_renderer() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "routine/trigger",
            format!("Driver {target_dialect} does not expose schema migration rendering"),
        );
    };
    let Some(capabilities) = migration.migration_capabilities() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "routine/trigger",
            format!("Driver {target_dialect} does not expose schema migration capabilities"),
        );
    };
    build_routine_trigger_migration_plan_with_components(
        source,
        target,
        source_dialect,
        &target_dialect,
        allow_destructive,
        renderer.as_ref(),
        capabilities.as_ref(),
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

    let operations =
        order_object_operations(&operations, "routine/trigger migration", &mut requirements);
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
                let risk = match statement.risk {
                    datazen_driver_api::MigrationRisk::Additive => StatementRisk::Additive,
                    datazen_driver_api::MigrationRisk::Rewrite => StatementRisk::Rewrite,
                    datazen_driver_api::MigrationRisk::Destructive => StatementRisk::Destructive,
                };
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
        table: tables
            .first()
            .cloned()
            .unwrap_or_else(|| "routine/trigger".into()),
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
                let risk = match statement.risk {
                    datazen_driver_api::MigrationRisk::Additive => StatementRisk::Additive,
                    datazen_driver_api::MigrationRisk::Rewrite => StatementRisk::Rewrite,
                    datazen_driver_api::MigrationRisk::Destructive => StatementRisk::Destructive,
                };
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
    let target_dialect = normalize_dialect(target_dialect);
    let Some(driver) = datazen_driver_api::create_driver(&target_dialect) else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "type",
            format!("No registered driver for target database: {target_dialect}"),
        );
    };
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());
    let Some(renderer) = migration.migration_renderer() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "type",
            format!("Driver {target_dialect} does not expose schema migration rendering"),
        );
    };
    let Some(capabilities) = migration.migration_capabilities() else {
        return unsupported_plan(
            source_dialect,
            &target_dialect,
            Vec::new(),
            "type",
            format!("Driver {target_dialect} does not expose schema migration capabilities"),
        );
    };
    build_type_migration_plan_with_components(
        source,
        target,
        source_dialect,
        &target_dialect,
        allow_destructive,
        renderer.as_ref(),
        capabilities.as_ref(),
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
    let mut source_by_key = HashMap::new();
    let mut target_by_key = HashMap::new();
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

    for object in source {
        if validate(object, &mut requirements)
            && source_by_key.insert(object.key(), object).is_some()
        {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Source contains duplicate type identities".into(),
            });
        }
    }
    for object in target {
        if validate(object, &mut requirements)
            && target_by_key.insert(object.key(), object).is_some()
        {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "Target contains duplicate type identities".into(),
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

    let operations = order_object_operations(&operations, "type migration", &mut requirements);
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
                let risk = match statement.risk {
                    datazen_driver_api::MigrationRisk::Additive => StatementRisk::Additive,
                    datazen_driver_api::MigrationRisk::Rewrite => StatementRisk::Rewrite,
                    datazen_driver_api::MigrationRisk::Destructive => StatementRisk::Destructive,
                };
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
        table: tables.first().cloned().unwrap_or_else(|| "type".into()),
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

#[cfg(test)]
mod tests;
