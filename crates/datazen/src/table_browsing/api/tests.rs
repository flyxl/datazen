use super::*;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::{ColumnSchema, TableOptions};
use std::sync::Arc;

fn context() -> RequestContext {
    use crate::shared::id::{ClientInstanceId, OrganizationId, PrincipalId, RequestId};
    RequestContext::new(
        OrganizationId::new("org-1"),
        PrincipalId::new("user-1"),
        None,
        ClientInstanceId::new("client-1"),
        RequestId::new("req-1"),
        None,
    )
}

fn table_context() -> RowChangeTableContext {
    RowChangeTableContext {
        connection_id: "conn-1".into(),
        db_session_id: "session-1".into(),
        driver_type: "postgres".into(),
        database: Some("app".into()),
        schema: None,
        table: "users".into(),
    }
}

fn column(name: &str, data_type: &str, primary: bool) -> ColumnSchema {
    ColumnSchema {
        name: name.into(),
        data_type: data_type.into(),
        nullable: !primary,
        default_value: None,
        comment: None,
        is_primary_key: primary,
        is_auto_increment: false,
    }
}

fn schema() -> TableSchema {
    TableSchema {
        table_name: "users".into(),
        columns: vec![column("id", "integer", true), column("name", "text", false)],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: TableOptions::default(),
    }
}

fn shape<'a>() -> ReadQueryShape<'a> {
    ReadQueryShape {
        page: 0,
        page_size: 10,
        filters: None,
        sorts: None,
        filter_logic: None,
        raw_where: None,
        count_strategy: None,
        default_order_columns: None,
        native_default_order: NativeTableDefaultOrder::Driver,
        after_key: None,
        require_keyset: false,
        cursor_depth: 0,
        skip_count: false,
    }
}

fn driver() -> Arc<MockDriver> {
    MockDriver::new("postgres", MockDriverOptions::default())
}

#[tokio::test]
async fn legacy_artifacts_do_not_supply_sql_null_proof() {
    let runner = ScriptedRunner {
        outputs: vec![json!({
            "kind": "commandResult", "data": {"results": [{
                "columns": [{}, {}, {}], "rows": [[null, "", [65, 67]]],
                "verifiedSqlNulls": [[true, false, false]]
            }]}
        })],
    };
    let binding = target_binding(&table_context(), None, Counter::new(1));
    let (statements, provenance) = query_table_rows(
        &context(),
        &runner,
        &binding,
        "SELECT 1",
        SqlTarget::default(),
    )
    .await
    .expect("legacy rows");
    assert_eq!(provenance, NativeRowProvenance::Unconfirmed);
    assert_eq!(
        statements[&0][0],
        vec![
            None,
            Some(Value::String(String::new())),
            Some(Value::Bytes(vec![65, 67]))
        ]
    );
}

#[test]
fn native_unordered_cannot_be_resorted_by_keyset_or_a_reused_cursor() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            supports_keyset_pagination: true,
            ..MockDriverOptions::default()
        },
    );
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let prepare = |shape| {
        assemble_statements(
            driver.as_ref(),
            &dialect,
            &schema,
            "app",
            None,
            "users",
            shape,
        )
    };
    let none = NativeTableDefaultOrder::Unordered;
    let legacy = prepare(ReadQueryShape {
        default_order_columns: Some(&[]),
        ..shape()
    })
    .expect("legacy transport stays byte-compatible, even for its empty override");
    assert!(legacy.select.contains("ORDER BY"), "{}", legacy.select);

    for page in [0, 2] {
        let read = prepare(ReadQueryShape {
            native_default_order: none,
            page,
            ..shape()
        })
        .expect("the native page is readable without an order");
        assert!(!read.select.contains("ORDER BY"), "{}", read.select);
        assert_eq!(
            read.plan.mode,
            datazen_driver_api::keyset::PagingMode::Offset
        );
        assert!(read.plan.seek_order.is_none());
        assert!(read.plan.predicate.is_none());
    }
    assert!(matches!(
        prepare(ReadQueryShape {
            native_default_order: none,
            after_key: Some(&[]),
            ..shape()
        }),
        Err(TableReadError::Validation(_)),
    ));
    assert!(matches!(
        prepare(ReadQueryShape {
            native_default_order: none,
            require_keyset: true,
            ..shape()
        }),
        Err(TableReadError::Validation(_)),
    ));
}

