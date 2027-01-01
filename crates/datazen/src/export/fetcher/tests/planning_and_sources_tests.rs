use super::*;

#[test]
fn archive_entry_names_keep_the_format_and_cannot_leave_staging() {
    let request = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![
            table_item("../events", TableDataSource::Table),
            table_item("_events", TableDataSource::Table),
            table_item("events", TableDataSource::Table),
            table_item("events", TableDataSource::Table),
        ],
    );
    let (plans, zip) = prepare_export(&request).unwrap();
    assert!(zip);
    assert_eq!(
        plans.iter().map(FilePlan::filename).collect::<Vec<_>>(),
        ["_events.csv", "_events.1.csv", "events.csv", "events.1.csv"]
    );
}

// --- stream_sql_source: guard + streaming -----------------------------

#[tokio::test]
async fn sql_source_streams_valid_sql() {
    let source = StubSource::new(true, true, two_cols(), two_rows());
    let (callback, events) = collect_events();
    stream_sql_source(
        &source,
        "s",
        "SELECT id, name FROM users WHERE id > 1",
        None,
        None,
        &callback,
    )
    .await
    .unwrap();
    assert_eq!(
        *source.streamed_sql.lock().unwrap(),
        vec!["SELECT id, name FROM users WHERE id > 1".to_string()]
    );
    assert_eq!(events.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn sql_source_rejects_drop_under_guard() {
    let source = StubSource::new(true, true, two_cols(), two_rows());
    let (callback, _) = collect_events();
    let err = stream_sql_source(&source, "s", "DROP TABLE users", None, None, &callback)
        .await
        .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(_)),
        "unexpected error: {err:?}"
    );
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn sql_source_rejects_where_less_delete_in_safe_mode() {
    let source = StubSource::new(true, true, two_cols(), two_rows());
    let (callback, _) = collect_events();
    let err = stream_sql_source(&source, "s", "DELETE FROM users", None, None, &callback)
        .await
        .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(_)),
        "unexpected: {err:?}"
    );
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn sql_source_rejects_empty_sql() {
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let (callback, _) = collect_events();
    let err = stream_sql_source(&source, "s", "   ", None, None, &callback)
        .await
        .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(_)),
        "unexpected: {err:?}"
    );
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn sql_source_guard_only_applies_under_read_only_or_safe_mode() {
    // Same DROP passes the guard when neither flag is set: check_sql is
    // a no-op there, so the statement reaches the backend.
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let (callback, _) = collect_events();
    stream_sql_source(&source, "s", "DROP TABLE users", None, None, &callback)
        .await
        .unwrap();
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn table_source_resolves_to_sql_source_with_built_select() {
    let mut req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![TableExportInput {
            table_name: "users".into(),
            schema: None,
            columns: vec!["id".into(), "name".into()],
            ddl: None,
            source: TableDataSource::Table,
            primary_key: None,
        }],
    );
    req.database_type = Some("mysql".into());
    let (sql, database, schema) = resolve_sql_source(&req, &req.tables[0]).unwrap();
    assert_eq!(sql, "SELECT `id`, `name` FROM `users`");
    assert_eq!(database, None);
    assert_eq!(schema, None);
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let (callback, _) = collect_events();
    stream_sql_source(
        &source,
        "s",
        &sql,
        database.as_deref(),
        schema.as_deref(),
        &callback,
    )
    .await
    .unwrap();
    assert_eq!(
        *source.streamed_sql.lock().unwrap(),
        vec!["SELECT `id`, `name` FROM `users`".to_string()]
    );
}

// --- DTO: serde ---------------------------------------------------------

#[test]
fn old_request_without_source_parses_as_table() {
    let json = serde_json::json!({
        "dbSessionId": "s",
        "mode": "data_only",
        "dataFormat": "csv",
        "outputMode": "single",
        "tables": [{ "tableName": "users", "columns": ["id"] }],
    });
    let req: ExportTablesRequest = serde_json::from_value(json).unwrap();
    assert!(matches!(req.tables[0].source, TableDataSource::Table));
}

#[test]
fn sql_source_round_trips_with_explicit_type_tag() {
    let sql = TableDataSource::Sql {
        sql: "SELECT 1".into(),
    };
    assert_eq!(
        serde_json::to_value(&sql).unwrap(),
        serde_json::json!({ "type": "sql", "sql": "SELECT 1" })
    );
    let json = serde_json::json!({
        "dbSessionId": "s",
        "mode": "data_only",
        "dataFormat": "json",
        "outputMode": "single",
        "tables": [{
            "tableName": "q",
            "source": { "type": "sql", "sql": "SELECT 1" },
        }],
    });
    let req: ExportTablesRequest = serde_json::from_value(json).unwrap();
    assert!(matches!(
        req.tables[0].source,
        TableDataSource::Sql { ref sql } if sql == "SELECT 1"
    ));
}

