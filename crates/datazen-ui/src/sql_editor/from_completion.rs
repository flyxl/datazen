//! Conservative names-only completion for a native SELECT's first FROM.
use datazen_ui_api::{
    BaseTableSqlGenerator, Catalog, NativeEditorCompletionQuotePolicy, SqlCompletionKind,
    infer_sql_completion_kind,
    last_bare_sql_keyword_with_offset,
};

use crate::components::sql_editor::completion::SqlCompletionDialect;
use super::model::{COMPLETION_LIMIT, starts_with_ignore_ascii_case, word_start};

pub(super) fn identifier_continuation(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '$' | '"' | '`' | '[')
}

pub(super) fn from_prefix(doc: &str, head: usize, explicit: bool) -> Option<(usize, &str)> {
    let before = doc.get(..head)?;
    let after = doc.get(head..)?;
    if before.len() > 8_192
        || after.chars().next().is_some_and(identifier_continuation)
    {
        return None;
    }
    let start = word_start(doc, head);
    let prefix = before.get(start..)?;
    if prefix.is_empty() {
        if !explicit {
            return None;
        }
    } else if !prefix.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_') {
        return None;
    }
    let left = before[..start].trim_start();
    let rest = left.get(6..)?;
    if !left.get(..6)?.eq_ignore_ascii_case("SELECT")
        || !rest.chars().next().is_some_and(char::is_whitespace)
    {
        return None;
    }
    // This pilot deliberately doesn't infer complex/nested scope, comments,
    // quoted text or SQL outside a single simple SELECT.
    if rest.contains([';', '\'', '"', '`', '$', '\\', '[', ']'])
        || rest.contains("--") || rest.contains("/*") || rest.contains("*/")
        || (explicit && rest.contains('#'))
    {
        return None;
    }
    let mut depth = 0usize;
    for ch in rest.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    if depth != 0 || infer_sql_completion_kind(before) != SqlCompletionKind::Table {
        return None;
    }
    let (keyword, char_offset) = last_bare_sql_keyword_with_offset(left)?;
    let tail: String = left.chars().skip(char_offset).collect();
    if keyword != "from" || tail.is_empty() || !tail.chars().all(char::is_whitespace) {
        return None;
    }
    let end_of_from = left.char_indices().nth(char_offset).map_or(left.len(), |(byte, _)| byte);
    let projection = left.get(6..end_of_from.checked_sub(4)?)?;
    if projection.trim().is_empty()
        || projection.split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .any(|word| word.eq_ignore_ascii_case("from") || word.eq_ignore_ascii_case("join"))
    {
        return None;
    }
    Some((start, prefix))
}

pub(super) fn relations(catalog: &Catalog, database: &str, prefix: &str) -> Vec<String> {
    relations_with_policy(catalog, database, prefix, None)
}

/// Enrich only the scoped catalog source. Without a persisted policy paired
/// with a verified active dialect, retain the existing worksheet output.
pub(super) fn relations_with_policy(
    catalog: &Catalog,
    database: &str,
    prefix: &str,
    policy: Option<(NativeEditorCompletionQuotePolicy, &SqlCompletionDialect)>,
) -> Vec<String> {
    let Some(node) = catalog.databases.iter().find(|db| db.name == database) else {
        return Vec::new();
    };
    let quote = BaseTableSqlGenerator::new("\"");
    let mut items: Vec<String> = node
        .schemas
        .iter()
        .flat_map(|schema| {
            schema.tables.iter().chain(&schema.views)
                .filter(move |table| starts_with_ignore_ascii_case(table, prefix))
                .map(|table| (schema.name.as_str(), table.as_str()))
        })
        .flat_map(|(schema, table)| {
            use NativeEditorCompletionQuotePolicy::{Always, Both, Unquoted};

            let qualify = |name: &dyn Fn(&str) -> String| {
                if schema.is_empty() {
                    name(table)
                } else {
                    format!("{}.{}", name(schema), name(table))
                }
            };
            let Some((policy, dialect)) = policy else {
                return [Some(qualify(&|name| quote.quote(name))), None];
            };
            let quoted = || qualify(&|name| dialect.quote_identifier(name));
            let minimally_quoted = || qualify(&|name| {
                if dialect.should_quote_identifier(name) {
                    dialect.quote_identifier(name)
                } else {
                    name.to_owned()
                }
            });
            match policy {
                Always => [Some(quoted()), None],
                Unquoted => [Some(minimally_quoted()), None],
                Both => [Some(minimally_quoted()), Some(quoted())],
            }
        })
        .flatten()
        .collect();
    items.sort_unstable();
    items.dedup();
    items.truncate(COMPLETION_LIMIT);
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{DatabaseNode, SchemaNode};

    #[test]
    fn scoped_catalog_quote_policy_preserves_legacy_and_required_quotes() {
        use NativeEditorCompletionQuotePolicy::{Always, Both, Unquoted};

        let database = |name: &str, tables: &[&str]| DatabaseNode {
            name: name.into(),
            schemas: vec![SchemaNode {
                name: String::new(),
                tables: tables.iter().map(|name| (*name).to_owned()).collect(),
                views: Vec::new(),
            }],
        };
        let catalog = Catalog {
            databases: vec![
                database("other", &["decoy"]),
                database("current", &["users", "select", "two words"]),
            ],
        };
        let dialect = SqlCompletionDialect::for_dialect_id("sqlite");
        let offers = |prefix, policy| {
            relations_with_policy(&catalog, "current", prefix, Some((policy, &dialect)))
        };
        let legacy = relations(&catalog, "current", "us");
        assert_eq!(legacy, ["\"users\""]);
        assert_eq!(offers("us", Always), legacy);
        assert_eq!(offers("us", Unquoted), ["users"]);
        assert_eq!(offers("us", Both), ["\"users\"", "users"]);
        for mode in [Always, Unquoted, Both] {
            assert_eq!(offers("sel", mode), ["\"select\""]);
            assert_eq!(offers("two", mode), ["\"two words\""]);
            assert!(offers("dec", mode).is_empty());
        }
    }
}
