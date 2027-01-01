//! Assemble plan ordering, rollback completeness, and type suggestions.

use super::defaults::resolve_type;
use super::PlanOptions;
use super::super::types::{normalize_dialect, RollbackCompleteness, TypeSuggestion};
use datazen_driver_api::TableSchema;

pub(super) fn rollback_completeness(statements: &[super::super::types::PlanStatement]) -> RollbackCompleteness {
    let missing: Vec<String> = statements
        .iter()
        .filter(|s| s.rollback_sql.is_none() && !s.requires_transaction)
        .map(|s| s.summary.clone())
        .collect();
    RollbackCompleteness {
        complete: missing.is_empty(),
        missing,
    }
}

pub(super) fn reorder_foreign_key_statements(
    statements: Vec<super::super::types::PlanStatement>,
) -> Vec<super::super::types::PlanStatement> {
    let mut drops = Vec::new();
    let mut regular = Vec::new();
    let mut adds = Vec::new();
    for statement in statements {
        if statement.summary.starts_with("DROP FOREIGN KEY ") {
            drops.push(statement);
        } else if statement.summary.starts_with("ADD FOREIGN KEY ") {
            adds.push(statement);
        } else {
            regular.push(statement);
        }
    }
    drops.extend(regular);
    drops.extend(adds);
    drops
}

pub fn is_source_unbounded_text(data_type: &str) -> bool {
    let lower = data_type.trim().to_ascii_lowercase();
    let base = lower.split('(').next().unwrap_or("").trim();
    if matches!(
        base,
        "text" | "citext" | "tinytext" | "mediumtext" | "longtext"
    ) {
        return true;
    }
    if (base == "varchar" || base == "character varying" || base == "char" || base == "character")
        && !lower.contains('(')
    {
        return true;
    }
    false
}

pub(super) fn detect_type_suggestions(
    pairs: &[(String, TableSchema, TableSchema)],
    source_dialect: &str,
    target_dialect: &str,
    opts: &PlanOptions<'_>,
) -> Vec<TypeSuggestion> {
    let src_d = normalize_dialect(source_dialect);
    let tgt_d = normalize_dialect(target_dialect);
    if tgt_d != "mysql" || src_d == tgt_d {
        return Vec::new();
    }

    let mut suggestions = Vec::new();
    for (table, src, _tgt) in pairs {
        for col in &src.columns {
            if is_source_unbounded_text(&col.data_type) {
                let is_pk = src
                    .primary_keys
                    .iter()
                    .any(|pk| pk.eq_ignore_ascii_case(&col.name))
                    || col.is_primary_key;
                let is_unique_indexed = src.indexes.iter().any(|i| {
                    i.is_unique
                        && i.columns.iter().any(|c| {
                            c.split('(')
                                .next()
                                .unwrap_or(c)
                                .trim()
                                .trim_matches('`')
                                .eq_ignore_ascii_case(&col.name)
                        })
                });
                let is_indexed = src.indexes.iter().any(|i| {
                    i.columns.iter().any(|c| {
                        c.split('(')
                            .next()
                            .unwrap_or(c)
                            .trim()
                            .trim_matches('`')
                            .eq_ignore_ascii_case(&col.name)
                    })
                });
                let has_default = col.default_value.is_some();

                let reason = if is_pk {
                    "Primary key column; MySQL requires explicit key length for keys".to_string()
                } else if is_unique_indexed {
                    "Unique index column; MySQL TEXT does not support direct unique index"
                        .to_string()
                } else if is_indexed {
                    "Indexed column; MySQL requires explicit key prefix length for TEXT".to_string()
                } else if has_default {
                    "Default value defined; MySQL restricts default values on BLOB/TEXT".to_string()
                } else {
                    "Unbounded text column; explicit length recommended for MySQL".to_string()
                };

                let current_type = resolve_type(opts, table, &col.name, &col.data_type)
                    .unwrap_or_else(|_| "VARCHAR(255)".into());

                suggestions.push(TypeSuggestion {
                    table: table.clone(),
                    column: col.name.clone(),
                    source_type: col.data_type.clone(),
                    suggested_type: "VARCHAR(255)".into(),
                    current_type,
                    reason,
                    is_key_or_indexed: is_pk || is_unique_indexed || is_indexed || has_default,
                });
            }
        }
    }
    suggestions
}
