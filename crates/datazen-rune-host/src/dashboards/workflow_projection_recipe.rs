//! Strict subset of saved Workflow SQL; only typed identifiers leave this module.
//! Admission is not a run receipt. The driver independently proves main's mode,
//! ordinary table shape and INTEGER PRIMARY KEY on the exact execution handle.

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Projection<'a> {
    pub(super) table: &'a str,
    pub(super) column: &'a str,
    pub(super) additional: Vec<&'a str>,
    pub(super) limit: u16,
}

pub(super) fn parse(sql: &str) -> Option<Projection<'_>> {
    let projection = parse_pending(sql)?;
    projection.additional.is_empty().then_some(projection)
}

pub(super) fn parse_pending(sql: &str) -> Option<Projection<'_>> {
    if sql.len() > 1024 || !sql.is_ascii() {
        return None;
    }
    // Exact grammar (keywords case insensitive; identifiers case preserving):
    // SELECT "pk" [, "ordinary_integer"...] FROM main."table" ORDER BY "pk" ASC LIMIT n [;]
    // No aliases, comments, unqualified tables, parameters or implicit limits.
    let sql = sql.trim_ascii();
    let sql = sql.strip_suffix(';').unwrap_or(sql).trim_ascii_end();
    let from = sql
        .split_ascii_whitespace()
        .find(|t| t.eq_ignore_ascii_case("FROM"))?;
    let from_offset = (from.as_ptr() as usize).checked_sub(sql.as_ptr() as usize)?;
    let select = sql.get(..from_offset)?;
    let (_, list) = select.split_once(|c: char| c.is_ascii_whitespace())?;
    let mut tokens = sql.get(from_offset..)?.split_ascii_whitespace();
    let keyword = |token: Option<&str>, expected: &str| {
        token.is_some_and(|s| s.eq_ignore_ascii_case(expected))
    };
    fn quoted_ident(token: &str) -> Option<&str> {
        let name = token.strip_prefix('"')?.strip_suffix('"')?;
        let mut bytes = name.bytes();
        if name.len() <= 255
            && bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
            && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            Some(name)
        } else {
            None
        }
    }

    if !keyword(select.split_ascii_whitespace().next(), "SELECT") {
        return None;
    }
    let mut columns = list.split(',').map(|c| quoted_ident(c.trim_ascii()));
    let column = columns.next()??;
    let mut additional: Vec<&str> = Vec::new();
    for candidate in columns {
        let name = candidate?;
        if additional.len() == 7
            || name.eq_ignore_ascii_case(column)
            || additional
                .iter()
                .any(|other| name.eq_ignore_ascii_case(other))
        {
            return None;
        }
        additional.push(name);
    }
    if !keyword(tokens.next(), "FROM") {
        return None;
    }
    let (schema, table) = tokens.next()?.split_once('.')?;
    let table = quoted_ident(table)?;
    if !datazen_driver_bundle::file::supports_ordered_projection(schema, table, column)
        || !keyword(tokens.next(), "ORDER")
        || !keyword(tokens.next(), "BY")
        || quoted_ident(tokens.next()?)? != column
        || !keyword(tokens.next(), "ASC")
        || !keyword(tokens.next(), "LIMIT")
    {
        return None;
    }
    let limit = tokens.next()?;
    if !limit.bytes().all(|b| b.is_ascii_digit())
        || limit.starts_with('0')
        || tokens.next().is_some()
    {
        return None;
    }
    let limit: u16 = limit.parse().ok()?;
    (1..=256).contains(&limit).then_some(Projection {
        table,
        column,
        additional,
        limit,
    })
}

#[cfg(test)]
mod tests;
