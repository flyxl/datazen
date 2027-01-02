use serde_json::{json, Value};

use crate::ExportDataFormat;

use super::*;

fn fixture() -> ([String; 2], Vec<Vec<Value>>) {
    (
        ["id".to_owned(), "name".to_owned()],
        vec![
            vec![Value::Number(1.into()), Value::String("alice".to_owned())],
            vec![Value::Number(2.into()), Value::String("bob".to_owned())],
        ],
    )
}

fn text(format: ExportDataFormat) -> TextExportResult<&'static str> {
    let (columns, rows) = fixture();
    render_export_text("users", &columns, &rows, format, None).unwrap()
}

#[test]
fn borrowed_renderer_preserves_retained_projection() {
    use crate::BatchExportDataFormat::{Csv, Json, Tsv};

    let columns = ["z", "a", "z"].map(String::from);
    let rows = [vec![json!(42), json!(true)]];
    let retained = |rows: &[Vec<Value>], format| {
        render_export_text("users", &columns, rows, format, None)
            .unwrap()
            .content
    };
    assert_eq!(
        retained(&rows, Json),
        "[\n  {\n    \"z\": 42,\n    \"a\": true,\n    \"z\": null\n  }\n]"
    );
    assert_eq!(retained(&[], Csv), "z,a,z");
    assert_eq!(retained(&[], Tsv), "z\ta\tz");
}

