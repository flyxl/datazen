use super::*;

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_sql_source_writes_xlsx() {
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
    let dest = temp_file("out.xlsx");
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
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 1);
    assert!(dest.exists(), "xlsx file written");
    let file = std::fs::File::open(&dest).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert!(zip.by_name("xl/worksheets/sheet1.xml").is_ok());
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

/// T1 gating proof: with `export` but WITHOUT `export-xlsx`, an XLSX
/// request is a clear validation error naming the missing feature —
/// not a panic, not a silent fallback to another format, and no file
/// is created. A Parquet-specific error-path test cannot exist yet:
/// `DataFormat::Parquet` lands in T2; its error path is verified in
/// T2/T5, with the gating mechanism proven here via Xlsx.
#[cfg(not(feature = "export-xlsx"))]
#[tokio::test]
async fn write_binary_file_xlsx_without_export_xlsx_feature_is_a_clear_error() {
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
        matches!(err, ExportError::Validation(ref m) if m.contains("export-xlsx")),
        "unexpected error: {err:?}"
    );
    assert!(!dest.exists(), "a rejected export must not create its file");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[test]
fn prepare_export_forces_zip_for_multi_plan_xlsx() {
    let req = request(
        ExportMode::DataAndStructure,
        DataFormat::Xlsx,
        vec![table_item("users", TableDataSource::Table)],
    );
    let (plans, use_zip) = prepare_export(&req).unwrap();
    assert_eq!(plans.len(), 2);
    assert!(use_zip, "DDL .sql + data .xlsx must zip");
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn run_zip_export_writes_xlsx_entries() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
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
    let zip = zip::ZipArchive::new(file).unwrap();
    let names: Vec<String> = zip.file_names().map(str::to_string).collect();
    assert_eq!(names, vec!["a.xlsx".to_string(), "b.xlsx".to_string()]);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[test]
fn stream_formatter_xlsx_header_is_empty_by_construction() {
    // Binary formats never go through the text formatter (write_data_file
    // rejects them first); the Xlsx arms in StreamFormatter only exist
    // so construction cannot panic if one is ever routed here.
    let mut f =
        crate::export::StreamFormatter::new(DataFormat::Xlsx, "t".into(), None, test_driver());
    assert_eq!(f.header(&["id".to_string()]), "");
}

#[cfg(feature = "export-xlsx")]
/// Read back a `write_binary_file` product for table "t": it must be a
/// valid zip containing the sheet XML, and calamine must read exactly
/// header ["id", "name"] plus the two canned rows.
fn assert_xlsx_has_two_rows(dest: &std::path::Path) {
    assert!(dest.exists(), "xlsx file written");
    let file = std::fs::File::open(dest).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert!(zip.by_name("xl/worksheets/sheet1.xml").is_ok());
    drop(zip);
    let mut workbook: calamine::Xlsx<_> =
        calamine::open_workbook(dest).expect("calamine opens the produced file");
    use calamine::{DataType, Reader};
    let range = workbook.worksheet_range("t").expect("sheet t exists");
    let rows: Vec<&[calamine::Data]> = range.rows().collect();
    assert_eq!(rows.len(), 3, "header + two data rows");
    let header: Vec<String> = rows[0]
        .iter()
        .map(|c| c.as_string().expect("header is a string"))
        .collect();
    assert_eq!(header, ["id", "name"]);
    assert_eq!(rows[1][0], calamine::Data::Float(1.0), "integer read back");
    assert_eq!(
        rows[1][1],
        calamine::Data::String("a".to_string()),
        "string read back"
    );
    assert_eq!(
        rows[2][0],
        calamine::Data::Float(2.0),
        "second row read back"
    );
    assert_eq!(rows[2][1], calamine::Data::Empty, "null reads back empty");
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_without_done_still_finishes_xlsx() {
    // The Done event never arrives: only the finish() fallback at the
    // end of write_binary_file can save the workbook — without it no
    // file would exist at all, since XlsxFormatter only writes on
    // finish(). A Provided source cannot exercise this: its fetcher
    // always emits Done and never touches the backend, so the stream
    // is withheld here through StubSource behind a SQL source, the
    // same seam as the emit_start fallback test above.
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
    let mut source = StubSource::new(false, false, two_cols(), two_rows());
    source.emit_done = false;
    let dest = temp_file("no-done.xlsx");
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
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 1);
    assert_xlsx_has_two_rows(&dest);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn write_binary_file_done_arriving_finishes_xlsx_once() {
    // Control for the fallback test: same stream with Done delivered,
    // so finish() runs in the Done handler and the end-of-function
    // fallback must not run it again. "Once" is enforced by the
    // `finished` counter gate in write_binary_file (Done handler only
    // on fetch_add == 0, fallback only on load == 0), which has no
    // external probe without instrumenting production code; what this
    // pins is the observable contract — Ok and exactly one valid,
    // complete workbook with the exact contents.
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
    assert!(source.emit_done, "emit_done defaults to true");
    let dest = temp_file("done.xlsx");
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
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 1);
    assert_xlsx_has_two_rows(&dest);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[cfg(feature = "export-xlsx")]
#[tokio::test]
async fn run_single_export_cancels_mid_stream_and_removes_partial_xlsx() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Xlsx,
        vec![table_item("t", TableDataSource::Table)],
    );
    let plans = build_file_plans(&req).unwrap();
    let token = CancelToken::new();
    let source =
        CancellingSource::new(two_cols(), one_row(1, "a"), one_row(2, "b"), token.clone());
    let dest = temp_file("out.xlsx");
    let err =
        crate::export::run_single_export(&NoopEvents, &source, &req, &plans, &dest, &token)
            .await
            .unwrap_err();
    assert!(
        matches!(err, ExportError::Cancelled),
        "unexpected error: {err:?}"
    );
    assert!(
        !dest.exists(),
        "a cancelled export must not leave a partial file"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}
