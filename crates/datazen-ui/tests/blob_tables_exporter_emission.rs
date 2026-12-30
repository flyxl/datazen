//! Exercise the native formatters with the retained-row inputs.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use datazen_ui::platform::export_format::{
    format_rows_as_text, format_rows_as_xlsx, ExportFormatError, ProvidedColumn,
};
use datazen_ui_api::BatchExportDataFormat as ExportDataFormat;
use serde_json::{json, Value};
#[path = "common/retained_export.rs"]
mod retained_export;
use retained_export::{cols, xlsx_entry};

#[test]
fn provided_csv_emits_header_and_data_rows() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["id", "note"]),
        &[
            vec![json!(1), json!("hello")],
            vec![json!(2), json!("a,b")],
            vec![json!(3), json!("=1+1")],
            vec![json!(4), Value::Null],
        ],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "text/csv");
    assert_eq!(
        emitted.content.as_str(),
        "id,note\n1,hello\n2,\"a,b\"\n3,\"=1+1\"\n4,"
    );
}

#[test]
fn provided_csv_with_no_rows_is_just_the_header() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["id", "note"]),
        &[],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.content.as_str(), "id,note");
}

#[test]
fn provided_csv_renders_objects_as_json_and_floats_like_js_except_integral() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["v"]),
        &[vec![json!({"a": 1})], vec![json!(1.5)], vec![json!(1e21)]],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    // The object serialises to JSON (quoted, inner quotes doubled);
    // 1e21 renders "1e+21" exactly like JS; 1.5 is unremarkable.
    assert_eq!(emitted.content.as_str(), "v\n\"{\"\"a\"\":1}\"\n1.5\n1e+21");
}

#[test]
fn provided_tsv_replaces_tabs_and_line_breaks_with_spaces() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["a", "b"]),
        &[
            vec![json!(1), json!("x\ty")],
            vec![Value::Null, json!("p\nq")],
            vec![json!({"k": 1}), json!("r\rs")],
        ],
        ExportDataFormat::Tsv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "text/tab-separated-values");
    // `\r` is removed outright (React replaces it with `''`), while
    // `\t` and `\n` become spaces.
    assert_eq!(
        emitted.content.as_str(),
        "a\tb\n1\tx y\n\tp q\n{\"k\":1}\trs"
    );
}

#[test]
fn provided_json_keeps_column_order_and_pretty_prints() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["b", "a"]),
        &[vec![json!(1), json!("x")], vec![json!(2), json!("y")]],
        ExportDataFormat::Json,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "application/json");
    // Keys follow the column order ("b" before "a") — a serde_json::Map
    // would sort them, so the records are built by hand.
    assert_eq!(
        emitted.content.as_str(),
        "[\n  {\n    \"b\": 1,\n    \"a\": \"x\"\n  },\n  {\n    \"b\": 2,\n    \"a\": \"y\"\n  }\n]"
    );
}

#[test]
fn provided_json_covers_null_bool_and_empty_containers() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["a"]),
        &[
            vec![Value::Null],
            vec![json!(true)],
            vec![json!(false)],
            vec![json!([])],
            vec![json!({})],
            vec![json!({"k1": 1, "k2": 2})],
        ],
        ExportDataFormat::Json,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "[\n  {\n    \"a\": null\n  },\n  {\n    \"a\": true\n  },\n  {\n    \"a\": false\n  },\n  {\n    \"a\": []\n  },\n  {\n    \"a\": {}\n  },\n  {\n    \"a\": {\n      \"k1\": 1,\n      \"k2\": 2\n    }\n  }\n]"
    );
}

#[test]
fn provided_json_empty_rows_is_an_empty_array() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["a"]),
        &[],
        ExportDataFormat::Json,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.content.as_str(), "[]");
}

#[test]
fn provided_json_nests_arrays_and_objects() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["v"]),
        &[vec![json!({"a": [1, {"b": "x"}]})]],
        ExportDataFormat::Json,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "[\n  {\n    \"v\": {\n      \"a\": [\n        1,\n        {\n          \"b\": \"x\"\n        }\n      ]\n    }\n  }\n]"
    );
}

#[test]
fn format_rows_as_text_ignores_extra_cells_in_an_over_long_row() {
    // The planner rejects an over-long row before emission, so the
    // "extras are ignored" rule is only reachable through the formatter
    // directly.
    let columns = vec![ProvidedColumn {
        name: "v".to_owned(),
    }];
    let result = format_rows_as_text(
        "t",
        &columns,
        &[vec![json!(1), json!("EXTRA")]],
        ExportDataFormat::Json,
        None,
        None,
    )
    .expect("over-long rows format");
    assert_eq!(result.content, "[\n  {\n    \"v\": 1\n  }\n]");
}