#[test]
fn extensions_filenames_and_mime_types_are_pinned() {
    let cases = [
        (ExportDataFormat::Csv, "csv", "text/csv"),
        (ExportDataFormat::Tsv, "tsv", "text/tab-separated-values"),
        (ExportDataFormat::Json, "json", "application/json"),
        (ExportDataFormat::Markdown, "md", "text/markdown"),
        (ExportDataFormat::SqlInsert, "sql", "text/sql"),
        (ExportDataFormat::SqlUpdate, "sql", "text/sql"),
    ];
    for (format, extension, mime) in cases {
        assert_eq!(format_extension(format), extension);
        assert_eq!(text_mime_type(format), Some(mime));
        if format != ExportDataFormat::SqlUpdate {
            assert_eq!(text(format).extension, extension);
            assert_eq!(text(format).mime_type, mime);
        }
        assert_eq!(
            build_provided_export_filename("orders", format),
            format!("orders.{extension}")
        );
    }
    assert_eq!(
        XLSX_MIME_TYPE,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    assert_eq!(format_extension(ExportDataFormat::Xlsx), "xlsx");
    assert_eq!(format_extension(ExportDataFormat::Parquet), "parquet");
    assert_eq!(text_mime_type(ExportDataFormat::Xlsx), None);
    assert_eq!(text_mime_type(ExportDataFormat::Parquet), None);
    assert_eq!(
        build_provided_export_filename("orders", ExportDataFormat::Xlsx),
        "orders.xlsx"
    );
}

#[test]
fn binary_formats_are_rejected_by_the_text_path() {
    let (columns, rows) = fixture();
    for format in [ExportDataFormat::Xlsx, ExportDataFormat::Parquet] {
        assert_eq!(
            render_export_text("users", &columns, &rows, format, None).unwrap_err(),
            ExportFormatError::BinaryFormatNotText(format)
        );
    }
    assert_eq!(
        ExportFormatError::NoColumns.as_str(),
        "export needs at least one column"
    );
}

#[test]
fn csv_formula_guard_quotes_only_bare_formula_prefixes() {
    assert_eq!(apply_csv_formula_guard("=SUM(A1)"), "\"=SUM(A1)\"");
    assert_eq!(apply_csv_formula_guard("+1"), "\"+1\"");
    assert_eq!(apply_csv_formula_guard("-5"), "\"-5\"");
    assert_eq!(apply_csv_formula_guard("@cmd"), "\"@cmd\"");
    assert_eq!(apply_csv_formula_guard("\"a,b\""), "\"a,b\"");
    assert_eq!(apply_csv_formula_guard("plain"), "plain");
    assert_eq!(apply_csv_formula_guard(" =SUM(A1)"), " =SUM(A1)");
}

#[test]
fn csv_output_escapes_cells_and_applies_the_guard() {
    let (columns, mut rows) = fixture();
    rows[0][1] = Value::String("=cmd".to_owned());
    rows[1][1] = Value::String("a,b".to_owned());
    let result = render_export_text("users", &columns, &rows, ExportDataFormat::Csv, None).unwrap();
    assert_eq!(result.content, "id,name\n1,\"=cmd\"\n2,\"a,b\"");
}

#[test]
fn csv_missing_cells_are_empty_and_extras_are_ignored() {
    let (columns, mut rows) = fixture();
    rows[0] = vec![Value::Number(9.into())];
    rows[1].push(Value::String("extra".to_owned()));
    let content = render_export_text("users", &columns, &rows, ExportDataFormat::Csv, None)
        .unwrap()
        .content;
    assert_eq!(content, "id,name\n9,\n2,bob");
}

#[test]
fn tsv_replaces_whitespace_and_keeps_a_header() {
    let (columns, mut rows) = fixture();
    rows[0][1] = Value::String("a\tb\nc\rd".to_owned());
    rows[1] = vec![Value::Number(2.into())];
    let content = render_export_text("users", &columns, &rows, ExportDataFormat::Tsv, None)
        .unwrap()
        .content;
    assert_eq!(content, "id\tname\n1\ta b cd\n2\t");
}

#[test]
fn json_output_is_pretty_records_with_null_padding() {
    let (columns, mut rows) = fixture();
    rows[1] = vec![Value::Number(2.into())];
    let content = render_export_text("users", &columns, &rows, ExportDataFormat::Json, None)
        .unwrap()
        .content;
    assert_eq!(
        content,
        serde_json::to_string_pretty(&json!([
            {"id": 1, "name": "alice"},
            {"id": 2, "name": null}
        ]))
        .unwrap()
    );
}

#[test]
fn markdown_uses_the_shared_serializer() {
    let content = text(ExportDataFormat::Markdown).content;
    assert!(content.contains("| id | name |"));
    assert!(content.contains("| --- | --- |"));
    assert!(content.contains("| 1 | alice |"));
}

#[test]
fn sql_insert_wraps_batches_in_a_transaction() {
    let sql = text(ExportDataFormat::SqlInsert).content;
    assert_eq!(
        sql,
        "BEGIN;\nINSERT INTO \"users\" (\"id\", \"name\") VALUES\n  (1, 'alice'),\n  (2, 'bob');\nCOMMIT;"
    );
    let (columns, _) = fixture();
    assert_eq!(
        render_export_text("users", &columns, &[], ExportDataFormat::SqlInsert, None)
            .unwrap()
            .content,
        "BEGIN;\nCOMMIT;"
    );
    assert_eq!(SQL_INSERT_BATCH_SIZE, 500);
    let batched = format_sql_insert_script(
        "t",
        &["id".to_owned()],
        &[vec![json!(1)], vec![json!(2)], vec![json!(3)]],
        None,
        2,
    );
    assert!(batched.contains("  (1),\n  (2);"));
    assert!(batched.contains("  (3);"));
    assert_eq!(batched.matches("INSERT INTO").count(), 2);
}

#[test]
fn sqlserver_and_mysql_dialects_are_distinct() {
    let (columns, mut rows) = fixture();
    assert_eq!(
        render_export_text("users", &columns, &rows, ExportDataFormat::SqlInsert, Some("sqlserver"))
            .unwrap()
            .content,
        "BEGIN TRANSACTION;\nINSERT INTO [users] ([id], [name]) VALUES\n  (1, 'alice'),\n  (2, 'bob');\nCOMMIT;"
    );
    rows[0][1] = Value::String("O'Reilly".to_owned());
    assert_eq!(
        render_export_text("users", &columns, &rows, ExportDataFormat::SqlInsert, Some("mysql"))
            .unwrap()
            .content,
        "BEGIN;\nINSERT INTO `users` (`id`, `name`) VALUES\n  (1, 'O''Reilly'),\n  (2, 'bob');\nCOMMIT;"
    );
    assert_eq!(sql_quote_char(Some("redis")), "");
    assert_eq!(escape_sql_ident("col", Some("redis")), "col");
    assert_eq!(sql_quote_char(Some("kiwi")), "`");
    assert_eq!(escape_sql_ident("kiwi", Some("kiwi")), "`kiwi`");
}

#[test]
fn literal_escaping_covers_both_scanners() {
    assert_eq!(sql_quote_char(None), "\"");
    assert_eq!(escape_sql_ident("a\"b", None), "\"a\"\"b\"");
    assert_eq!(escape_sql_ident("a]b", Some("sqlserver")), "[a]]b]");
    assert_eq!(default_escape_sql_literal(&Value::Null), "NULL");
    assert_eq!(default_escape_sql_literal(&json!(3)), "3");
    assert_eq!(default_escape_sql_literal(&json!(true)), "TRUE");
    assert_eq!(default_escape_sql_literal(&json!("x'y")), "'x''y'");
    assert_eq!(
        mysql_escape_sql_literal(&json!("a\\b\"c'd")),
        "'a\\\\b\\\"c''d'"
    );
    assert_eq!(
        escape_sql_literal(&json!("a\\b"), Some("mysql")),
        "'a\\\\b'"
    );
    assert_eq!(escape_sql_literal(&json!("a\\b"), Some("kiwi")), "'a\\b'");
}

#[test]
fn sql_update_requires_a_verified_source() {
    let (columns, rows) = fixture();
    let one_column_row = [vec![json!(1)]];
    for (columns, rows) in [
        (&columns[..], &rows[..]),
        (&columns[..1], &one_column_row[..]),
        (&columns[..], &[][..]),
    ] {
        let err = render_export_text(
            "users",
            columns,
            rows,
            ExportDataFormat::SqlUpdate,
            None,
        )
        .unwrap_err();
        assert_eq!(err, ExportFormatError::SqlUpdateRequiresVerifiedSource);
        assert_eq!(err.as_str(), "SQL UPDATE requires a verified physical table read.");
    }
}

#[test]
fn empty_columns_are_rejected_everywhere() {
    let (_, rows) = fixture();
    for format in [
        ExportDataFormat::Csv,
        ExportDataFormat::Tsv,
        ExportDataFormat::Json,
        ExportDataFormat::Markdown,
        ExportDataFormat::SqlInsert,
        ExportDataFormat::SqlUpdate,
        ExportDataFormat::Xlsx,
        ExportDataFormat::Parquet,
    ] {
        assert_eq!(
            render_export_text("users", &[], &rows, format, None).unwrap_err(),
            ExportFormatError::NoColumns
        );
    }
}
