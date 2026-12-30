//! Exercise the native formatters with the retained-row inputs.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use datazen_ui::platform::export_format::{
    format_rows_as_text, format_rows_as_xlsx, ProvidedColumn,
};
use datazen_ui_api::BatchExportDataFormat as ExportDataFormat;
use serde_json::{json, Value};
#[path = "common/retained_export.rs"]
mod retained_export;
use retained_export::{cols, xlsx_entry};

#[test]
fn audit_provided_csv_header_rows_and_escaping() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["id", "note"]),
        &[
            vec![json!(1), json!("a,b")],
            vec![json!(2), json!("=2+2")],
            vec![json!(3), Value::Null],
        ],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.mime_type, "text/csv");
    assert_eq!(
        emitted.content.as_str(),
        "id,note\n1,\"a,b\"\n2,\"=2+2\"\n3,"
    );
}

#[test]
fn audit_provided_csv_integral_float_renders_1_point_0() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["v"]),
        &[vec![json!(1.0)]],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.content, "v\n1.0");
}

#[test]
fn audit_provided_csv_exponent_1e21_matches_js() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["v"]),
        &[vec![json!(1e21)]],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.content, "v\n1e+21");
}

#[test]
fn audit_provided_csv_ragged_row_follows_the_positional_contract() {
    let emitted = format_rows_as_text(
        "t",
        &cols(&["a", "b"]),
        &[vec![json!(1)], vec![json!(1), json!(2), json!(3)]],
        ExportDataFormat::Csv,
        Some("postgres"),
        None,
    )
    .expect("format retained rows");
    assert_eq!(emitted.content, "a,b\n1,\n1,2");
}