#[test]
fn provided_source_fails_to_deserialize() {
    // Rust no longer accepts a provided source at all: a request
    // carrying one fails in the deserialization layer, before any
    // planning or file work. The frontend formats provided rows
    // itself and never sends them here.
    let json = serde_json::json!({
        "dbSessionId": "s",
        "mode": "data_only",
        "dataFormat": "json",
        "outputMode": "single",
        "tables": [{
            "tableName": "provided",
            "source": {
                "type": "provided",
                "columns": [{ "name": "id", "dataType": "int4", "nullable": false }],
                "rows": [[1], [2]],
            },
        }],
    });
    let err = serde_json::from_value::<ExportTablesRequest>(json).unwrap_err();
    assert!(
        err.to_string().contains("unknown variant"),
        "unexpected error: {err}"
    );
    let source_json = serde_json::json!({
        "type": "provided",
        "columns": [],
        "rows": [],
    });
    assert!(serde_json::from_value::<TableDataSource>(source_json).is_err());
}

#[tokio::test]
async fn resolve_sql_source_carries_database_and_schema_target() {
    // Cross-database routing: the request database and the winning
    // schema reach stream_query as the statement's SqlTarget, so a
    // second database never exports the session database's rows.
    let mut req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![TableExportInput {
            table_name: "users".into(),
            schema: Some("s2".into()),
            columns: vec![],
            ddl: None,
            source: TableDataSource::Table,
            primary_key: None,
        }],
    );
    req.database = Some("db2".into());
    req.schema = Some("public".into());
    let (sql, database, schema) = resolve_sql_source(&req, &req.tables[0]).unwrap();
    assert_eq!(database.as_deref(), Some("db2"));
    // Per-table schema wins over the request default.
    assert_eq!(schema.as_deref(), Some("s2"));
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let (callback, _) = collect_events();
    stream_sql_source(
        &source,
        "s",
        &sql,
        database.as_deref(),
        schema.as_deref(),
        &callback,
    )
    .await
    .unwrap();
    assert_eq!(
        *source.streamed_targets.lock().unwrap(),
        vec![(Some("db2".to_string()), Some("s2".to_string()))]
    );

    // SQL source with no per-table schema falls back to the request
    // schema, with the request database still carried.
    let req2 = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item(
            "q",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let mut req2 = req2;
    req2.database = Some("db2".into());
    req2.schema = Some("public".into());
    let (sql2, database2, schema2) = resolve_sql_source(&req2, &req2.tables[0]).unwrap();
    assert_eq!(sql2, "SELECT 1");
    assert_eq!(database2.as_deref(), Some("db2"));
    assert_eq!(schema2.as_deref(), Some("public"));
    let source2 = StubSource::new(false, false, two_cols(), two_rows());
    let (callback2, _) = collect_events();
    stream_sql_source(
        &source2,
        "s",
        &sql2,
        database2.as_deref(),
        schema2.as_deref(),
        &callback2,
    )
    .await
    .unwrap();
    assert_eq!(
        *source2.streamed_targets.lock().unwrap(),
        vec![(Some("db2".to_string()), Some("public".to_string()))]
    );
}

// --- File planning: DDL semantics --------------------------------------

#[test]
fn build_file_plans_table_source_regression() {
    let req = request(
        ExportMode::DataAndStructure,
        DataFormat::Csv,
        vec![TableExportInput {
            table_name: "users".into(),
            schema: None,
            columns: vec!["id".into()],
            ddl: Some("CREATE TABLE users (id INT);".into()),
            source: TableDataSource::Table,
            primary_key: None,
        }],
    );
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].filename(), "users.sql");
    assert_eq!(plans[1].filename(), "users.csv");
}

#[test]
fn build_file_plans_sql_source_structure_needs_explicit_ddl() {
    let req = request(
        ExportMode::StructureOnly,
        DataFormat::Csv,
        vec![table_item(
            "q",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let err = build_file_plans(&req).unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("explicit ddl")),
        "unexpected error: {err:?}"
    );
}

#[test]
fn build_file_plans_sql_source_with_explicit_ddl_uses_it() {
    let mut item = table_item(
        "q",
        TableDataSource::Sql {
            sql: "SELECT 1".into(),
        },
    );
    item.ddl = Some("CREATE TABLE q (id INT);".into());
    let req = request(
        ExportMode::DataAndStructure,
        DataFormat::SqlInsert,
        vec![item],
    );
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].filename(), "q.sql");
}

#[test]
fn build_file_plans_data_and_structure_without_ddl_fails_for_sql_source() {
    // The error-propagation arm of ddl_for_structure in both
    // DataAndStructure branches (SqlInsert and the DDL+data split).
    for format in [DataFormat::SqlInsert, DataFormat::Csv] {
        let req = request(
            ExportMode::DataAndStructure,
            format,
            vec![table_item(
                "q",
                TableDataSource::Sql {
                    sql: "SELECT 1".into(),
                },
            )],
        );
        let err = build_file_plans(&req).unwrap_err();
        assert!(
            matches!(err, ExportError::Validation(ref m) if m.contains("explicit ddl")),
            "unexpected error for {format:?}: {err:?}"
        );
    }
}

