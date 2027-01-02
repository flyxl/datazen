use serde::{Deserialize, Serialize};

/// The scope a named view belongs to.
///
/// The scope is the persistent identity of the table the view was saved from:
/// the **connection id**, the database, the schema and the table. A
/// `dbSessionId` is runtime state and is never persisted, so it must never
/// appear here (AGENTS.md, "ID 术语规范").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedViewScope {
    /// The persistent connection id.
    pub connection_id: String,
    /// The logical database, when the engine has one.
    #[serde(default)]
    pub database: Option<String>,
    /// The schema, when the engine has one.
    #[serde(default)]
    pub schema: Option<String>,
    /// The table name.
    pub table: String,
}

/// Trim a view name and collapse every run of whitespace into one space.
///
/// `"  Open   orders  "` becomes `"Open orders"`. Two names that differ only
/// in whitespace are the same name, and the user should not end up with two
/// entries that read identically.
pub fn normalize_view_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two view names are the same name.
///
/// The comparison is **case-insensitive**: `Users` and `users` would be two
/// entries the user cannot tell apart in a menu.
pub fn view_names_equal(left: &str, right: &str) -> bool {
    normalized_name_key(left) == normalized_name_key(right)
}

/// The key two names are compared by: normalized and lower-cased.
pub fn normalized_name_key(name: &str) -> String {
    normalize_view_name(name).to_lowercase()
}

/// The legacy scope key; field equality, not this string, establishes identity.
///
/// The parts are separated and tagged so that a missing database (`None`) and
/// an empty one (`Some("")`) cannot produce the same key — a table in "no
/// database" and a table in the database named "" are different tables, and
/// their views must not share a scope.
pub fn scope_key(scope: &NamedViewScope) -> String {
    fn part(value: &Option<String>) -> String {
        match value {
            Some(value) => format!("s:{value}"),
            None => "n:".to_string(),
        }
    }
    format!(
        "c:{}|d:{}|s:{}|t:{}",
        scope.connection_id,
        part(&scope.database),
        part(&scope.schema),
        scope.table
    )
}
