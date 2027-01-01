use super::*;

#[tokio::test]
async fn write_data_file_emits_progress_events() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item(
            "filtered",
            TableDataSource::Sql {
                sql: "SELECT id, name FROM users WHERE id > 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let events = CountingEvents::new();
    let dest = temp_file("out.csv");
    let n = write_data_file(
        &events,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    let seen = events.events.lock().unwrap();
    assert!(!seen.is_empty(), "progress must fire while streaming");
    assert!(seen.iter().all(|e| e.table == "filtered"));
    assert_eq!(seen.last().unwrap().rows_written, 2);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_emits_progress_events() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let events = CountingEvents::new();
    let dest = temp_file("out.xlsx");
    let n = crate::export::write_binary_file(
        &events,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Xlsx,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    let seen = events.events.lock().unwrap();
    assert!(!seen.is_empty(), "progress must fire while streaming");
    assert!(seen.iter().all(|e| e.table == "t"));
    assert_eq!(seen.last().unwrap().rows_written, 2);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

// --- Item 3a: binary dispatch + multi-plan guard ----------------------

#[tokio::test]
async fn write_data_file_rejects_binary_format() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item("t", TableDataSource::Table)],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.xlsx");
    let err = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Xlsx,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("write_binary_file")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_binary_file_rejects_text_format() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item("t", TableDataSource::Table)],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.csv");
    let err = crate::export::write_binary_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("write_data_file")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn run_single_export_refuses_binary_multi_plan() {
    // Defence in depth: even a direct caller bypassing prepare_export
    // must never get concatenated XLSX bytes.
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![
            table_item("a", TableDataSource::Table),
            table_item("b", TableDataSource::Table),
        ],
    );
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 2);
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.xlsx");
    let err = crate::export::run_single_export(
        &NoopEvents,
        &source,
        &req,
        &plans,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("zip")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_begin_failure_is_reported() {
    // The 16_385-column schema arrives over the SQL stream's
    // StatementStart, so the binary formatter's begin still fails.
    let wide: Vec<ColumnInfo> = (0..16_385).map(|i| col(&format!("c{i}"), "text")).collect();
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item(
            "wide",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, wide, vec![]);
    let dest = temp_file("out.xlsx");
    let err = crate::export::write_binary_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Xlsx,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("16385 columns")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_rows_before_start_fall_back_to_requested_columns() {
    // A stream that skips StatementStart still gets a header, from the
    // requested column names — and from col_0… when none were requested.
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![TableExportInput {
            table_name: "t".into(),
            schema: None,
            columns: vec!["id".into(), "name".into()],
            ddl: None,
            primary_key: None,
            source: TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        }],
    );
    let mut source = StubSource::new(false, false, two_cols(), two_rows());
    source.emit_start = false;
    let dest = temp_file("fallback.xlsx");
    let n = crate::export::write_binary_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Xlsx,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    let text = {
        let file = std::fs::File::open(&dest).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut out = String::new();
        for name in ["xl/worksheets/sheet1.xml", "xl/sharedStrings.xml"] {
            if let Ok(mut entry) = zip.by_name(name) {
                use std::io::Read as _;
                let mut s = String::new();
                entry.read_to_string(&mut s).unwrap();
                out.push_str(&s);
            }
        }
        out
    };
    assert!(
        text.contains("id") && text.contains("name"),
        "fallback header: {text}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());

    // No requested columns either: col_0 / col_1 stand in.
    let req2 = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let mut source2 = StubSource::new(false, false, two_cols(), two_rows());
    source2.emit_start = false;
    let dest2 = temp_file("fallback2.xlsx");
    crate::export::write_binary_file(
        &NoopEvents,
        &source2,
        &req2,
        &req2.tables[0],
        DataFormat::Xlsx,
        &dest2,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    let file = std::fs::File::open(&dest2).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    let mut text = String::new();
    use std::io::Read as _;
    entry.read_to_string(&mut text).unwrap();
    assert!(
        text.contains("col_0") && text.contains("col_1"),
        "col_N header: {text}"
    );
    let _ = std::fs::remove_dir_all(dest2.parent().unwrap());
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_row_wider_than_excel_columns_is_rejected() {
    // The canned row is wider than the schema: the library's column
    // limit surfaces as a friendly Validation error, not a panic.
    let wide_row: Vec<Option<Value>> = (0..17_000).map(|i| Some(Value::Integer(i))).collect();
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), vec![wide_row]);
    let dest = temp_file("wide.xlsx");
    let err = crate::export::write_binary_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Xlsx,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("worksheet limits")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_plan_data_file_rejects_ddl_prefix_for_binary() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item("t", TableDataSource::Table)],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.xlsx");
    let err = crate::export::write_plan_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Xlsx,
        Some("CREATE TABLE t (id INT);"),
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("DDL prefix")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn run_single_export_single_csv_plan_goes_through_dispatch() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item("users", TableDataSource::Table)],
    );
    let plans = build_file_plans(&req).unwrap();
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.csv");
    let n = crate::export::run_single_export(
        &NoopEvents,
        &source,
        &req,
        &plans,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "id,name\n1,a\n2,\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn run_single_export_merges_text_plans_with_banners() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![
            table_item("a", TableDataSource::Table),
            table_item("b", TableDataSource::Table),
        ],
    );
    let plans = build_file_plans(&req).unwrap();
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.csv");
    let n = crate::export::run_single_export(
        &NoopEvents,
        &source,
        &req,
        &plans,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 4);
    let text = std::fs::read_to_string(&dest).unwrap();
    assert!(text.contains("-- ===== a.csv ====="), "{text}");
    assert!(text.contains("-- ===== b.csv ====="), "{text}");
    assert_eq!(text.matches("id,name").count(), 2, "{text}");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn run_single_export_single_ddl_plan_writes_text() {
    let mut item = table_item("users", TableDataSource::Table);
    item.ddl = Some("CREATE TABLE users (id INT);".into());
    let req = request(ExportMode::StructureOnly, DataFormat::Csv, vec![item]);
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 1);
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.sql");
    let n = crate::export::run_single_export(
        &NoopEvents,
        &source,
        &req,
        &plans,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 0);
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "CREATE TABLE users (id INT);"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn run_zip_export_writes_csv_entries() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![
            table_item("a", TableDataSource::Table),
            table_item("b", TableDataSource::Table),
        ],
    );
    let plans = build_file_plans(&req).unwrap();
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.zip");
    let n = crate::export::run_zip_export(
        &NoopEvents,
        &source,
        &req,
        &plans,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 4);
    let file = std::fs::File::open(&dest).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert_eq!(zip.file_names().collect::<Vec<_>>(), vec!["a.csv", "b.csv"]);
    let mut entry = zip.by_name("a.csv").unwrap();
    let mut text = String::new();
    use std::io::Read as _;
    entry.read_to_string(&mut text).unwrap();
    assert_eq!(text, "id,name\n1,a\n2,\n");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}