#[test]
fn provided_markdown_escapes_pipes_and_line_breaks() {
    let emitted = format_rows_as_text(
        "p",
        &cols(&["a", "x|y"]),
        &[
            vec![json!(1), json!("p\nq")],
            vec![json!("r\\s"), json!("t")],
        ],
        ExportDataFormat::Markdown,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "text/markdown");
    assert_eq!(
        emitted.content.as_str(),
        "| a | x\\|y |\n| --- | --- |\n| 1 | p<br>q |\n| r\\\\s | t |"
    );
}

#[test]
fn provided_sql_insert_quotes_identifiers_and_doubles_quotes() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id", "name"]),
        &[
            vec![json!(1), json!("o'clock")],
            vec![json!(2), Value::Null],
            vec![json!(3), json!(true)],
            vec![json!(4), json!(false)],
        ],
        ExportDataFormat::SqlInsert,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "text/sql");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN;\nINSERT INTO \"t\" (\"id\", \"name\") VALUES\n  (1, 'o''clock'),\n  (2, NULL),\n  (3, TRUE),\n  (4, FALSE);\nCOMMIT;"
    );
}

#[test]
fn provided_sql_insert_empty_rows_is_begin_then_commit() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &[],
        ExportDataFormat::SqlInsert,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.content.as_str(), "BEGIN;\nCOMMIT;");
}

#[test]
fn provided_sql_insert_batches_every_500_rows() {
    let rows: Vec<Vec<Value>> = (1..=501).map(|i| vec![json!(i)]).collect();
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &rows,
        ExportDataFormat::SqlInsert,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    let content = emitted.content.as_str();
    assert_eq!(
        content.matches("INSERT INTO \"t\" (\"id\") VALUES").count(),
        2
    );
    assert!(content.starts_with("BEGIN;\nINSERT INTO"));
    assert!(content.ends_with("  (501);\nCOMMIT;"));
    // Row 500 closes the first batch with `;`, row 499 is mid-batch.
    assert_eq!(content.matches("  (500);").count(), 1);
    assert_eq!(content.matches("  (499),").count(), 1);
}

#[test]
fn provided_sql_insert_mysql_quotes_with_backticks_and_backslashes() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id", "name"]),
        &[
            vec![json!(1), json!("a\\b\"c'd")],
            vec![Value::Null, json!(false)],
            vec![json!(2), json!(true)],
        ],
        ExportDataFormat::SqlInsert,
        Some("mysql"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN;\nINSERT INTO `t` (`id`, `name`) VALUES\n  (1, 'a\\\\b\\\"c''d'),\n  (NULL, FALSE),\n  (2, TRUE);\nCOMMIT;"
    );
}

#[test]
fn provided_sql_insert_sqlserver_brackets_and_begins_a_transaction() {
    let emitted = format_rows_as_text(
        "t]",
        &cols(&["a]b"]),
        &[vec![json!(1)]],
        ExportDataFormat::SqlInsert,
        Some("sqlserver"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN TRANSACTION;\nINSERT INTO [t]]] ([a]]b]) VALUES\n  (1);\nCOMMIT;"
    );
}

#[test]
fn provided_sql_insert_no_quote_dialect_leaves_identifiers_bare() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &[vec![json!(1)]],
        ExportDataFormat::SqlInsert,
        Some("mongodb"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN;\nINSERT INTO t (id) VALUES\n  (1);\nCOMMIT;"
    );
}

#[test]
fn provided_sql_update_sets_non_key_columns_where_the_key_matches() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id", "name"]),
        &[vec![json!(1), json!("x")], vec![json!(2), json!({"k": 1})]],
        ExportDataFormat::SqlUpdate,
        Some("postgres"),
        Some("id"),
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "text/sql");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN;\nUPDATE \"t\" SET \"name\" = 'x' WHERE \"id\" = 1;\nUPDATE \"t\" SET \"name\" = '{\"k\":1}' WHERE \"id\" = 2;\nCOMMIT;"
    );
}

#[test]
fn provided_sql_update_falls_back_to_the_first_column_as_key() {
    // No primaryKey, and ProvidedColumn carries no isPrimaryKey — the
    // first column is the key.
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id", "name"]),
        &[vec![json!(1), json!("x")]],
        ExportDataFormat::SqlUpdate,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN;\nUPDATE \"t\" SET \"name\" = 'x' WHERE \"id\" = 1;\nCOMMIT;"
    );
}