#[test]
fn audit_provided_xlsx_workbook_is_named_sheet1() {
    // React: `book_append_sheet(wb, ws, 'Sheet1')` — the sheet is
    // always `Sheet1`, whatever the table is called.
    let emitted =
        format_rows_as_xlsx(&cols(&["id"]), &[vec![json!(1)]]).expect("format retained rows");
    assert_eq!(
        emitted.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let workbook = xlsx_entry(
        &STANDARD.decode(emitted.data_base64).expect("decode xlsx"),
        "xl/workbook.xml",
    );
    assert!(
        workbook.contains("name=\"Sheet1\""),
        "workbook names its sheet Sheet1: {workbook}"
    );
}

#[test]
fn audit_provided_xlsx_cells_match_the_rows_structurally() {
    // XLSX bytes differ from SheetJS by design, so parity is
    // structural: the workbook is a valid zip whose sheet holds the
    // same cells — strings in the shared table, the number as a numeric
    // cell, the boolean as a `b` cell, null as no cell at all.
    let emitted = format_rows_as_xlsx(
        &cols(&["id", "name", "ok"]),
        &[
            vec![json!(42), json!("Alice"), json!(true)],
            vec![Value::Null, json!("Bob"), json!(false)],
        ],
    )
    .expect("format retained rows");
    let bytes = &STANDARD.decode(emitted.data_base64).expect("decode xlsx");
    assert_eq!(&bytes[..4], b"PK\x03\x04", "an xlsx is a zip");
    let strings = xlsx_entry(bytes, "xl/sharedStrings.xml");
    for expected in ["id", "name", "ok", "Alice", "Bob"] {
        assert!(strings.contains(expected), "shared strings hold {expected}");
    }
    let sheet = xlsx_entry(bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<v>42</v>"), "number cell: {sheet}");
    assert!(sheet.contains("t=\"b\""), "boolean cell: {sheet}");
    // A null cell writes nothing: no cell element references row 2
    // column A beyond the header/number rows' own cells.
    assert!(!sheet.contains("<c r=\"A3\""), "null stays blank: {sheet}");
}

#[test]
fn audit_provided_xlsx_base64_round_trips_through_base64_to_bytes() {
    let formatted = format_rows_as_xlsx(
        &[ProvidedColumn {
            name: "id".to_owned(),
        }],
        &[vec![json!(7)]],
    )
    .expect("xlsx");
    let bytes = datazen_ui_api::base64_to_bytes(&formatted.data_base64).expect("decode");
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    assert!(xlsx_entry(&bytes, "xl/worksheets/sheet1.xml").contains("<v>7</v>"));
}

#[test]
fn audit_provided_xlsx_empty_rows_still_has_the_header() {
    let emitted = format_rows_as_xlsx(&cols(&["id", "name"]), &[]).expect("format retained rows");
    let strings = xlsx_entry(
        &STANDARD.decode(emitted.data_base64).expect("decode xlsx"),
        "xl/sharedStrings.xml",
    );
    assert!(strings.contains("id") && strings.contains("name"));
}

#[test]
fn audit_tsv_tabs_and_line_breaks_become_spaces() {
    // `escapeTsvField`: null is empty, objects as JSON, then tabs and
    // line breaks become spaces (carriage returns are dropped).
    let out = format_rows_as_text(
        "t",
        &cols(&["a", "b"]),
        &[vec![json!("x\ty\nz\rw"), json!({"k": 1})]],
        ExportDataFormat::Tsv,
        None,
        None,
    )
    .expect("tsv");
    assert_eq!(out.mime_type, "text/tab-separated-values");
    assert_eq!(out.content, "a\tb\nx y zw\t{\"k\":1}");
}

#[test]
fn audit_json_top_level_keys_follow_column_order() {
    // `rowsAsRecords` builds `{ column: value }` in column order; the
    // top level is built by hand here for exactly that reason.
    let out = format_rows_as_text(
        "t",
        &cols(&["b", "a"]),
        &[vec![json!(1), json!(2)]],
        ExportDataFormat::Json,
        None,
        None,
    )
    .expect("json");
    assert_eq!(out.mime_type, "application/json");
    let b = out.content.find("\"b\"").expect("b key");
    let a = out.content.find("\"a\"").expect("a key");
    assert!(b < a, "column order, not sorted: {}", out.content);
    assert_eq!(out.content, "[\n  {\n    \"b\": 1,\n    \"a\": 2\n  }\n]");
}

#[test]
fn audit_json_nested_object_keys_are_sorted_pinned_divergence() {
    // Pinned divergence: a nested object renders through serde_json,
    // whose map order is sorted — JS `JSON.stringify` keeps insertion
    // order (`{"z": 1, "a": 2}`). The wire `Value` has already lost
    // the original key order, so no mirror can recover it.
    let out = format_rows_as_text(
        "t",
        &cols(&["data"]),
        &[vec![json!({"z": 1, "a": 2})]],
        ExportDataFormat::Json,
        None,
        None,
    )
    .expect("json");
    let a = out.content.find("\"a\"").expect("a key");
    let z = out.content.find("\"z\"").expect("z key");
    assert!(a < z, "nested keys sort: {}", out.content);
}

#[test]
fn audit_json_empty_rows_is_an_empty_array() {
    let out = format_rows_as_text("t", &cols(&["a"]), &[], ExportDataFormat::Json, None, None)
        .expect("json");
    assert_eq!(out.content, "[]");
}

#[test]
fn audit_markdown_escapes_pipes_and_line_breaks() {
    // The one serializer's Markdown branch (DB-10): `|` → `\|`,
    // line breaks → `<br>`, header plus a `---` separator row.
    let out = format_rows_as_text(
        "t",
        &cols(&["a|b", "c"]),
        &[vec![json!("x\ny"), json!(1)]],
        ExportDataFormat::Markdown,
        None,
        None,
    )
    .expect("markdown");
    assert_eq!(out.mime_type, "text/markdown");
    assert_eq!(out.content, "| a\\|b | c |\n| --- | --- |\n| x<br>y | 1 |");
}

#[test]
fn audit_sql_insert_batches_every_500_rows() {
    // `SQL_INSERT_BATCH_SIZE` is 500 (TablePlus-style): 501 rows make
    // two INSERT statements inside one BEGIN/COMMIT transaction.
    let rows: Vec<Vec<Value>> = (0..501).map(|i| vec![json!(i)]).collect();
    let out = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &rows,
        ExportDataFormat::SqlInsert,
        Some("postgres"),
        None,
    )
    .expect("insert");
    assert_eq!(out.mime_type, "text/sql");
    assert_eq!(out.content.matches("INSERT INTO").count(), 2);
    assert!(out
        .content
        .starts_with("BEGIN;\nINSERT INTO \"t\" (\"id\") VALUES\n  (0),"));
    assert!(out.content.ends_with(";\nCOMMIT;"));
}

#[test]
fn audit_sql_insert_empty_rows_is_begin_then_commit() {
    let out = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &[],
        ExportDataFormat::SqlInsert,
        None,
        None,
    )
    .expect("insert");
    assert_eq!(out.content, "BEGIN;\nCOMMIT;");
}

