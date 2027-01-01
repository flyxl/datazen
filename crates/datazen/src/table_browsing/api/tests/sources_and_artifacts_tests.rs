use super::*;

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
    let context = context();
    let (statements, provenance, schema_matches_page) =
        TableReadPath::new(&context, &runner, &binding)
            .rows("SELECT 1", SqlTarget::default(), None)
            .await
            .unwrap();
    assert!(!schema_matches_page);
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

#[tokio::test]
async fn inline_page_uses_one_sqlite_handle_and_keeps_cell_provenance() {
    struct InlineOnly<'a>(
        &'a dyn DatabaseDriver,
        &'a ConnectionHandle,
        std::sync::atomic::AtomicUsize,
    );
    use std::sync::atomic::Ordering;

    #[async_trait::async_trait]
    impl TargetCommandRunner for InlineOnly<'_> {
        fn inline_table_session(&self) -> Option<(&dyn DatabaseDriver, &ConnectionHandle)> {
            self.2.fetch_add(1, Ordering::Relaxed);
            Some((self.0, self.1))
        }

        async fn run(
            &self,
            _: &RequestContext,
            binding: &TargetBinding,
            _: &str,
            _: Json,
        ) -> Result<Vec<Json>, ApiError> {
            assert!(
                binding.manual_handle.is_some(),
                "ordinary read entered the JSON port"
            );
            Err(ApiError::new(
                ApiErrorCode::ResourceBusy,
                "manual artifact sentinel",
            ))
        }
    }

    let driver = datazen_driver_sqlite::SqliteDriver::new();
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("table.sqlite");
    std::fs::File::create(&path).unwrap();
    let config = serde_json::from_value(json!({
        "id": "inline", "name": "inline", "databaseType": "sqlite",
        "database": path, "maxPoolSize": 1
    }))
    .unwrap();
    let handle = driver.connect(&config).await.unwrap();
    driver
        .execute(
            &handle,
            "CREATE TABLE inline_probe (
            id INTEGER PRIMARY KEY, sql_null TEXT, undecodable TEXT,
            empty_text TEXT, zero_num INTEGER, payload BLOB, json_text TEXT,
            nonfinite REAL, exact_integer INTEGER
        )",
        )
        .await
        .unwrap();
    driver
        .execute(
            &handle,
            r#"INSERT INTO inline_probe VALUES
            (1, NULL, CAST(X'FF' AS TEXT), '', 0, X'00FF', '[0,255]', 1e999, 9223372036854775807),
            (2, 'sentinel', 'ok', 'different', 42, X'FE', '[]', 1.25, 42)"#,
        )
        .await
        .unwrap();

    let runner = InlineOnly(&driver, &handle, Default::default());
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
    let native = read_native_table_page_with_plan(
        &driver,
        &request,
        Counter::ZERO,
        context(),
        &runner,
        NativeTableDefaultOrder::Driver,
        true,
    )
    .await
    .unwrap();
    assert_eq!(
        runner.2.load(Ordering::Relaxed),
        1,
        "schema and rows choose one typed handle"
    );
    assert_eq!(native.provenance, NativeRowProvenance::DriverTyped);
    assert!(native.schema_matches_page);
    assert_eq!(native.schema.table_name, "inline_probe");
    assert_eq!(native.schema.primary_keys, ["id"]);
    assert!(native.applied_plan.is_some());
    let result = native.into_table_data();
    assert_eq!(result.total_rows, Some(1));
    assert_eq!(result.columns.len(), 9);
    assert_eq!(
        result.rows,
        [vec![
            Some(Value::Integer(1)),
            Some(Value::Null),
            None,
            Some(Value::String(String::new())),
            Some(Value::Integer(0)),
            Some(Value::Bytes(vec![0, 255])),
            Some(Value::String("[0,255]".into())),
            None,
            Some(Value::Integer(i64::MAX)),
        ]]
    );

    use crate::shared::id::{DbSessionId, RuntimeEpoch};
    manual.manual_handle = Some(SessionHandle::new(
        DbSessionId::new("manual"),
        RuntimeEpoch::new("epoch"),
    ));
    let error = read_table_page(&driver, manual, Counter::ZERO, context(), &runner)
        .await
        .unwrap_err();
    assert!(matches!(error, TableReadError::Runtime(error)
        if error.code == ApiErrorCode::ResourceBusy && error.message == "manual artifact sentinel"));
    assert_eq!(
        runner.2.load(Ordering::Relaxed),
        1,
        "manual read keeps the artifact route"
    );

    let mut refreshed = read_request();
    refreshed.context = table_context();
    refreshed.context.database = Some("main".into());
    refreshed.context.driver_type = "sqlite".into();
    refreshed.context.table = "inline_probe".into();
    driver
        .execute(&handle, "ALTER TABLE inline_probe ADD COLUMN added TEXT")
        .await
        .unwrap();
    let changed = read_native_table_page_with_plan(
        &driver,
        &refreshed,
        Counter::ZERO,
        context(),
        &runner,
        NativeTableDefaultOrder::Driver,
        false,
    )
    .await
    .unwrap();
    assert!(changed.schema_matches_page);
    assert_eq!(changed.schema.columns.last().unwrap().name, "added");
    assert_eq!(changed.rows.len(), 2);
    assert!(changed.rows.iter().all(|row| row.len() == 10));

    driver
        .execute(&handle, "DROP TABLE inline_probe")
        .await
        .unwrap();
    let mut removed = read_request();
    removed.context.database = Some("main".into());
    removed.context.driver_type = "sqlite".into();
    removed.context.table = "inline_probe".into();
    assert!(
        read_native_table_page_with_plan(
            &driver,
            &removed,
            Counter::ZERO,
            context(),
            &runner,
            NativeTableDefaultOrder::Driver,
            false,
        )
        .await
        .is_err(),
        "a failed read cannot hand out a schema receipt"
    );
    driver.disconnect(handle).await.unwrap();
}

#[test]
fn incomplete_or_changed_page_metadata_cannot_attest_a_schema() {
    use datazen_driver_api::{ColumnInfo, StatementResult};
    let expected = [column("id", "integer", true), column("name", "text", false)];
    let mut observed = StatementResult {
        sql: String::new(),
        columns: expected
            .iter()
            .map(|column| ColumnInfo {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
                nullable: column.nullable,
            })
            .collect(),
        rows: vec![],
        rows_affected: None,
        execution_time_ms: 0,
        truncated: false,
    };
    assert!(
        page_matches_schema(&observed, &expected),
        "empty pages still have their proven header"
    );
    assert!(!page_matches_schema(&observed, &[]));
    observed.columns.swap(0, 1);
    assert!(!page_matches_schema(&observed, &expected));
    observed.columns.swap(0, 1);
    observed.rows.push(vec![Some(Value::Integer(7))]);
    assert!(!page_matches_schema(&observed, &expected));
    observed.rows[0].push(Some(Value::String("valid".into())));
    assert!(page_matches_schema(&observed, &expected));
    observed.columns[1].name = "ddl_renamed".into();
    assert!(!page_matches_schema(&observed, &expected));
}
