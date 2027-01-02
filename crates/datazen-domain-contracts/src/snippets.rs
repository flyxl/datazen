use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SqlSnippet {
    pub id: String,
    pub prefix: String,
    pub description_key: String,
    pub template: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub enum SnippetMutation {
    Add {
        snippet: SqlSnippet,
    },
    Replace {
        expected: SqlSnippet,
        replacement: SqlSnippet,
    },
    Delete {
        expected: SqlSnippet,
    },
}

pub const BUILTIN_SQL_SNIPPETS: &[(&str, &str, &str, &str)] = &[
    (
        "select-all",
        "sel*",
        "query.editor.snippet.selectAll",
        "SELECT *\nFROM ${1:table_name}\nWHERE ${2:condition};${3}",
    ),
    (
        "select-columns",
        "selc",
        "query.editor.snippet.selectColumns",
        "SELECT ${2:columns}\nFROM ${1:table_name};${3}",
    ),
    (
        "insert",
        "ins",
        "query.editor.snippet.insert",
        "INSERT INTO ${1:table_name} (${2:columns})\nVALUES (${3:values});${4}",
    ),
    (
        "update",
        "upd",
        "query.editor.snippet.update",
        "UPDATE ${1:table_name}\nSET ${2:column} = ${3:value}\nWHERE ${4:condition};${5}",
    ),
    (
        "delete",
        "del",
        "query.editor.snippet.delete",
        "DELETE FROM ${1:table_name}\nWHERE ${2:condition};${3}",
    ),
    (
        "join",
        "join",
        "query.editor.snippet.join",
        "JOIN ${1:table_name} ON ${1:table_name}.${2:id} = ${3:other_table}.${4:fk_id}${5}",
    ),
    (
        "count",
        "count",
        "query.editor.snippet.count",
        "SELECT COUNT(1) AS total\nFROM ${1:table_name};${2}",
    ),
];

pub fn is_builtin_snippet_prefix(prefix: &str) -> bool {
    BUILTIN_SQL_SNIPPETS
        .iter()
        .any(|&(_, value, _, _)| value.eq_ignore_ascii_case(prefix))
}

pub fn valid_settings_prefix(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'*'))
}

pub fn unique_snippet_ids(rows: &[SqlSnippet]) -> Option<std::collections::BTreeSet<&str>> {
    let mut ids = std::collections::BTreeSet::new();
    if rows
        .iter()
        .any(|row| row.id.trim().is_empty() || !ids.insert(row.id.as_str()))
    {
        None
    } else {
        Some(ids)
    }
}