#[test]
fn native_default_at_assembly_prefers_authoritative_single_pk_only_after_manual_sort() {
    let driver = driver();
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let prepare = |schema: &TableSchema, shape| {
        assemble_statements(
            driver.as_ref(),
            &dialect,
            schema,
            "app",
            None,
            "users",
            shape,
        )
        .expect("assembly")
    };
    let desc = NativeTableDefaultOrder::SinglePrimaryKeyDescending;
    let mut target = schema();
    target.columns[0].is_primary_key = false;
    // A stale column flag must not override the normalized scoped key.
    let pk = prepare(
        &target,
        ReadQueryShape {
            native_default_order: desc,
            ..shape()
        },
    );
    assert_eq!(pk.plan.order.columns.len(), 1);
    assert_eq!(pk.plan.order.columns[0].column, "id");
    assert!(pk.plan.order.columns[0].descending);

    let user = [SortCondition {
        column: "name".into(),
        descending: false,
    }];
    let manual = prepare(
        &target,
        ReadQueryShape {
            sorts: Some(&user),
            ..shape()
        },
    );
    for policy in [desc, NativeTableDefaultOrder::Unordered] {
        let combined = prepare(
            &target,
            ReadQueryShape {
                native_default_order: policy,
                sorts: Some(&user),
                ..shape()
            },
        );
        assert_eq!(manual.select, combined.select);
    }

    target.primary_keys.push("name".into());
    let composite_default = prepare(&target, shape());
    let composite_desc = prepare(
        &target,
        ReadQueryShape {
            native_default_order: desc,
            ..shape()
        },
    );
    assert_eq!(composite_default.select, composite_desc.select);

    target.primary_keys.clear();
    let keyless_default = prepare(&target, shape());
    let keyless_desc = prepare(
        &target,
        ReadQueryShape {
            native_default_order: desc,
            ..shape()
        },
    );
    assert_eq!(keyless_default.select, keyless_desc.select);
}

/// The port must be object-safe: the api takes it as `&dyn`.
#[test]
fn the_port_is_object_safe() {
    fn assert_object_safe<T: Send + Sync + ?Sized>() {}
    assert_object_safe::<dyn TargetCommandRunner>();
}

#[test]
fn exact_plan_carries_the_count_built_for_it() {
    let driver = driver();
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let assembled = assemble_statements(
        driver.as_ref(),
        &dialect,
        &schema,
        "app",
        None,
        "users",
        shape(),
    )
    .expect("assembly");
    // The exact plan runs the same COUNT(*) the fallback would run —
    // one statement, one place (DB-15).
    assert_eq!(assembled.count_plan, CountPlan::Exact);
    assert_eq!(
        assembled.count_statement.as_deref(),
        Some(assembled.exact_count_statement.as_str())
    );
    assert!(assembled.select.to_uppercase().contains("SELECT"));
}

#[test]
fn an_estimate_plan_runs_the_drivers_estimate_statement() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            count_estimate_rows: Some(5),
            count_strategy: Some(CountStrategy::Estimated),
            ..MockDriverOptions::default()
        },
    );
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let assembled = assemble_statements(
        driver.as_ref(),
        &dialect,
        &schema,
        "app",
        None,
        "users",
        shape(),
    )
    .expect("assembly");
    assert_eq!(assembled.count_plan, CountPlan::Estimated);
    let estimate = assembled.count_statement.expect("estimate statement");
    assert_ne!(estimate, assembled.exact_count_statement);
    // The exact COUNT(*) still exists for the fallback and the preview.
    assert!(!assembled.exact_count_statement.is_empty());
}

#[test]
fn skip_count_reuses_and_runs_no_count_statement() {
    let driver = driver();
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let shape = ReadQueryShape {
        skip_count: true,
        ..shape()
    };
    let assembled = assemble_statements(
        driver.as_ref(),
        &dialect,
        &schema,
        "app",
        None,
        "users",
        shape,
    )
    .expect("assembly");
    assert_eq!(assembled.count_plan, CountPlan::Reuse);
    assert!(assembled.count_statement.is_none());
    // The exact count still exists for the preview to show.
    assert!(!assembled.exact_count_statement.is_empty());
}

