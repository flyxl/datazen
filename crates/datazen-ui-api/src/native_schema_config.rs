//! Portable Schema Compare setup understood by the React and Rune clients.

use crate::native_schema_deploy::SchemaObject;
use crate::native_transfer::TransferCatalog;

pub const MAX_BYTES: usize = 1024 * 1024;
pub const INVALID: &str = "schemaDiff.invalidConfig";
pub const MISSING_TABLE: &str = "The saved table is unavailable in the selected connection scope.";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub version: u8,
    pub source_connection_id: String,
    pub target_connection_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_schema: Option<String>,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub target_only_tables: Vec<String>,
    #[serde(default)]
    pub source_objects: Vec<SchemaObject>,
    #[serde(default)]
    pub target_objects: Vec<SchemaObject>,
    #[serde(default)]
    pub allow_destructive: bool,
    #[serde(default = "include_indexes")]
    pub include_indexes: bool,
    #[serde(default)]
    pub require_rollback: bool,
}

fn include_indexes() -> bool {
    true
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > MAX_BYTES {
            return Err(INVALID);
        }
        let config: Self = serde_json::from_str(text).map_err(|_| INVALID)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        let mut names = std::collections::HashSet::new();
        if self.version != 2
            || self.source_connection_id.trim().is_empty()
            || self.target_connection_id.trim().is_empty()
            || self.source_connection_id == self.target_connection_id
            || !valid_namespace(
                self.source_database.as_deref(),
                self.source_schema.as_deref(),
            )
            || !valid_namespace(
                self.target_database.as_deref(),
                self.target_schema.as_deref(),
            )
            || self
                .tables
                .iter()
                .chain(&self.target_only_tables)
                .any(|name| name.trim().is_empty() || !names.insert(name))
            || !valid_objects(&self.source_objects)
            || !valid_objects(&self.target_objects)
        {
            return Err(INVALID);
        }
        Ok(())
    }
}

fn valid_namespace(database: Option<&str>, schema: Option<&str>) -> bool {
    database.is_none_or(|name| !name.trim().is_empty())
        && schema.is_none_or(|name| database.is_some() && !name.trim().is_empty())
}

fn valid_objects(objects: &[SchemaObject]) -> bool {
    use std::collections::HashSet;
    let mut identities = HashSet::new();
    objects.iter().all(|object| {
        matches!(
            object.kind.as_str(),
            "view" | "type" | "sequence" | "function" | "procedure" | "trigger"
        ) && !object.name.trim().is_empty()
            && [&object.schema, &object.target_schema, &object.target_name]
                .into_iter()
                .all(|part| part.as_ref().is_none_or(|value| !value.trim().is_empty()))
            && (!matches!(object.kind.as_str(), "function" | "procedure")
                || object
                    .signature
                    .as_ref()
                    .is_some_and(|value| value.is_empty() || !value.trim().is_empty()))
            && (object.kind != "trigger" || object.target_name.is_some())
            && identities.insert((
                &object.kind,
                &object.schema,
                &object.name,
                &object.signature,
                &object.target_schema,
                &object.target_name,
            ))
    })
}

/// Match the config identifier against the exact catalog already authorized
/// by the host. Accept React's schema-qualified spelling without guessing
/// the schema of a table in a different scope.
pub fn catalog_table<'a>(catalog: &'a TransferCatalog, name: &str) -> Option<&'a str> {
    let scoped = catalog
        .sql_scope
        .as_ref()
        .and_then(|scope| scope.schema.as_deref())
        .and_then(|schema| name.strip_prefix(schema))
        .and_then(|suffix| suffix.strip_prefix('.'));
    let lookup = |name| {
        catalog
            .tables
            .iter()
            .find(|table| table.as_str() == name)
            .map(String::as_str)
    };
    scoped.and_then(lookup).or_else(|| lookup(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_object_aware_react_v2_configs_share_the_same_wire_format() {
        let old = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":["orders"],"allowDestructive":false}"#;
        let parsed = Config::parse(old).unwrap();
        assert!(parsed.source_objects.is_empty());
        assert!(parsed.include_indexes);
        assert!(!parsed.require_rollback);
        let current = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":[],"targetOnlyTables":[],"sourceObjects":[{"kind":"function","schema":"public","name":"bump","signature":"integer","targetSchema":null,"targetName":null}],"targetObjects":[],"allowDestructive":true,"includeIndexes":false,"requireRollback":true}"#;
        let parsed = Config::parse(current).unwrap();
        assert_eq!(
            parsed.source_objects[0].signature.as_deref(),
            Some("integer")
        );
        assert_eq!(
            serde_json::to_value(parsed).unwrap(),
            serde_json::from_str::<serde_json::Value>(current).unwrap()
        );
    }

    #[test]
    fn multi_table_configs_round_trip_and_reject_overlapping_names() {
        let config = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":["a","b"],"targetOnlyTables":["archive"]}"#;
        let parsed = Config::parse(config).unwrap();
        assert_eq!(parsed.tables, ["a", "b"]);
        assert_eq!(parsed.target_only_tables, ["archive"]);
        assert_eq!(Config::parse(&config.replace("archive", "a")), Err(INVALID));
        let invalid = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","sourceObjects":[{"kind":"trigger","name":"dangling"}]}"#;
        assert_eq!(Config::parse(invalid), Err(INVALID));
        assert!(Config::parse(&config.replace("\"version\":2", "\"version\":1")).is_err());
    }
}
