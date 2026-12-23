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
    if column.eq_ignore_ascii_case("rowid")
        || column.eq_ignore_ascii_case("_rowid_")
        || column.eq_ignore_ascii_case("oid")
        || !keyword(tokens.next(), "FROM")
    {
        return None;
    }
    let (schema, table) = tokens.next()?.split_once('.')?;
    let table = quoted_ident(table)?;
    if !schema.eq_ignore_ascii_case("main")
        || table
            .as_bytes()
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"sqlite_"))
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
mod tests {
    use super::*;

    #[test]
    fn parses_only_qualified_same_column_ordered_projection() {
        assert_eq!(
            parse(" select \"ID\" from MAIN.\"Sales\"\norder by \"ID\" asc limit 256 ; "),
            Some(Projection {
                table: "Sales",
                column: "ID",
                additional: vec![],
                limit: 256
            })
        );
    }

    #[test]
    fn pending_named_integer_series_does_not_expand_workflow_grammar() {
        let good = "SELECT \"id\",\"net\", \"tax\" FROM main.\"sales\" ORDER BY \"id\" ASC LIMIT 2";
        assert_eq!(parse(good), None);
        assert_eq!(
            parse_pending(good),
            Some(Projection {
                table: "sales",
                column: "id",
                additional: vec!["net", "tax"],
                limit: 2
            })
        );
        for rhs in [
            "\"id\"",
            "\"NET\"",
            "\"tax\" AS \"alias\"",
            "abs(\"tax\")",
            "\"tax\",",
            "NULL",
        ] {
            assert_eq!(parse_pending(&good.replace("\"tax\"", rhs)), None);
        }
    }

    #[test]
    fn refuses_semantically_different_or_ambiguous_recipes() {
        let good = "SELECT \"id\" FROM main.\"t\" ORDER BY \"id\" ASC LIMIT 1";
        for (src, dst) in [
            ("main.", "temp."),
            ("main.", ""),
            ("main.", "extra."),
            ("main.", "\"main\"."),
            ("main.\"t\"", "main.\"sqlite_schema\""),
            ("\"id\"", "\"rowid\""),
            ("SELECT \"id\"", "SELECT abs(\"id\")"),
            ("SELECT", "SELECT DISTINCT"),
            ("ORDER BY \"id\"", "WHERE 1 ORDER BY \"id\""),
            ("ORDER BY \"id\"", "ORDER BY \"ID\""),
            ("ASC", "DESC"),
            ("ASC", "ASC NULLS LAST"),
            ("LIMIT 1", "LIMIT ?"),
            ("LIMIT 1", "LIMIT +1"),
            ("LIMIT 1", "LIMIT 0"),
            ("LIMIT 1", "LIMIT 257"),
            ("LIMIT 1", "LIMIT 1 OFFSET 0"),
            ("LIMIT 1", "LIMIT 1; SELECT 1"),
            ("LIMIT 1", "LIMIT 1 -- comment"),
            ("LIMIT 1", "LIMIT 1 \0"),
        ] {
            assert_eq!(parse(&good.replace(src, dst)), None, "replacement {dst:?}");
        }
    }
}
