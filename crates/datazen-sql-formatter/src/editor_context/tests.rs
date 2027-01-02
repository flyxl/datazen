use super::*;

#[test]
fn exact_in_token_range_leaves_negation_and_unicode_prefix_untouched() {
    for dialect in [Dialect::Sqlite, Dialect::PostgreSql] {
        for (doc, expected) in [
            ("WHERE 表 in  ", InClauseCursor::ReplaceIn(10..14)),
            ("WHERE label NOT \tIN   ", InClauseCursor::ReplaceIn(17..22)),
            (
                "WHERE label NOT /* proof */ IN",
                InClauseCursor::ReplaceIn(28..30),
            ),
            ("WHERE login", InClauseCursor::Insert),
            ("WHERE t.IN", InClauseCursor::Insert),
            ("WHERE \"IN\"", InClauseCursor::Insert),
            ("", InClauseCursor::Insert),
        ] {
            assert_eq!(
                in_clause_cursor(doc, doc.len(), dialect),
                Ok(expected),
                "{doc:?} {dialect:?}"
            );
        }
    }
}

#[test]
fn literal_identifier_comment_and_unfinished_tokens_never_prove_an_edit() {
    for (dialect, doc, marker) in [
        (Dialect::PostgreSql, "select $tag$in$tag$", "in"),
        (
            Dialect::PostgreSql,
            "select /* outer /* in */ end */ 1",
            "in",
        ),
        (Dialect::Sqlite, "select 'in'", "in"),
        (Dialect::Sqlite, "select [in]", "in"),
        (Dialect::Sqlite, "select `in`", "in"),
        (Dialect::Sqlite, "select \"in\"", "in"),
        (Dialect::Sqlite, "select -- in\n1", "in"),
        (Dialect::Sqlite, "select login", "lo"),
    ] {
        let caret = doc.find(marker).unwrap() + 1;
        assert_eq!(
            in_clause_cursor(doc, caret, dialect),
            Err(Error::Lexical),
            "{doc:?}"
        );
    }
    for doc in [
        "select 'in",
        "select -- in",
        "select -- in\r1",
        "select /* in",
        "select /* sql-formatter-disable */ in",
    ] {
        assert!(
            in_clause_cursor(doc, doc.len(), Dialect::PostgreSql).is_err(),
            "{doc:?}"
        );
    }
    assert_eq!(
        in_clause_cursor("select -- in\n", 13, Dialect::PostgreSql),
        Ok(InClauseCursor::Insert)
    );
}

#[test]
fn ambiguous_escape_unicode_boundary_and_existing_list_fail_closed() {
    assert_eq!(
        in_clause_cursor("select 'x\\y' where x in", 23, Dialect::PostgreSql),
        Err(Error::Unsupported)
    );
    assert_eq!(
        in_clause_cursor("select 1", 8, Dialect::MySql),
        Err(Error::Unsupported)
    );
    assert_eq!(
        in_clause_cursor("x IN表", 4, Dialect::Sqlite),
        Err(Error::Lexical)
    );
    assert_eq!(
        in_clause_cursor("表", 1, Dialect::Sqlite),
        Err(Error::Lexical)
    );
    assert_eq!(
        in_clause_cursor("x IN  (1)", 6, Dialect::PostgreSql),
        Err(Error::Lexical)
    );
    let too_long = " ".repeat(crate::MAX_INPUT_BYTES + 1);
    assert_eq!(
        in_clause_cursor(&too_long, too_long.len(), Dialect::Sqlite),
        Err(Error::InputLimit)
    );
}