#[test]
fn audit_sql_insert_mysql_backslash_escapes() {
    // MySQL-family escaper, three passes: `\` → `\\`, `"` → `\"`,
    // `'` → `''`; identifiers quote with backticks.
    let out = format_rows_as_text(
        "t",
        &cols(&["c"]),
        &[vec![json!("a\\b\"c'd")]],
        ExportDataFormat::SqlInsert,
        Some("mysql"),
        None,
    )
    .expect("insert");
    assert_eq!(
        out.content,
        "BEGIN;\nINSERT INTO `t` (`c`) VALUES\n  ('a\\\\b\\\"c''d');\nCOMMIT;"
    );
}

#[test]
fn audit_sql_insert_sqlserver_brackets_and_transaction() {
    let out = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &[vec![json!(1)]],
        ExportDataFormat::SqlInsert,
        Some("sqlserver"),
        None,
    )
    .expect("insert");
    assert_eq!(
        out.content,
        "BEGIN TRANSACTION;\nINSERT INTO [t] ([id]) VALUES\n  (1);\nCOMMIT;"
    );
}

#[test]
fn audit_sql_update_primary_key_wins_over_first_column() {
    // The caller's `primaryKey`, when it is among the exported
    // columns, is the key — not the first column.
    let out = format_rows_as_text(
        "t",
        &cols(&["id", "email", "name"]),
        &[vec![json!(1), json!("a@x"), json!("n")]],
        ExportDataFormat::SqlUpdate,
        Some("postgres"),
        Some("email"),
    )
    .expect("update");
    assert_eq!(
        out.content,
        "BEGIN;\nUPDATE \"t\" SET \"id\" = 1, \"name\" = 'n' WHERE \"email\" = 'a@x';\nCOMMIT;"
    );
}

#[test]
fn audit_sql_update_without_primary_key_uses_first_column() {
    // Pinned divergence: React also checks a column's `isPrimaryKey`
    // between the caller's key and the first column; `ProvidedColumn`
    // is name-only, so that middle step is unavailable here and the
    // mirror falls back straight to the first column.
    let out = format_rows_as_text(
        "t",
        &cols(&["id", "name"]),
        &[vec![json!(1), json!("n")]],
        ExportDataFormat::SqlUpdate,
        Some("postgres"),
        None,
    )
    .expect("update");
    assert_eq!(
        out.content,
        "BEGIN;\nUPDATE \"t\" SET \"name\" = 'n' WHERE \"id\" = 1;\nCOMMIT;"
    );
}

#[test]
fn audit_sql_update_single_column_table_has_nothing_to_set() {
    let err = format_rows_as_text(
        "t",
        &cols(&["id"]),
        &[vec![json!(1)]],
        ExportDataFormat::SqlUpdate,
        None,
        None,
    )
    .expect_err("single-column update must fail");
    assert_eq!(
        err.to_string(),
        "sql_update export needs at least one non-key column to SET"
    );
}

#[test]
fn audit_format_text_csv_joins_without_trailing_newline() {
    // `formatRowsAsText` joins lines with no trailing newline — unlike
    // the exporter's own `\n`-terminated `csv_cell` emission, which is
    // why the exporter never calls this branch for CSV.
    let out = format_rows_as_text(
        "t",
        &cols(&["a", "b"]),
        &[vec![json!(1), json!(2)]],
        ExportDataFormat::Csv,
        None,
        None,
    )
    .expect("csv");
    assert_eq!(out.content, "a,b\n1,2");
}

#[test]
fn audit_format_text_refuses_binary_formats() {
    for format in [ExportDataFormat::Xlsx, ExportDataFormat::Parquet] {
        let err = format_rows_as_text("t", &cols(&["a"]), &[], format, None, None)
            .expect_err("binary format as text must fail");
        assert_eq!(
            err.to_string(),
            format!("formatRowsAsText cannot format '{format}' as text")
        );
    }
}

#[test]
fn audit_format_text_and_xlsx_require_columns() {
    let err = format_rows_as_text("t", &[], &[], ExportDataFormat::Csv, None, None)
        .expect_err("no columns must fail");
    assert_eq!(err.to_string(), "export needs at least one column");
    let err = format_rows_as_xlsx(&[], &[]).expect_err("no columns must fail");
    assert_eq!(err.to_string(), "export needs at least one column");
}
