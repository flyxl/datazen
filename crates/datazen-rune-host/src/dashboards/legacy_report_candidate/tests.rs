use super::*;
#[test]
fn literal_and_column_admission_without_rewriting_other_sql() {
    assert_eq!(
        parse("SELECT 'a''b' AS label, -1.25 AS value;", "main"),
        Some(ReportSelect::Literal(ReportRow {
            label: "a'b".into(),
            value: ReportNumber::Real(-1.25)
        }))
    );
    assert_eq!(
        parse(
            r#"select "name" as label, "total" as value from main."reports" order by 1,2 limit 8"#,
            "main"
        ),
        Some(ReportSelect::Columns {
            table: "reports".into(),
            label: "name".into(),
            value: "total".into(),
            limit: 8
        })
    );
    let non_default = r#"SELECT "name" AS label, "total" AS value FROM reporting."reports" ORDER BY 1,2 LIMIT 8"#;
    assert!(parse(non_default, "reporting").is_some());
    assert!(parse(non_default, "archive").is_none());
    for sql in [
        "SELECT 'a' AS label, 1 AS value; DELETE FROM other",
        "SELECT 'a' AS label, 1+2 AS value",
        "SELECT 'a' AS label, 1e3000 AS value",
        "SELECT 'a' AS label, 900000000000000000000 AS value",
        r#"SELECT "name" AS label, "total" AS value FROM temp."reports" ORDER BY 1,2 LIMIT 8"#,
        r#"SELECT "name" AS label, "total" AS value FROM main."reports" ORDER BY 1,2 LIMIT 257"#,
    ] {
        assert!(parse(sql, "main").is_none());
    }
}