#[test]
fn the_two_result_shapes_merge_into_one_row_map() {
    // The streaming shape: `rows` chunks tagged by statement index.
    let streamed = vec![
        json!({"kind": "rows", "statementIndex": 0, "rows": [[{"v": 1}]]}),
        json!({"kind": "rows", "statementIndex": 0, "rows": []}),
        json!({"kind": "rows", "statementIndex": 1, "rows": [[{"v": 2}]]}),
        json!({"statementIndex": 2, "rows": [[{"v": 3}]], "rowsAffected": 1}),
    ];
    let sets = statement_row_sets(streamed).expect("rows");
    assert_eq!(sets.len(), 3);
    assert_eq!(sets[&0].len(), 1);
    assert_eq!(sets[&1].len(), 1);
    assert_eq!(sets[&2].len(), 1);
    assert_eq!(
        sets[&0][0][0],
        Some(Value::Json(json!({"v": 1}))),
        "an empty terminal chunk must not replace earlier rows"
    );

    // The one-piece shape: a single `commandResult` with per-statement
    // results in batch order.
    let batched = vec![json!({
        "kind": "commandResult",
        "data": {"results": [{"rows": [[{"v": 1}]]}, {"rows": [[{"v": 2}]]}]}
    })];
    let sets = statement_row_sets(batched).expect("rows");
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[&1].len(), 1);
}

#[test]
fn direct_scalar_decode_matches_untagged_values_at_numeric_and_json_boundaries() {
    let cells = [
        json!(null),
        json!(false),
        json!(true),
        json!(""),
        json!("备注"),
        json!(i64::MIN),
        json!(i64::MAX),
        json!(u64::MAX),
        json!(-0.0f64),
        json!(1.25),
        json!(1e200),
        json!([]),
        json!([0, 255]),
        json!([256]),
        json!({"nested": [1, null, {"ok": true}]}),
    ];

    for cell in cells {
        let expected = serde_json::from_value::<Option<Value>>(cell.clone())
            .expect("generic Value decoder accepts JSON cells");
        assert_eq!(
            decode_table_cell(cell).expect("direct cell decoder accepts JSON cells"),
            expected
        );
    }

    let input = json!([
        [null, false, 1, 2.5, "text", [0, 1], [256], {"nested": true}],
        [null, true, -2, -0.0, "备注", [], [1, 2, 3], {"items": [4]}]
    ]);
    let expected = serde_json::from_value::<Vec<Vec<Option<Value>>>>(input.clone())
        .expect("generic row decoder accepts the table row shape");
    assert_eq!(
        decode_table_rows(input).expect("direct row decoder accepts the table row shape"),
        expected
    );
}

#[test]
fn consuming_result_payloads_preserves_stream_order_empty_chunks_and_errors() {
    let streamed = statement_row_sets(vec![
        json!({"kind": "rows", "statementIndex": 4, "rows": [["first"]]}),
        json!({"kind": "rows", "statementIndex": 4, "rows": [["second"]]}),
        json!({"kind": "rows", "statementIndex": 7, "rows": []}),
    ])
    .expect("valid streamed rows");
    assert_eq!(
        streamed[&4],
        vec![
            vec![Some(Value::String("first".into()))],
            vec![Some(Value::String("second".into()))]
        ]
    );
    assert!(streamed[&7].is_empty());
    assert_eq!(
        streamed.keys().copied().collect::<Vec<_>>(),
        vec![4, 7],
        "the statement map keeps its established order"
    );

    for bad in [
        json!({"kind": "rows", "statementIndex": 1, "rows": {}}),
        json!({"kind": "rows", "statementIndex": 1, "rows": [1]}),
        json!({"kind": "commandResult", "data": {"results": [{"rows": {}}]}}),
        json!({"kind": "commandResult", "data": {"results": [{}]}}),
    ] {
        let error = statement_row_sets(vec![bad]).expect_err("invalid row payload");
        assert!(matches!(error, TableReadError::Validation(_)));
        assert_eq!(error.to_string(), "Invalid table result rows");
    }

    assert!(statement_row_sets(vec![
        json!({"kind": "commandResult", "data": {"results": null}})
    ])
    .expect("a missing result array still means no statements")
    .is_empty());
}

