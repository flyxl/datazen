use super::*;

#[test]
fn projection_borrows_the_actual_statement_and_preserves_all_clipboard_bytes() {
    let empty = FilterSqlPreviewDialog::<()>::new().statements();
    assert!(empty.iter().all(Option::is_none));
    assert_eq!(FilterSqlPreviewDialog::<()>::copy_all_text(&empty), "");
    for count_kind in [
        CountStrategy::Exact,
        CountStrategy::Estimated,
        CountStrategy::Unsupported,
    ] {
        for count_sql in [None, Some(String::new()), Some("SELECT '雪';\n".into())] {
            let preview = TableReadPreviewSql {
                data_sql: "SELECT '雪''quoted', '\\n dotted.name';\n".into(),
                count_sql,
                exact_count_sql: "SELECT COUNT(*) FROM \"same.name\";\n\n".into(),
                count_kind,
            };
            let items = FilterSqlPreviewDialog::<()>::new()
                .preview(Some(&preview))
                .statements();
            let data = items[0].as_ref().unwrap();
            let exact = items[2].as_ref().unwrap();
            assert!(std::ptr::eq(data.sql, preview.data_sql.as_str()));
            assert!(std::ptr::eq(exact.sql, preview.exact_count_sql.as_str()));
            assert_eq!(data.key, "filter-sql-preview-data");
            assert_eq!(exact.key, "filter-sql-preview-exact-count");
            let mut expected = vec![format!(
                "-- {}\n{}",
                t("filter.previewSqlData"),
                preview.data_sql
            )];
            if let Some(sql) = preview.count_sql.as_deref().filter(|sql| !sql.is_empty()) {
                let count = items[1].as_ref().unwrap();
                assert!(std::ptr::eq(count.sql, sql));
                assert_eq!(count.key, "filter-sql-preview-count");
                let kind_key = format!("filter.previewSqlKind.{}", count_kind.as_str());
                expected.push(format!(
                    "-- {} · {}\n{sql}",
                    t("filter.previewSqlCount"),
                    t(&kind_key)
                ));
            } else {
                assert!(items[1].is_none());
            }
            expected.push(format!(
                "-- {}\n{}",
                t("filter.previewSqlExactCount"),
                preview.exact_count_sql
            ));
            assert_eq!(
                FilterSqlPreviewDialog::<()>::copy_all_text(&items),
                expected.join("\n\n")
            );
        }
    }
}
