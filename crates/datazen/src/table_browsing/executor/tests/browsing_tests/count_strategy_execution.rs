//! Target-bound row-count contract: an exact, estimated, reused or
//! unsupported count is observably different.

use super::super::target_reader::TargetReadFixture;
use super::*;
use datazen_driver_api::CountStrategy;

fn columns() -> Vec<ColumnSchema> {
    vec![make_column("id", true), make_column("name", false)]
}

fn rows() -> Vec<Vec<Option<Value>>> {
    vec![vec![
        Some(Value::Integer(1)),
        Some(Value::String("alice".into())),
    ]]
}

async fn read(
    fixture: &TargetReadFixture,
    skip_count: bool,
    count_strategy: Option<CountStrategy>,
    default_order_columns: Option<Vec<String>>,
    filters: Option<Vec<FilterCondition>>,
) -> TableDataResult {
    let mut request = fixture.request();
    request.skip_count = Some(skip_count);
    request.count_strategy = count_strategy;
    request.default_order_columns = default_order_columns;
    request.filters = filters;
    fixture.read(request).await.expect("target read")
}

#[tokio::test]
async fn exact_strategy_sends_count_and_select_in_one_batch() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    let batches = mock.batches();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].len(), 2);
    assert!(batches[0][0].starts_with("SELECT COUNT(*)"));
    assert!(batches[0][1].starts_with("SELECT "));
    assert_eq!(result.total_rows, Some(99));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(result.rows.len(), 1);
    assert_eq!(mock.driver().query_calls(), 2, "count + data queries");
}

#[tokio::test]
async fn caller_skip_count_returns_absent_kind_and_no_extra_query() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, true, None, None, None).await;
    assert_eq!(result.total_rows, None);
    // The caller keeps the total it already has: the answer says nothing
    // about the count, which is not the same as "there is no count".
    assert_eq!(result.total_rows_kind, None);
    assert_eq!(mock.driver().query_calls(), 1, "the data statement only");
}

#[tokio::test]
async fn unsupported_driver_returns_no_total_and_unsupported_kind() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        skip_count_query: true,
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.total_rows, None);
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Unsupported));
    assert_eq!(result.rows.len(), 1);
    assert_eq!(mock.driver().query_calls(), 1, "the data statement only");
}

#[tokio::test]
async fn caller_asking_for_no_count_sends_no_count_statement() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, Some(CountStrategy::Unsupported), None, None).await;
    assert_eq!(result.total_rows, None);
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Unsupported));
    assert_eq!(mock.driver().query_calls(), 1, "the data statement only");
}

#[tokio::test]
async fn estimated_strategy_runs_estimate_sql_and_reports_kind() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        count_strategy: Some(CountStrategy::Estimated),
        count_estimate_rows: Some(4242),
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.total_rows, Some(4242));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Estimated));
    assert_eq!(result.rows.len(), 1);
    assert_eq!(mock.driver().query_calls(), 2, "estimate + data queries");
}

#[tokio::test]
async fn estimated_branch_keeps_data_when_estimate_query_fails() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        count_strategy: Some(CountStrategy::Estimated),
        count_estimate_rows: Some(4242),
        count_estimate_error: Some("estimate is not available".into()),
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.rows.len(), 1, "the rows survive a failed estimate");
    // A number nobody could estimate is not the same as no number: the
    // read falls back to an exact count, which is what it does when the
    // driver cannot estimate at all.
    assert_eq!(result.total_rows, Some(99));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(
        mock.driver().query_calls(),
        3,
        "estimate + data + the exact count that replaced it"
    );
    let batches = mock.batches();
    assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1, 1]);
    assert_eq!(batches[1][0], batches[0][1], "retry only the rows");
    assert!(batches[2][0].starts_with("SELECT COUNT(*)"));
}

#[tokio::test]
async fn estimated_branch_rescues_an_unusable_estimate_with_a_count() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        count_strategy: Some(CountStrategy::Estimated),
        count_estimate_rows: Some(-1),
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.rows.len(), 1);
    assert_eq!(
        result.total_rows,
        Some(99),
        "`-1` means the planner never looked, so the exact count answers"
    );
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(mock.driver().query_calls(), 3, "estimate + data + count");
    let batches = mock.batches();
    assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
    assert!(batches[1][0].starts_with("SELECT COUNT(*)"));
}

#[tokio::test]
async fn estimated_zero_is_an_estimate_not_a_failure() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        count_strategy: Some(CountStrategy::Estimated),
        count_estimate_rows: Some(0),
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.total_rows, Some(0));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Estimated));
}

#[tokio::test]
async fn estimated_downgrades_to_exact_when_effective_filters_present() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        count_strategy: Some(CountStrategy::Estimated),
        count_estimate_rows: Some(4242),
        query_rows: rows(),
        ..Default::default()
    });

    let filters = vec![FilterCondition {
        column: "id".into(),
        operator: FilterOperator::Eq,
        value: Value::Integer(1),
        connector: None,
    }];
    let result = read(&mock, false, None, None, Some(filters)).await;
    // The exact count, not the table-wide estimate: the estimate says
    // nothing about the rows a filter selects.
    assert_eq!(result.total_rows, Some(99));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
}

#[tokio::test]
async fn estimated_downgrades_to_exact_when_driver_has_no_estimate_sql() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total: 99,
        count_strategy: Some(CountStrategy::Estimated),
        count_estimate_rows: None,
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.total_rows, Some(99));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(mock.driver().query_calls(), 2, "count + data queries");
}

#[tokio::test]
async fn exact_branch_still_propagates_count_failure() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_error: Some("count failed".into()),
        query_rows: rows(),
        ..Default::default()
    });

    let error = mock
        .read(mock.request())
        .await
        .expect_err("the exact branch still fails the read");
    let batches = mock.batches();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].len(), 2);
    assert_eq!(
        mock.driver().query_calls(),
        1,
        "count failed before the driver reached the data statement"
    );
    assert!(error.to_string().contains("count failed"), "got: {error}");
}

#[tokio::test]
async fn unreadable_count_cell_preserves_the_exact_kind_and_data() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total_value: Some(Value::String("not a count".into())),
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    // The count was taken, it just did not come back as a number.
    assert_eq!(result.total_rows, None);
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(result.rows.len(), 1);
}

#[tokio::test]
async fn a_read_orders_by_the_normalised_primary_key() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        // The columns carry no flag; the key is only in the list.
        columns: vec![make_column("col_a", false), make_column("id", false)],
        primary_keys: vec!["id".into()],
        count_total: 99,
        query_rows: rows(),
        ..Default::default()
    });

    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.total_rows, Some(99));
    assert_eq!(result.rows.len(), 1);
    let batches = mock.batches();
    assert_eq!(batches.len(), 1);
    assert!(
        batches[0][1].contains("ORDER BY \"id\" ASC"),
        "the authoritative key is not lost"
    );
}

#[tokio::test]
async fn numeric_string_count_retains_existing_target_artifact_compatibility() {
    let mock = TargetReadFixture::new(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        count_total_value: Some(Value::String("42".into())),
        query_rows: rows(),
        ..Default::default()
    });
    let result = read(&mock, false, None, None, None).await;
    assert_eq!(result.total_rows, Some(42));
    assert_eq!(result.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(result.rows.len(), 1);
}