#[test]
fn a_missing_statement_identity_is_a_validation_fault() {
    for bad in [json!({"kind": "rows", "rows": []}), json!({"rows": []})] {
        let error = statement_row_sets(vec![bad]).expect_err("no statementIndex");
        assert!(matches!(error, TableReadError::Validation(_)));
        assert_eq!(error.to_string(), "Result statement identity unavailable");
    }
}

/// A runner that answers from a script, so the use cases can be driven
/// end to end without a runtime.
struct ScriptedRunner {
    outputs: Vec<Json>,
}

#[async_trait::async_trait]
impl TargetCommandRunner for ScriptedRunner {
    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        _command: &str,
        _input: Json,
    ) -> Result<Vec<Json>, ApiError> {
        Ok(self.outputs.clone())
    }
}

fn schema_output() -> Json {
    json!({
        "kind": "commandResult",
        "data": {"schema": serde_json::to_value(schema()).unwrap()}
    })
}

/// A batch that carries a count puts the count first and the rows second,
/// exactly as the assembled batch would come back.
fn batched_query_output() -> Json {
    json!({
        "kind": "commandResult",
        "data": {"results": [
            {"rows": [[Some(Value::Integer(3))]]},
            {"rows": [[Some(Value::Integer(1)), Some(Value::String("alice".into()))]]}
        ]}
    })
}

fn read_request() -> TableReadRequest {
    TableReadRequest {
        manual_handle: None,
        context: table_context(),
        page: 0,
        page_size: 10,
        filters: None,
        sorts: None,
        skip_count: None,
        filter_logic: None,
        raw_where: None,
        count_strategy: None,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
    }
}

#[tokio::test]
async fn inline_page_uses_one_sqlite_handle_and_keeps_cell_provenance() {
    struct InlineOnly<'a>(&'a dyn DatabaseDriver, &'a ConnectionHandle);

    #[async_trait::async_trait]
    impl TargetCommandRunner for InlineOnly<'_> {
        fn inline_table_session(&self) -> Option<(&dyn DatabaseDriver, &ConnectionHandle)> {
            Some((self.0, self.1))
        }

        async fn run(
            &self, _: &RequestContext, binding: &TargetBinding, _: &str, _: Json,
        ) -> Result<Vec<Json>, ApiError> {
            assert!(binding.manual_handle.is_some(), "ordinary read entered the JSON port");
            Err(ApiError::new(ApiErrorCode::ResourceBusy, "manual artifact sentinel"))
        }
    }

    let driver = datazen_driver_sqlite::SqliteDriver::new();
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("table.sqlite");
    std::fs::File::create(&path).unwrap();
    let config = serde_json::from_value(json!({
        "id": "inline", "name": "inline", "databaseType": "sqlite",
        "database": path, "maxPoolSize": 1
    })).unwrap();
    let handle = driver.connect(&config).await.unwrap();
    driver.execute(&handle, "CREATE TABLE inline_probe (
            id INTEGER PRIMARY KEY, sql_null TEXT, undecodable TEXT,
            empty_text TEXT, zero_num INTEGER, payload BLOB, json_text TEXT,
            nonfinite REAL, exact_integer INTEGER
        )").await.unwrap();
    driver.execute(&handle, r#"INSERT INTO inline_probe VALUES
            (1, NULL, CAST(X'FF' AS TEXT), '', 0, X'00FF', '[0,255]', 1e999, 9223372036854775807),
            (2, 'sentinel', 'ok', 'different', 42, X'FE', '[]', 1.25, 42)"#).await.unwrap();

    let runner = InlineOnly(&driver, &handle);
    let mut request = read_request();
    request.context.database = Some("main".into());
    request.context.driver_type = "sqlite".into();
    request.context.table = "inline_probe".into();
    request.filters = Some(vec![FilterCondition {
        column: "id".into(),
        operator: datazen_driver_api::filters::FilterOperator::Eq,
        value: Value::Integer(1),
        connector: None,
    }]);
    let mut manual = read_request();
    manual.context = request.context.clone();
    let result = read_table_page(&driver, request, Counter::ZERO, context(), &runner)
        .await.unwrap();
    assert_eq!(result.total_rows, Some(1));
    assert_eq!(result.columns.len(), 9);
    assert_eq!(result.rows, [vec![
        Some(Value::Integer(1)),
        Some(Value::Null),
        None,
        Some(Value::String(String::new())),
        Some(Value::Integer(0)),
        Some(Value::Bytes(vec![0, 255])),
        Some(Value::String("[0,255]".into())),
        None,
        Some(Value::Integer(i64::MAX)),
    ]]);

    use crate::shared::id::{DbSessionId, RuntimeEpoch};
    manual.manual_handle = Some(SessionHandle::new(
        DbSessionId::new("manual"), RuntimeEpoch::new("epoch"),
    ));
    let error = read_table_page(&driver, manual, Counter::ZERO, context(), &runner)
        .await.unwrap_err();
    assert!(matches!(error, TableReadError::Runtime(error)
        if error.code == ApiErrorCode::ResourceBusy && error.message == "manual artifact sentinel"));
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
async fn a_read_assembles_against_the_fetched_schema_and_returns_rows() {
    let runner = ScriptedRunner {
        outputs: vec![schema_output(), batched_query_output()],
    };
    let driver = driver();
    let result = read_table_page(
        driver.as_ref(),
        read_request(),
        Counter::ZERO,
        context(),
        &runner,
    )
    .await
    .expect("read");
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.total_rows, Some(3));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(result.page, 0);
    assert_eq!(result.page_size, 10);
}

