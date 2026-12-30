#[cfg(test)]
mod tests {
    use crate::support::sql_dialects::suspicious_double_quoted_value as suspicious_pg_double_quote;

    #[test]
    fn checks_literals_without_flagging_qualified_identifiers() {
        assert!(suspicious_pg_double_quote(
            r#"SELECT * FROM t WHERE name = "John""#
        ));
        for sql in [
            r#"SELECT t."name" FROM t WHERE t."id" = 1"#,
            r#"SELECT percentlike "display" FROM sample"#,
            "SELECT 2;",
        ] {
            assert!(!suspicious_pg_double_quote(sql), "{sql}");
        }
    }

    #[test]
    fn query_hint_respects_aliases_ascii_word_boundaries_and_exact_spacing() {
        use crate::database_types::quoted_literal_hint as hint;
        for engine in ["pg", "POSTGRES", "PostgreSQL"] {
            for sql in [
                r#"a != "T""#,
                r#"c <> "列""#,
                r#"a = "tbl"."id" AND b ILike "李""#,
                r#"字LIKE "X""#,
                r#"a = "" and b LIKE "text""#,
            ] {
                assert_eq!(
                    hint(engine, sql),
                    Some("query.postgresDoubleQuoteHint"),
                    "{engine} {sql}"
                );
            }
            for sql in [
                r#"a LIKE "tbl"."field""#,
                r#"a = """#,
                r#"a = "unterminated"#,
                r#"_ilike "field""#,
                r#"name3like "field""#,
                "c=\u{a0}\"abc\"",
            ] {
                assert_eq!(hint(engine, sql), None, "{engine} {sql}");
            }
        }
        for engine in ["", "pg ", "sqlite", "mysql", "unknown"] {
            assert_eq!(hint(engine, r#"c = "text""#), None);
        }
    }
}
