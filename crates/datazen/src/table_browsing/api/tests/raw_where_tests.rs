use super::*;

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