#[tokio::test]
async fn a_read_without_a_database_is_rejected_by_the_context_check() {
    let runner = ScriptedRunner { outputs: vec![] };
    let driver = driver();
    let mut request = read_request();
    request.context.database = None;
    let error = read_table_page(driver.as_ref(), request, Counter::ZERO, context(), &runner)
        .await
        .expect_err("no database");
    // The context check is the stricter one: it demands a non-blank
    // database, so a missing database never reaches the read's own
    // defensive `Table database required` arm (kept verbatim from the
    // host for the day a transport bypasses the context check).
    assert!(matches!(error, TableReadError::Validation(_)));
    assert!(error.to_string().contains("incomplete"));
}

#[tokio::test]
async fn a_port_failure_travels_unchanged_through_the_runtime_variant() {
    struct FailingRunner;
    #[async_trait::async_trait]
    impl TargetCommandRunner for FailingRunner {
        async fn run(
            &self,
            _context: &RequestContext,
            _binding: &TargetBinding,
            _command: &str,
            _input: Json,
        ) -> Result<Vec<Json>, ApiError> {
            Err(ApiError::new(
                crate::shared::error::ApiErrorCode::ResourceBusy,
                "connection quota is full",
            ))
        }
    }
    let runner = FailingRunner;
    let driver = driver();
    let error = read_table_page(
        driver.as_ref(),
        read_request(),
        Counter::ZERO,
        context(),
        &runner,
    )
    .await
    .expect_err("port failure");
    // The busy fact must reach the host mapping table undistorted.
    match error {
        TableReadError::Runtime(api_error) => {
            assert_eq!(
                api_error.code,
                crate::shared::error::ApiErrorCode::ResourceBusy
            );
            assert_eq!(api_error.message, "connection quota is full");
        }
        other => panic!("expected Runtime, got {other:?}"),
    }
}

#[tokio::test]
async fn a_preview_shows_the_statements_without_sending_them() {
    let runner = ScriptedRunner {
        outputs: vec![schema_output()],
    };
    let driver = driver();
    let request = TableReadPreviewRequest {
        raw_where: None,
        manual_handle: None,
        context: table_context(),
        page: 0,
        page_size: 10,
        filters: None,
        sorts: None,
        filter_logic: None,
        count_strategy: None,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
        unbounded: None,
    };
    let preview =
        preview_table_read(driver.as_ref(), request, Counter::ZERO, context(), &runner)
            .await
            .expect("preview");
    assert!(preview.data_sql.to_uppercase().contains("SELECT"));
    // The preview always shows the exact count and what would run.
    assert!(preview.count_sql.is_some());
    assert!(!preview.exact_count_sql.is_empty());
    assert_eq!(preview.count_kind, CountStrategy::Exact);
}

