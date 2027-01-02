use std::ops::Range;

use crate::lexer::{tokenize, TokenKind};
use crate::{Dialect, Error, Limits};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InClauseCursor {
    Insert,
    ReplaceIn(Range<usize>),
}

pub fn in_clause_cursor(
    sql: &str,
    caret: usize,
    dialect: Dialect,
) -> Result<InClauseCursor, Error> {
    if !matches!(dialect, Dialect::Sqlite | Dialect::PostgreSql)
        || (dialect == Dialect::PostgreSql && sql.contains('\\'))
    {
        return Err(Error::Unsupported);
    }
    let before = sql.get(..caret).ok_or(Error::Lexical)?;
    let after = sql.get(caret..).ok_or(Error::Lexical)?;
    let tokens = tokenize(sql, dialect, &Limits::default())?;
    let mut last = None;
    for token in &tokens {
        let end = token.offset + token.text.len();
        if token.kind == TokenKind::DisableComment && token.offset <= caret {
            return Err(Error::Lexical);
        }
        if token.offset < caret && caret < end {
            return Err(Error::Lexical);
        }
        if token.kind == TokenKind::LineComment && token.offset <= caret {
            let line_end = sql.get(end..).ok_or(Error::Lexical)?;
            if caret <= end || (line_end.starts_with('\r') && !line_end.starts_with("\r\n")) {
                return Err(Error::Lexical);
            }
        }
        if end <= caret {
            last = Some(token);
        }
    }
    let Some(last) = last else {
        return Ok(InClauseCursor::Insert);
    };
    let end = last.offset + last.text.len();
    if !matches!(last.kind, TokenKind::Keyword(_))
        || !last.text.eq_ignore_ascii_case("IN")
        || !before[end..].chars().all(char::is_whitespace)
    {
        return Ok(InClauseCursor::Insert);
    }
    let separate = |c: char| {
        c.is_whitespace()
            || (c.is_ascii_punctuation()
                && !matches!(c, '_' | '$' | '.' | '"' | '\'' | '`' | '[' | ']'))
    };
    if before[..last.offset]
        .chars()
        .next_back()
        .is_some_and(|c| !separate(c))
        || sql[end..].chars().next().is_some_and(|c| !separate(c))
        || after.trim_start().starts_with('(')
    {
        return Err(Error::Lexical);
    }
    Ok(InClauseCursor::ReplaceIn(last.offset..caret))
}

#[cfg(test)]
mod tests;
