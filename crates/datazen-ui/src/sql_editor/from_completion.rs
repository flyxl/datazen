//! Conservative scoped relation completion for a native SELECT's first FROM or JOIN.
use datazen_ui_api::{
    infer_sql_completion_kind, last_bare_sql_keyword_with_offset, BaseTableSqlGenerator, Catalog,
    NativeEditorCompletionQuotePolicy, SqlCompletionKind,
};

use super::model::{starts_with_ignore_ascii_case, word_start, COMPLETION_LIMIT};
use crate::components::sql_editor::completion::SqlCompletionDialect;

pub(super) fn identifier_continuation(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '$' | '"' | '`' | '[')
}

pub(super) fn from_prefix(doc: &str, head: usize, explicit: bool) -> Option<(usize, &str)> {
    let before = doc.get(..head)?;
    let after = doc.get(head..)?;
    if before.len() > 8_192 || after.chars().next().is_some_and(identifier_continuation) {
        return None;
    }
    let start = word_start(doc, head);
    let prefix = before.get(start..)?;
    if prefix.is_empty() {
        if !explicit {
            return None;
        }
    } else if !prefix
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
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
        || rest.contains("--")
        || rest.contains("/*")
        || rest.contains("*/")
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
    if tail.is_empty() || !tail.chars().all(char::is_whitespace) {
        return None;
    }
    let end_of_keyword = left
        .char_indices()
        .nth(char_offset)
        .map_or(left.len(), |(byte, _)| byte);
    let before_keyword = left.get(6..end_of_keyword.checked_sub(4)?)?;
    let projection = match keyword.as_str() {
        "from" => before_keyword,
        "join" => simple_join_projection(before_keyword)?,
        _ => return None,
    };
    if projection.trim().is_empty()
        || projection
            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .any(|word| word.eq_ignore_ascii_case("from") || word.eq_ignore_ascii_case("join"))
    {
        return None;
    }
    Some((start, prefix))
}

// Deliberately cover only the first JOIN after one simple FROM relation.
// Do not infer scope for subqueries, multiple sources, or more joins.
fn simple_join_projection(before_join: &str) -> Option<&str> {
    fn bare(part: &str) -> bool {
        let mut chars = part.bytes();
        chars
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == b'_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
    }
    fn join_modifier(word: &str) -> bool {
        [
            "inner", "left", "right", "full", "outer", "cross", "natural",
        ]
        .iter()
        .any(|part| word.eq_ignore_ascii_case(part))
    }
    fn alias(word: &str) -> bool {
        bare(word)
            && ![
                "as", "from", "join", "select", "where", "on", "group", "order", "limit", "union",
                "having", "offset",
            ]
            .iter()
            .any(|part| word.eq_ignore_ascii_case(part))
    }
    let mut from = None;
    let mut offset = 0;
    for word in before_join.split_whitespace() {
        let at = offset + before_join[offset..].find(word)?;
        offset = at + word.len();
        if word.eq_ignore_ascii_case("from") && from.replace((at, offset)).is_some() {
            return None;
        }
    }
    let (at, after) = from?;
    let projection = before_join.get(..at)?;
    // A shared SELECT projection may contain function parentheses; the existing
    // outer clause parser already rejects unbalanced/nested SELECT scope.
    if projection
        .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .any(|word| word.eq_ignore_ascii_case("select"))
    {
        return None;
    }
    let mut source: Vec<_> = before_join.get(after..)?.split_whitespace().collect();
    while source.last().is_some_and(|word| join_modifier(word)) {
        source.pop();
    }
    let (relation, suffix) = source.split_first()?;
    let parts: Vec<_> = relation.split('.').collect();
    if parts.len() > 2 || !parts.iter().all(|part| alias(part)) {
        return None;
    }
    match suffix {
        [] => Some(projection),
        [name] if alias(name) => Some(projection),
        [marker, name] if marker.eq_ignore_ascii_case("as") && alias(name) => Some(projection),
        _ => None,
    }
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
    let matching = node.schemas.iter().flat_map(|schema| {
        schema
            .tables
            .iter()
            .chain(&schema.views)
            .filter(move |table| starts_with_ignore_ascii_case(table, prefix))
            .map(|table| (schema.name.as_str(), table.as_str()))
    });
    catalog_items(matching, policy, |(schema, table), quote| {
        if schema.is_empty() {
            quote(table)
        } else {
            format!("{}.{}", quote(schema), quote(table))
        }
    })
}