/// A runner that captures the `query` input, so a test can read the
/// statement a read really sent.
struct CapturingRunner {
    outputs: Vec<Json>,
    queries: std::sync::Mutex<Vec<Json>>,
}

#[async_trait::async_trait]
impl TargetCommandRunner for CapturingRunner {
    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        command: &str,
        input: Json,
    ) -> Result<Vec<Json>, ApiError> {
        if command == "query" {
            self.queries.lock().expect("lock").push(input);
        }
        Ok(self.outputs.clone())
    }
}

#[tokio::test]
async fn malformed_legacy_estimate_artifact_cannot_trigger_a_second_read() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            count_estimate_rows: Some(5),
            count_strategy: Some(CountStrategy::Estimated),
            ..MockDriverOptions::default()
        },
    );
    let runner = CapturingRunner {
        outputs: vec![
            schema_output(),
            json!({"kind": "rows", "statementIndex": 0, "rows": ["not a row"]}),
        ],
        queries: std::sync::Mutex::new(Vec::new()),
    };
    let error = read_table_page(
        driver.as_ref(), read_request(), Counter::ZERO, context(), &runner,
    ).await.unwrap_err();
    assert!(matches!(error, TableReadError::Validation(_)));
    assert_eq!(error.to_string(), "Invalid table result rows");
    assert_eq!(runner.queries.lock().unwrap().len(), 1);
}

fn raw_where_driver() -> Arc<MockDriver> {
    MockDriver::new(
        "postgres",
        MockDriverOptions {
            supports_raw_where_filter: true,
            ..MockDriverOptions::default()
        },
    )
}

fn preview_request(raw_where: Option<&str>) -> TableReadPreviewRequest {
    TableReadPreviewRequest {
        raw_where: raw_where.map(str::to_string),
        manual_handle: None,
        context: table_context(),
        page: 0,
        page_size: 10,
        filters: None,
        sorts: None,
        filter_logic: None,
        count_strategy: None,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
        unbounded: None,
    }
}

#[tokio::test]
async fn a_raw_predicate_is_spliced_into_the_read_and_the_count_alike() {
    let runner = ScriptedRunner {
        outputs: vec![schema_output()],
    };
    let driver = raw_where_driver();
    let preview = preview_table_read(
        driver.as_ref(),
        preview_request(Some("total > 100 AND status = 'paid'")),
        Counter::ZERO,
        context(),
        &runner,
    )
    .await
    .expect("preview");
    // The predicate appears in parentheses, as the first condition of the
    // WHERE, in both statements the read would run (DBR-04).
    assert!(
        preview
            .data_sql
            .contains("WHERE (total > 100 AND status = 'paid')"),
        "the data statement must carry the raw predicate, got: {}",
        preview.data_sql
    );
    assert!(
        preview
            .exact_count_sql
            .contains("WHERE (total > 100 AND status = 'paid')"),
        "the count must ask the same question, got: {}",
        preview.exact_count_sql
    );
}

#[tokio::test]
async fn the_read_sends_the_statement_the_preview_showed() {
    // Byte identity is the whole contract of the preview (DB-15): the
    // raw predicate may not drift between the two, in either direction.
    let capture = CapturingRunner {
        outputs: vec![schema_output(), batched_query_output()],
        queries: std::sync::Mutex::new(Vec::new()),
    };
    let driver = raw_where_driver();
    let mut read = read_request();
    read.raw_where = Some("total > 100".into());
    let result = read_table_page(driver.as_ref(), read, Counter::ZERO, context(), &capture)
        .await
        .expect("read");
    assert_eq!(result.rows.len(), 1);

    let preview = preview_table_read(
        driver.as_ref(),
        preview_request(Some("total > 100")),
        Counter::ZERO,
        context(),
        &ScriptedRunner {
            outputs: vec![schema_output()],
        },
    )
    .await
    .expect("preview");

    let queries = capture.queries.lock().expect("lock");
    let batch = queries
        .first()
        .and_then(|input| input["sql"].as_str())
        .expect("the read sent a query batch")
        .to_string();
    // The batch is `count;\nselect`; the select must be byte for byte
    // the statement the preview showed.
    let select = batch
        .rsplit_once(";\n")
        .map(|(_, tail)| tail)
        .unwrap_or(&batch);
    assert_eq!(select, preview.data_sql);
}

