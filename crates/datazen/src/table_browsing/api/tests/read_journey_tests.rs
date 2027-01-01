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
