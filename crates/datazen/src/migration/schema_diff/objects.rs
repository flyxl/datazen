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
use super::types::{normalize_dialect, PlanRequirement, RollbackCompleteness, SchemaDiffPlan};
use datazen_driver_api::{
    MigrationRoutine, MigrationSequence, MigrationTrigger, MigrationType, MigrationView,
    MySqlViewMetadata, ObjectKind,
};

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