#[tokio::test]
async fn a_driver_that_does_not_declare_the_channel_is_refused() {
    // The plain mock declares nothing, so the default answer is `false`.
    let runner = ScriptedRunner { outputs: vec![] };
    let driver = driver();
    let mut request = read_request();
    request.raw_where = Some("total > 100".into());
    let error = read_table_page(driver.as_ref(), request, Counter::ZERO, context(), &runner)
        .await
        .expect_err("undeclared channel");
    assert!(matches!(error, TableReadError::Validation(_)));
    assert!(error
        .to_string()
        .contains("grid.filter.rawWhereUnsupported"));
}

#[tokio::test]
async fn a_fragment_that_fails_validation_is_refused_with_its_contract_message() {
    let runner = ScriptedRunner { outputs: vec![] };
    let driver = raw_where_driver();
    for (fragment, expected) in [
        ("total > 1; DELETE FROM orders", "rawWhereMultiStatement"),
        ("total > 1 -- done", "rawWhereComment"),
        ("(total > 1", "rawWhereUnbalancedParenthesis"),
        ("total > 1 ORDER BY id", "rawWhereForbiddenKeyword"),
        ("total > $$1$$", "rawWhereDollarSign"),
    ] {
        let mut request = read_request();
        request.raw_where = Some(fragment.into());
        let error =
            read_table_page(driver.as_ref(), request, Counter::ZERO, context(), &runner)
                .await
                .expect_err("rejected fragment");
        assert!(matches!(error, TableReadError::Validation(_)));
        assert!(
            error.to_string().contains(expected),
            "the fragment `{fragment}` must name {expected}, got: {error}"
        );
    }
}

#[tokio::test]
async fn an_empty_raw_fragment_is_no_raw_filter_at_all() {
    // `Some("")` and `Some("   ")` mean "no raw filter": the request is the
    // one every read always served, not an error.
    let runner = ScriptedRunner {
        outputs: vec![schema_output(), batched_query_output()],
    };
    let driver = raw_where_driver();
    for empty in ["", "   \t "] {
        let mut request = read_request();
        request.raw_where = Some(empty.into());
        let result =
            read_table_page(driver.as_ref(), request, Counter::ZERO, context(), &runner)
                .await
                .expect("read without a raw filter");
        assert_eq!(result.rows.len(), 1);
    }
}

#[tokio::test]
async fn an_incomplete_context_is_rejected() {
    let runner = ScriptedRunner { outputs: vec![] };
    let driver = driver();
    let mut request = read_request();
    request.context.table = "  ".into();
    let error = read_table_page(driver.as_ref(), request, Counter::ZERO, context(), &runner)
        .await
        .expect_err("incomplete context");
    assert!(matches!(error, TableReadError::Validation(_)));
    assert!(error.to_string().contains("incomplete"));
}

/// 去掉注释行后的源码（与 target_resolver 的闸门同款）。
fn code_only(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The api surface must not name a host type: no host toolkit, no
/// AppState, no desktop adapter, no runtime facade. The port is the only
/// execution seam. The forbidden words are concatenated so the test's
/// own literals do not trip it.
#[test]
fn the_api_signature_carries_no_host_type() {
    let source = code_only(include_str!("../api.rs"));
    for forbidden in [
        ["tau", "ri"].concat(),
        ["App", "State"].concat(),
        ["Platform", "Adapter"].concat(),
        ["Runtime", "ConnectionUseCases"].concat(),
    ] {
        assert!(
            !source.contains(forbidden.as_str()),
            "api.rs must not reference `{forbidden}` in code"
        );
    }
}
