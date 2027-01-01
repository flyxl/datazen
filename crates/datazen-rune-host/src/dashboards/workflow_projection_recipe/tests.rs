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
