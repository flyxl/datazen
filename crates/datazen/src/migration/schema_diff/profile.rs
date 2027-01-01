//! Persisted, reusable Schema Diff setup.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use super::types::ColumnTypeOverride;
use datazen_driver_api::schema_objects::DatabaseObject;

/// A reusable Schema Diff setup. Runtime sessions, generated plans and DDL are
/// intentionally absent; the current connection configuration is resolved
/// when a profile is loaded.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SchemaDiffProfile {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub source_connection_id: String,
    pub target_connection_id: String,
    pub source_database: String,
    pub target_database: String,
    #[serde(default)]
    pub source_schema: Option<String>,
    #[serde(default)]
    pub target_schema: Option<String>,
    #[serde(default)]
    pub target_only_tables: Vec<String>,
    pub tables: Vec<String>,
    #[serde(default)]
    pub source_objects: Vec<DatabaseObject>,
    #[serde(default)]
    pub target_objects: Vec<DatabaseObject>,
    pub allow_destructive: bool,
    pub include_indexes: bool,
    pub require_rollback: bool,
    #[serde(default)]
    pub type_overrides: Vec<ColumnTypeOverride>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl SchemaDiffProfile {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn validate(&self) -> Result<(), String> {
        if self.version != Self::CURRENT_VERSION {
            return Err(format!(
                "unsupported schema diff profile version {}",
                self.version
            ));
        }
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("schema diff profile id and name are required".into());
        }
        if self.source_connection_id.trim().is_empty()
            || self.target_connection_id.trim().is_empty()
        {
            return Err(
                "schema diff profile sourceConnectionId and targetConnectionId are required".into(),
            );
        }
        if self.source_database.trim().is_empty() || self.target_database.trim().is_empty() {
            return Err(
                "schema diff profile sourceDatabase and targetDatabase are required".into(),
            );
        }
        if self.tables.is_empty()
            && self.target_only_tables.is_empty()
            && self.source_objects.is_empty()
            && self.target_objects.is_empty()
        {
            return Err("schema diff profile requires at least one table or schema object".into());
        }
        let mut selected_tables = HashSet::new();
        for table in self.tables.iter().chain(self.target_only_tables.iter()) {
            if table.trim().is_empty() {
                return Err("schema diff profile table names must not be empty".into());
            }
            if !selected_tables.insert(table) {
                return Err(
                    "schema diff profile table selections must not contain duplicates".into(),
                );
            }
        }
        for (label, objects) in [
            ("source", &self.source_objects),
            ("target", &self.target_objects),
        ] {
            let mut identities = HashSet::new();
            for object in objects {
                if !matches!(
                    object.kind.as_str(),
                    "view" | "type" | "sequence" | "function" | "procedure" | "trigger"
                ) || object.name.trim().is_empty()
                {
                    return Err(format!(
                        "schema diff profile {label} schema object kind and name are required"
                    ));
                }
                if matches!(object.kind.as_str(), "function" | "procedure")
                    && object.signature.as_deref().is_none_or(|signature| {
                        !signature.is_empty() && signature.trim().is_empty()
                    })
                {
                    return Err(format!(
                        "schema diff profile {label} routine identity requires a signature"
                    ));
                }
                if object.kind == "trigger" && object.target_name.is_none() {
                    return Err(format!(
                        "schema diff profile {label} trigger identity requires a target name"
                    ));
                }
                if object
                    .schema
                    .as_ref()
                    .is_some_and(|value| value.trim().is_empty())
                    || object
                        .target_schema
                        .as_ref()
                        .is_some_and(|value| value.trim().is_empty())
                    || object
                        .target_name
                        .as_ref()
                        .is_some_and(|value| value.trim().is_empty())
                {
                    return Err(format!(
                        "schema diff profile {label} schema object identity parts must not be empty"
                    ));
                }
                let identity = (
                    object.kind.as_str(),
                    object.schema.as_deref(),
                    object.name.as_str(),
                    object.signature.as_deref(),
                    object.target_schema.as_deref(),
                    object.target_name.as_deref(),
                );
                if !identities.insert(identity) {
                    return Err(format!(
                        "schema diff profile {label} schema object selections must not contain duplicates"
                    ));
                }
            }
        }
        if self.type_overrides.iter().any(|override_| {
            override_.table.trim().is_empty()
                || override_.column.trim().is_empty()
                || override_.target_type.trim().is_empty()
        }) {
            return Err("schema diff profile type overrides must be complete".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