#[test]
fn build_file_plans_table_source_structure_without_ddl_uses_placeholder() {
    // Table sources keep the historical placeholder: a real table
    // exists, so the file names what could not be retrieved.
    let req = request(
        ExportMode::StructureOnly,
        DataFormat::Csv,
        vec![table_item("users", TableDataSource::Table)],
    );
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].filename(), "users.sql");
    match &plans[0] {
        FilePlan::Ddl { text, .. } => {
            assert!(text.contains("DDL unavailable for users"), "{text}");
        }
        other => panic!("expected a DDL plan, got {other:?}"),
    }
}

#[test]
fn build_file_plans_table_source_data_only_sql_insert() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::SqlInsert,
        vec![table_item("users", TableDataSource::Table)],
    );
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].filename(), "users.sql");
}

#[test]
fn prepare_export_rejects_malformed_sources_early() {
    let bad_sql = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item("q", TableDataSource::Sql { sql: "  ".into() })],
    );
    assert!(prepare_export(&bad_sql).is_err());
    let empty = request(ExportMode::DataOnly, DataFormat::Csv, vec![]);
    assert!(matches!(
        prepare_export(&empty).unwrap_err(),
        ExportError::Validation(_)
    ));
}

#[test]
fn build_file_plans_sql_update_structure_merges_into_one_sql_file() {
    // Like SqlInsert: DDL is a prefix in the same .sql file, so the DDL
    // plan and the data plan never collide on "{table}.sql".
    let mut item = table_item("users", TableDataSource::Table);
    item.ddl = Some("CREATE TABLE users (id INT);".into());
    let req = request(
        ExportMode::DataAndStructure,
        DataFormat::SqlUpdate,
        vec![item],
    );
    let plans = build_file_plans(&req).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].filename(), "users.sql");
    match &plans[0] {
        FilePlan::Data { ddl_prefix, .. } => {
            assert!(ddl_prefix.as_deref().unwrap().contains("CREATE TABLE"));
        }
        other => panic!("expected a data plan, got {other:?}"),
    }
}

#[test]
fn data_format_extensions_and_binary_flag() {
    assert_eq!(DataFormat::Csv.extension(), "csv");
    assert_eq!(DataFormat::Tsv.extension(), "tsv");
    assert_eq!(DataFormat::Json.extension(), "json");
    assert_eq!(DataFormat::Markdown.extension(), "md");
    assert_eq!(DataFormat::SqlInsert.extension(), "sql");
    assert_eq!(DataFormat::SqlUpdate.extension(), "sql");
    assert_eq!(DataFormat::Xlsx.extension(), "xlsx");
    assert!(DataFormat::Xlsx.is_binary());
    assert_eq!(DataFormat::Parquet.extension(), "parquet");
    assert!(DataFormat::Parquet.is_binary());
    for format in [
        DataFormat::Csv,
        DataFormat::Tsv,
        DataFormat::Json,
        DataFormat::Markdown,
        DataFormat::SqlInsert,
        DataFormat::SqlUpdate,
    ] {
        assert!(!format.is_binary(), "{format:?} must be text");
    }
    // Serde names are the snake_case wire names the frontend sends.
    assert_eq!(
        serde_json::to_string(&DataFormat::SqlUpdate).unwrap(),
        "\"sql_update\""
    );
    assert_eq!(
        serde_json::from_str::<DataFormat>("\"xlsx\"").unwrap(),
        DataFormat::Xlsx
    );
    assert_eq!(
        serde_json::to_string(&DataFormat::Parquet).unwrap(),
        "\"parquet\""
    );
    assert_eq!(
        serde_json::from_str::<DataFormat>("\"parquet\"").unwrap(),
        DataFormat::Parquet
    );
}

#[test]
fn validate_export_path_still_refuses_illegal_extension() {
    // T2 added "parquet" to the allow-list; the old ".parquet refused"
    // assertion is replaced by the invariant it used to pin: unknown
    // extensions are still rejected, and an extension-less path is.
    for ext in ["tsv", "md", "xlsx", "parquet", "csv", "json", "sql", "zip"] {
        let path = std::path::PathBuf::from(format!("export.{ext}"));
        assert!(
            crate::export::validate_export_path(&path).is_ok(),
            ".{ext} must be allowed"
        );
    }
    assert!(
        crate::export::validate_export_path(std::path::Path::new("export.exe")).is_err(),
        "unknown extensions must stay rejected"
    );
    assert!(
        crate::export::validate_export_path(std::path::Path::new("export")).is_err(),
        "extension-less paths must stay rejected"
    );
}
