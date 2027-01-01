use serde::Serialize;
use serde_json::Value;

use crate::{ConnectionConfig, TableInfo, TableType};

const SYSTEM_SCHEMAS: [&str; 6] = [
    "information_schema",
    "pg_catalog",
    "pg_toast",
    "mysql",
    "performance_schema",
    "sys",
];

const SYSTEM_DATABASES: [&str; 7] = [
    "information_schema",
    "mysql",
    "performance_schema",
    "sys",
    "postgres",
    "template0",
    "template1",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectFilterPrefs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_system_schemas: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_name_include: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_name_exclude: Option<String>,
}

pub fn get_object_filter(conn: &ConnectionConfig) -> ObjectFilterPrefs {
    object_filter_from_options(conn.options.as_ref())
}

pub fn object_filter_from_options(
    options: Option<&serde_json::Map<String, Value>>,
) -> ObjectFilterPrefs {
    let Some(raw) = options.and_then(|options| options.get("objectFilter")) else {
        return ObjectFilterPrefs::default();
    };
    let Some(record) = raw.as_object() else {
        return ObjectFilterPrefs::default();
    };
    let flag = record.get("hideSystemSchemas").and_then(Value::as_bool);
    ObjectFilterPrefs {
        hide_system_schemas: flag,
        table_name_include: record
            .get("tableNameInclude")
            .and_then(Value::as_str)
            .map(str::to_owned),
        table_name_exclude: record
            .get("tableNameExclude")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

pub fn is_system_schema_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_SCHEMAS.contains(&lower.as_str()) || lower.starts_with("pg_")
}

pub fn is_system_database_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_DATABASES.contains(&lower.as_str())
}

fn glob_match(text: &str, pattern: &str, scope: NameWildcard) -> bool {
    // React escapes every regex operator except "*", then translates "*" to
    // ".*" without the dotAll flag. Explicit line terminators are literals,
    // but a star cannot consume one.
    fn dot_matches(c: char) -> bool {
        !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
    }

    let text: Vec<char> = text.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let (mut text_index, mut pattern_index) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut retry = 0usize;
    while text_index < text.len() {
        if pattern.get(pattern_index) == Some(&'*') {
            star = Some(pattern_index);
            pattern_index += 1;
            retry = text_index;
        } else if pattern.get(pattern_index) == Some(&text[text_index]) {
            text_index += 1;
            pattern_index += 1;
        } else if let Some(star_index) = star.filter(|_| {
            text.get(retry)
                .is_some_and(|c| scope == NameWildcard::WholeName || dot_matches(*c))
        }) {
            pattern_index = star_index + 1;
            retry += 1;
            text_index = retry;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

/// Hiding and filtering retain the matching rules of the two existing callers.
/// Only the navigator tree allows '*' to span line breaks in an identifier.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameWildcard {
    SingleLine,
    WholeName,
}

impl NameWildcard {
    pub fn matches(self, name: &str, pattern: &str) -> bool {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return true;
        }
        let name = name.to_lowercase();
        let lowered = pattern.to_lowercase();
        if lowered.contains('*') {
            glob_match(&name, &lowered, self)
        } else {
            name.contains(&lowered)
        }
    }

    pub fn accepts(self, name: &str, filter: &ObjectFilterPrefs) -> bool {
        let matches = |pattern: &str| self.matches(name, pattern);
        filter.table_name_include.as_deref().is_none_or(matches)
            && !filter
                .table_name_exclude
                .as_deref()
                .is_some_and(|pattern| !pattern.trim().is_empty() && matches(pattern))
    }
}

pub fn match_name_pattern(name: &str, pattern: &str) -> bool {
    NameWildcard::SingleLine.matches(name, pattern)
}

pub fn matches_table_name_filter(name: &str, filter: &ObjectFilterPrefs) -> bool {
    NameWildcard::SingleLine.accepts(name, filter)
}

pub fn should_show_schema(schema_name: &str, filter: &ObjectFilterPrefs) -> bool {
    !(filter.hide_system_schemas == Some(true) && is_system_schema_name(schema_name))
}

pub fn should_show_database(db_name: &str, filter: &ObjectFilterPrefs) -> bool {
    !(filter.hide_system_schemas == Some(true) && is_system_database_name(db_name))
}

pub fn filter_table_items(items: &[TableInfo], filter: &ObjectFilterPrefs) -> Vec<TableInfo> {
    let hide = filter.hide_system_schemas == Some(true);
    items
        .iter()
        .filter(|item| {
            if hide && item.table_type == TableType::SystemTable {
                return false;
            }
            if hide && item.schema.as_deref().is_some_and(is_system_schema_name) {
                return false;
            }
            matches_table_name_filter(&item.name, filter)
        })
        .cloned()
        .collect()
}

pub fn with_object_filter_options(
    conn: &ConnectionConfig,
    filter: &ObjectFilterPrefs,
) -> ConnectionConfig {
    let mut out = conn.clone();
    let options = out.options.get_or_insert_with(serde_json::Map::new);
    if let Ok(value) = serde_json::to_value(filter) {
        options.insert("objectFilter".to_owned(), value);
    }
    out
}

#[cfg(test)]
mod tests;