/// Quote each identifier independently, then rank the fully qualified labels.
/// Callers choose which parts are identifiers and which are literal prefixes.
pub(super) fn catalog_items<T>(
    entries: impl Iterator<Item = T>,
    policy: Option<(NativeEditorCompletionQuotePolicy, &SqlCompletionDialect)>,
    label: impl Fn(&T, &dyn Fn(&str) -> String) -> String,
) -> Vec<String> {
    use NativeEditorCompletionQuotePolicy::{Always, Unquoted};

    let fallback = BaseTableSqlGenerator::new("\"");
    let mut items = Vec::new();
    for entry in entries {
        let Some((policy, dialect)) = policy else {
            push_catalog_item(&mut items, label(&entry, &|name| fallback.quote(name)));
            continue;
        };
        if policy != Always {
            push_catalog_item(
                &mut items,
                label(&entry, &|name| {
                    if dialect.should_quote_identifier(name) {
                        dialect.quote_identifier(name)
                    } else {
                        name.to_owned()
                    }
                }),
            );
        }
        if policy != Unquoted {
            push_catalog_item(
                &mut items,
                label(&entry, &|name| dialect.quote_identifier(name)),
            );
        }
    }
    rank_and_limit(&mut items);
    items
}

/// The least `COMPLETION_LIMIT` distinct fully formatted labels of any prefix
/// suffice to rank every later label. Compact a small batch, not every item:
/// the common short list still uses exactly one sort, while a huge catalog
/// never retains more than twice the result limit.
fn push_catalog_item(items: &mut Vec<String>, label: String) {
    if items.len() == 2 * COMPLETION_LIMIT {
        rank_and_limit(items);
    }
    items.push(label);
}

fn rank_and_limit(items: &mut Vec<String>) {
    items.sort_unstable();
    items.dedup();
    items.truncate(COMPLETION_LIMIT);
}

#[cfg(test)]
mod bounded_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{DatabaseNode, SchemaNode};

    #[test]
    fn simple_join_reuses_the_exact_prefix_range_without_inventing_nested_scope() {
        for doc in [
            "SELECT * FROM customers AS c JOIN ord",
            "SELECT c.id FROM main.customers c LEFT OUTER JOIN ord",
        ] {
            let (start, prefix) = from_prefix(doc, doc.len(), false).unwrap();
            assert_eq!(prefix, "ord");
            assert_eq!(&doc[start..], "ord");
        }
        let right = "SELECT c.id FROM customers c JOIN ord ON c.id = o.id";
        let head = right.find(" ON").unwrap();
        assert_eq!(from_prefix(right, head, false), Some((head - 3, "ord")));
        for doc in [
            "SELECT * FROM customers c, audit a JOIN ord",
            "SELECT * FROM (SELECT id FROM customers) c JOIN ord",
            "SELECT * FROM customers WHERE gone JOIN ord",
            "SELECT * FROM customers JOIN a JOIN ord",
            "SELECT * FROM customers /*private*/ JOIN ord",
            "JOIN ord",
            "ORDER",
        ] {
            assert!(from_prefix(doc, doc.len(), false).is_none(), "{doc}");
        }
        let doc = "SELECT * FROM cus";
        assert_eq!(
            from_prefix(doc, doc.len(), false),
            Some((doc.len() - 3, "cus"))
        );
    }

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
        let legacy = relations_with_policy(&catalog, "current", "us", None);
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
