use super::*;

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

#[tokio::test]
async fn a_preview_uses_the_real_driver_target_rewrite_for_a_literal_dot_relation() {
    let drivers: Vec<(Box<dyn DatabaseDriver>, &str, &str, &str)> = vec![
        (
            Box::new(datazen_driver_postgres::PostgresDriver::new()),
            "exact_schema",
            "\"exact_schema\".\"same.name\"",
            "$datazen$literal ' dotted.name$datazen$",
        ),
        (
            Box::new(datazen_driver_mysql::MysqlDriver::new(false)),
            "",
            "`app`.`same.name`",
            "CONVERT(X'6c69746572616c202720646f747465642e6e616d65' USING utf8mb4)",
        ),
        (
            Box::new(datazen_driver_sqlite::SqliteDriver::new()),
            "main",
            "\"same.name\"",
            "CAST(X'6c69746572616c202720646f747465642e6e616d65' AS TEXT)",
        ),
    ];
    let mut definition = schema();
    definition.table_name = "same.name".into();
    let metadata = json!({"kind":"commandResult","data":{"schema":definition}});
    for (driver, schema, expected_relation, expected_literal) in drivers {
        let input = json!({
            "context":{"connectionId":"conn-1","dbSessionId":"session-1",
                "driverType":driver.driver_type(),"database":"app","schema":schema,
                "table":"same.name"},
            "page":0,"pageSize":10,"countStrategy":"exact",
            "filters":[{"column":"name","operator":"eq","value":"literal ' dotted.name"}]
        });
        let runner = CapturingRunner {
            outputs: vec![metadata.clone(), batched_query_output()],
            queries: std::sync::Mutex::new(Vec::new()),
        };
        let preview = preview_table_read(
            driver.as_ref(),
            serde_json::from_value(input.clone()).unwrap(),
            Counter::ZERO,
            context(),
            &runner,
        )
        .await
        .unwrap();
        for sql in [
            &preview.data_sql,
            &preview.exact_count_sql,
            preview.count_sql.as_ref().unwrap(),
        ] {
            assert!(sql.contains(expected_relation), "{sql}");
            // Each real driver uses its established lossless text literal encoding.
            assert!(sql.contains(expected_literal), "{sql}");
        }
        assert!(runner.queries.lock().unwrap().is_empty());

        let read = read_native_table_page_with_plan(
            driver.as_ref(),
            &serde_json::from_value(input.clone()).unwrap(),
            Counter::ZERO,
            context(),
            &runner,
            NativeTableDefaultOrder::Driver,
            true,
        )
        .await
        .unwrap();
        assert_eq!(read.applied_plan.unwrap(), preview);
        let queries = runner.queries.lock().unwrap();
        assert_eq!(queries.len(), 1);
        let target = SqlTarget::new(Some("app"), Some(schema));
        // The actual command's driver executes this target-aware statement.
        let batch = driver.qualified_sql(queries[0]["sql"].as_str().unwrap(), target);
        let mut statements = datazen_driver_api::sql_dump::split_sql_statements(&batch);
        assert_eq!(statements.len(), 2);
        assert_eq!(statements.pop().unwrap().trim(), preview.data_sql.trim());
        assert_eq!(
            statements.pop().unwrap().trim(),
            preview.count_sql.as_deref().unwrap().trim()
        );
        drop(queries);

        let mut export_input = input;
        export_input["unbounded"] = true.into();
        let projection = preview_table_read_with_projection(
            driver.as_ref(),
            serde_json::from_value(export_input).unwrap(),
            Counter::ZERO,
            context(),
            &runner,
            NativeTableDefaultOrder::Driver,
            Some(&["name".into()]),
        )
        .await
        .unwrap();
        assert!(projection.data_sql.contains(expected_relation));
        assert!(projection.data_sql.contains(expected_literal));
        assert!(!projection.data_sql.to_ascii_uppercase().contains(" LIMIT "));
        assert_eq!(
            driver.qualified_sql(&projection.data_sql, target),
            projection.data_sql
        );
        assert_eq!(runner.queries.lock().unwrap().len(), 1);
    }
}
