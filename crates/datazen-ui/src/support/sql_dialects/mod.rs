//! SQL completion and parameter parsing share one dialect profile.
pub mod dialect_profile;
pub mod identifier_quoting;

pub use identifier_quoting::{
    fold_identifier, is_reserved_keyword, needs_quoting, quote_identifier_for_dialect, wrap_quoted,
    SQL_RESERVED_IDENTIFIER_KEYWORDS,
};

/// A double-quoted value after a comparison or pattern operator can be a
/// mistaken string literal. Ignore empty tokens and qualified identifiers.
pub(crate) fn suspicious_double_quoted_value(mut sql: &str) -> bool {
    while let Some((left, quoted)) = sql.split_once('"') {
        sql = quoted;
        let prefix = left.trim_ascii_end();
        if !prefix.ends_with('=') && !prefix.ends_with("<>") {
            let keyword = prefix
                .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or_default();
            if !keyword.eq_ignore_ascii_case("like") && !keyword.eq_ignore_ascii_case("ilike") {
                continue;
            }
        }
        let Some((value, rest)) = quoted.split_once('"') else {
            return false;
        };
        if !value.is_empty() && !rest.starts_with('.') {
            return true;
        }
        sql = rest;
    }
    false
}

/// Only examine the first bare keyword of a canonical SQLite statement.
/// This is a refusal by command family, not a grammar validator or a
/// transaction-state probe. In particular, a trigger body's BEGIN/END or
/// a quoted savepoint name cannot change which command the user authored.
pub(crate) fn sqlite_transaction_control(mut sql: &str) -> bool {
    loop {
        sql =
            sql.trim_start_matches(|ch: char| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{000c}'));
        if let Some(rest) = sql.strip_prefix('\u{feff}') {
            sql = rest;
        } else if let Some(line) = sql.strip_prefix("--") {
            let Some((_, rest)) = line.split_once('\n') else {
                return false;
            };
            sql = rest;
        } else if let Some(comment) = sql.strip_prefix("/*") {
            let Some((_, rest)) = comment.split_once("*/") else {
                return false;
            };
            sql = rest;
        } else {
            break;
        }
    }
    // SQLite bare identifiers accept '$' in the tail and non-ASCII bytes.
    // Do not accept e.g. BEGIN_foo, BEGIN$foo or BEGINé as the keyword.
    let len = sql
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'$') || *b >= 0x80)
        .count();
    let head = &sql[..len];
    ["BEGIN", "COMMIT", "END", "ROLLBACK", "SAVEPOINT", "RELEASE"]
        .iter()
        .any(|keyword| head.eq_ignore_ascii_case(keyword))
}