#[test]
fn provided_sql_update_unknown_primary_key_falls_back_to_the_first_column() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id", "name"]),
        &[vec![json!(1), json!("x")]],
        ExportDataFormat::SqlUpdate,
        Some("postgres"),
        Some("missing"),
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.content.as_str(),
        "BEGIN;\nUPDATE \"t\" SET \"name\" = 'x' WHERE \"id\" = 1;\nCOMMIT;"
    );
}

#[test]
fn provided_sql_update_single_column_table_has_nothing_to_set() {
    let err = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &[vec![json!(1)]],
        ExportDataFormat::SqlUpdate,
        Some("postgres"),
        None,
    )
    .expect_err("single-column sql_update must fail");
    assert_eq!(err, ExportFormatError::SqlUpdateNeedsSetColumn);
    assert_eq!(
        err.to_string(),
        "sql_update export needs at least one non-key column to SET"
    );
}

#[test]
fn provided_xlsx_emits_a_workbook_with_the_same_cells() {
    let emitted = format_rows_as_xlsx(
        &cols(&["id", "name", "flag", "note"]),
        &[
            vec![json!(1), json!("x"), json!(true), Value::Null],
            vec![json!(2.5), json!("y"), json!(false), json!({"k": 1})],
        ],
    )
    .expect("format retained rows");
    assert_eq!(
        emitted.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let bytes = &STANDARD.decode(emitted.data_base64).expect("decode xlsx");
    // A zip container (PK magic), read back structurally the way React's
    // exportFormat test does: same sheet name, same header and cell text.
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let workbook = xlsx_entry(bytes, "xl/workbook.xml");
    assert!(workbook.contains("Sheet1"));
    let shared = xlsx_entry(bytes, "xl/sharedStrings.xml");
    for text in ["id", "name", "flag", "note", "x", "y", "{\"k\":1}"] {
        assert!(shared.contains(text), "shared strings lack {text:?}");
    }
    let sheet = xlsx_entry(bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<v>1</v>"));
    assert!(sheet.contains("<v>2.5</v>"));
}

#[test]
fn provided_xlsx_overlong_cell_fails_with_the_actionable_limit() {
    let long = "x".repeat(32_768);
    let err = format_rows_as_xlsx(&cols(&["a"]), &[vec![json!(long)]])
        .expect_err("overlong xlsx cell must fail");
    assert_eq!(
        err,
        ExportFormatError::XlsxFailed(
            "a cell exceeds Excel's 32767-character limit; shorten the value or export as CSV"
                .to_owned()
        )
    );
}

#[test]
fn provided_xlsx_too_many_columns_fails_with_the_worksheet_limits() {
    let names: Vec<String> = (0..16_385).map(|i| format!("c{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let err = format_rows_as_xlsx(&cols(&refs), &[]).expect_err("too many xlsx columns must fail");
    assert_eq!(
        err,
        ExportFormatError::XlsxFailed(
            "export exceeds Excel's worksheet limits (1048576 rows / 16384 columns)".to_owned()
        )
    );
}

#[test]
fn format_rows_as_text_csv_branch_joins_without_trailing_newline() {
    let columns = vec![ProvidedColumn {
        name: "a".to_owned(),
    }];
    let result = format_rows_as_text(
        "t",
        &columns,
        &[vec![json!(1)]],
        ExportDataFormat::Csv,
        None,
        None,
    )
    .expect("csv formats as text");
    assert_eq!(result.content, "a\n1");
    assert_eq!(result.extension, "csv");
    assert_eq!(result.mime_type, "text/csv");
}

#[test]
fn format_rows_as_text_refuses_binary_formats() {
    let columns = vec![ProvidedColumn {
        name: "a".to_owned(),
    }];
    for format in [ExportDataFormat::Xlsx, ExportDataFormat::Parquet] {
        let err = format_rows_as_text("t", &columns, &[], format, None, None)
            .expect_err("binary formats cannot format as text");
        assert_eq!(err, ExportFormatError::CannotFormatAsText { format });
        assert_eq!(
            err.to_string(),
            format!("formatRowsAsText cannot format '{format}' as text")
        );
    }
}

#[test]
fn format_rows_as_text_and_xlsx_refuse_empty_columns() {
    let err = format_rows_as_text("t", &[], &[], ExportDataFormat::Json, None, None)
        .expect_err("no columns must fail");
    assert_eq!(err, ExportFormatError::NoColumns);
    assert_eq!(err.to_string(), "export needs at least one column");
    let err = format_rows_as_xlsx(&[], &[]).expect_err("no columns must fail");
    assert_eq!(err, ExportFormatError::NoColumns);
}
