//! The paging decision at the production target bound read. The mock driver
//! observes the ordinary catalog and query commands and their resulting SQL.

use super::*;
use crate::execution::target::{ExecutionTarget, NamespaceTarget, ObjectTarget};
use crate::shared::{
    context::RequestContext,
    error::{ApiError, ApiErrorCode},
    id::{ClientInstanceId, ConnectionId, Counter, OrganizationId, PrincipalId, RequestId},
};
use crate::table_browsing::api::{
    read_table_page, TableReadRequest, TargetBinding, TargetCommandRunner,
};
use crate::table_editing::change_set::RowChangeTableContext;
use datazen_driver_api::TableSchema;
use serde_json::{json, Value as Json};

struct MockTarget<'a>(&'a MockDriver);

#[async_trait::async_trait]
impl TargetCommandRunner for MockTarget<'_> {
    async fn run(
        &self,
        context: &RequestContext,
        binding: &TargetBinding,
        command: &str,
        input: Json,
    ) -> Result<Vec<Json>, ApiError> {
        let target = ExecutionTarget::new(
            ConnectionId::new("conn1"),
            NamespaceTarget::new(Some("db1".into()), None, None, Vec::new()),
        )
        .with_object(ObjectTarget::new("table", "users"));
        if binding.target != target
            || binding.revision != Counter::new(7)
            || binding.manual_handle.is_some()
            || context.organization_id != OrganizationId::new("fixture-org")
            || !matches!(command, "get_table_schema" | "query")
        {
            return Err(ApiError::new(
                ApiErrorCode::TargetConflict,
                "unexpected fixture target",
            ));
        }
        let handle = ConnectionHandle {
            id: "h1".into(),
            pool_id: "p1".into(),
        };
        let result = self
            .0
            .execute_command(&handle, command, input)
            .await
            .map_err(|error| ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string()))?;
        Ok(vec![
            json!({ "kind": "commandResult", "data": result.data }),
        ])
    }
}

fn target_driver(mut options: MockDriverOptions) -> Arc<MockDriver> {
    // The old fixture populated the get_columns response. A target read uses
    // the catalog schema: publish the same attributes and authoritative key.
    options.table_schema = Some(TableSchema {
        table_name: "users".into(),
        columns: options.columns.clone(),
        primary_keys: options.primary_keys.clone(),
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        check_constraints: Vec::new(),
        table_options: Default::default(),
    });
    MockDriver::new("postgres", options)
}

fn columns() -> Vec<ColumnSchema> {
    vec![key_column("id"), plain_column("name", false)]
}

fn rows() -> Vec<Vec<Option<Value>>> {
    vec![
        vec![Some(Value::Integer(1)), Some(Value::String("alice".into()))],
        vec![Some(Value::Integer(2)), Some(Value::String("bob".into()))],
    ]
}

async fn read_page(
    mock: &Arc<MockDriver>,
    after_key: Option<&[CursorValue]>,
    sorts: Option<Vec<SortCondition>>,
) -> TableDataResult {
    read_page_at(mock, 0, after_key, sorts).await
}

/// A reachable keyset page carries a cursor. A page number beyond the
/// first with no boundary still uses the requested offset.
async fn read_page_at(
    mock: &Arc<MockDriver>,
    page: u32,
    after_key: Option<&[CursorValue]>,
    sorts: Option<Vec<SortCondition>>,
) -> TableDataResult {
    read_page_sized(mock, page, 50, after_key, sorts).await
}

async fn read_page_sized(
    mock: &Arc<MockDriver>,
    page: u32,
    page_size: u32,
    after_key: Option<&[CursorValue]>,
    sorts: Option<Vec<SortCondition>>,
) -> TableDataResult {
    let request = TableReadRequest {
        manual_handle: None,
        context: RowChangeTableContext {
            connection_id: "conn1".into(),
            db_session_id: "session1".into(),
            driver_type: mock.driver_type(),
            database: Some("db1".into()),
            schema: None,
            table: "users".into(),
        },
        page,
        page_size,
        filters: None,
        sorts,
        skip_count: Some(true),
        filter_logic: None,
        raw_where: None,
        count_strategy: None,
        default_order_columns: None,
        after_key: after_key.map(<[CursorValue]>::to_vec),
        require_keyset: None,
        cursor_depth: None,
    };
    read_table_page(
        mock.as_ref(),
        request,
        Counter::new(7),
        RequestContext::new(
            OrganizationId::new("fixture-org"),
            PrincipalId::new("fixture-reader"),
            None,
            ClientInstanceId::new("fixture-client"),
            RequestId::new("fixture-request"),
            None,
        ),
        &MockTarget(mock.as_ref()),
    )
    .await
    .expect("the target read succeeds")
}

#[tokio::test]
async fn get_table_data_page_returns_keyset_metadata_when_mock_supports_it() {
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        query_rows: rows(),
        ..Default::default()
    });
    let result = read_page(&mock, None, None).await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Keyset);
    assert_eq!(paging.unavailable_reason, None);
    assert_eq!(paging.order_columns.len(), 1);
    assert_eq!(paging.order_columns[0].column, "id");
    let next = paging
        .next_after_key
        .expect("the last row is the boundary of the next page");
    assert_eq!(next, vec![CursorValue::Integer(2)]);
}

/// The promise the whole contract rests on: a driver that did not opt
/// in reads **exactly** as it did before the contract existed.
///
/// The sort is an **explicit** one, because that is where the promise
/// used to break: the seek's tie-breaker columns (the appended primary
/// key) were written into the `ORDER BY` of a driver that cannot seek
/// at all, so every read of every table with a key changed its query.
/// The statement below is the statement the product sent before this
/// contract existed, compared as a whole string.
#[tokio::test]
async fn a_driver_without_the_capability_reads_the_baseline_statement_verbatim() {
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        query_rows: rows(),
        ..Default::default()
    });
    let result = read_page_at(
        &mock,
        1,
        None,
        Some(vec![SortCondition {
            column: "name".to_string(),
            descending: false,
        }]),
    )
    .await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Offset);
    assert_eq!(paging.next_after_key, None);
    let log = mock.query_log();
    assert_eq!(
        log.last().map(String::as_str),
        Some("SELECT \"id\", \"name\" FROM \"users\" ORDER BY \"name\" ASC LIMIT 50 OFFSET 50"),
        "a driver that did not opt in must send the statement it always sent"
    );
}

#[tokio::test]
async fn a_driver_without_the_capability_says_so_when_a_page_is_asked_for() {
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        query_rows: rows(),
        ..Default::default()
    });
    // Page 1 is a page the caller expects to have been read by seek.
    let result = read_page_at(&mock, 1, None, None).await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Offset);
    assert_eq!(
        paging.unavailable_reason,
        Some(KeysetUnavailableReason::DriverUnsupported)
    );
    assert_eq!(paging.next_after_key, None);
}

/// A page the caller could not reach by seek — it sent no boundary and
/// asked for a page beyond the first.
///
/// It is read by **offset**: the caller's page number is the truth, and
/// the rows of that page are the rows of that page. Reading it from the
/// top of the table and labelling it "page 7" would be a page of
/// **wrong data**, silently.
#[tokio::test]
async fn a_page_the_caller_cannot_reach_is_read_by_offset() {
    let mut paged_rows = rows();
    paged_rows.push(vec![
        Some(Value::Integer(3)),
        Some(Value::String("cara".into())),
    ]);
    paged_rows.push(vec![
        Some(Value::Integer(4)),
        Some(Value::String("dan".into())),
    ]);
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        rows_start_at_offset: true,
        query_rows: paged_rows,
        ..Default::default()
    });
    let result = read_page_at(&mock, 7, None, None).await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Offset);
    assert_eq!(
        paging.unavailable_reason,
        Some(KeysetUnavailableReason::NotAdjacent)
    );
    let log = mock.query_log();
    assert_eq!(
        log.last().map(String::as_str),
        Some("SELECT \"id\", \"name\" FROM \"users\" ORDER BY \"id\" ASC LIMIT 50 OFFSET 350"),
        "the page number is the truth: the offset is the caller's page"
    );
    assert!(
        result.rows.is_empty(),
        "the mock has four rows and page 7 is at offset 350: the page is empty **because of the offset**. A page read from the top of the table would have held all four rows — that is the bug this case pins."
    );
}

/// The same page, with rows behind it: the page holds the rows **that
/// page** holds.
#[tokio::test]
async fn a_non_adjacent_page_holds_the_rows_of_that_page() {
    let mut paged_rows = rows();
    paged_rows.push(vec![
        Some(Value::Integer(3)),
        Some(Value::String("cara".into())),
    ]);
    paged_rows.push(vec![
        Some(Value::Integer(4)),
        Some(Value::String("dan".into())),
    ]);
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        rows_start_at_offset: true,
        query_rows: paged_rows,
        ..Default::default()
    });
    // One row per page, so page 1 is the second row.
    let result = read_page_sized(&mock, 1, 1, None, None).await;

    assert_eq!(result.rows.len(), 1, "page 1 holds one row");
    // `Value` has no `PartialEq`, so the cell is read by pattern.
    match result.rows[0][0].as_ref() {
        Some(Value::Integer(2)) => {}
        other => panic!("page 1 holds the second row, not the first: {other:?}"),
    }
    match result.rows[0][1].as_ref() {
        Some(Value::String(name)) if name == "bob" => {}
        other => panic!("the row is the second one, whole: {other:?}"),
    }
}

#[tokio::test]
async fn get_table_data_page_sends_the_seek_condition_when_a_boundary_is_given() {
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        query_rows: rows(),
        ..Default::default()
    });
    let boundary = vec![CursorValue::Integer(2)];
    let result = read_page(&mock, Some(&boundary), None).await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Keyset);
    let log = mock.query_log();
    let statement = log.last().expect("a statement was sent");
    assert!(
        statement.contains("WHERE ((\"id\" > 2))"),
        "the driver's condition must be in the statement, got: {statement}"
    );
    assert!(
        statement.ends_with("LIMIT 50 OFFSET 0"),
        "a seek skips nothing, got: {statement}"
    );
}

/// DB-11: a multi-column sort is a first-class order. The total order the
/// seek runs in is the caller's list (positions kept, directions kept)
/// with the key appended as the tie-breaker, and a boundary carrying one
/// value per column of that total order is accepted — not treated as a
/// stale cursor from another sort.
#[tokio::test]
async fn multi_column_sort_seeks_in_the_caller_order_with_the_key_appended() {
    let mock = target_driver(MockDriverOptions {
        columns: vec![
            key_column("id"),
            plain_column("age", false),
            plain_column("score", false),
        ],
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        query_rows: rows(),
        ..Default::default()
    });
    // The boundary of the total order (age DESC, score ASC, id ASC).
    let boundary = vec![
        CursorValue::Integer(30),
        CursorValue::Integer(5),
        CursorValue::Integer(2),
    ];
    let result = read_page(
        &mock,
        Some(&boundary),
        Some(vec![
            SortCondition {
                column: "age".to_string(),
                descending: true,
            },
            SortCondition {
                column: "score".to_string(),
                descending: false,
            },
        ]),
    )
    .await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Keyset);
    let log = mock.query_log();
    let statement = log.last().expect("a statement was sent");
    assert!(
        statement.contains("ORDER BY \"age\" DESC, \"score\" ASC, \"id\" ASC"),
        "the seek runs in the caller's order with the key appended, got: {statement}"
    );
    assert!(
        statement.contains(
            "(((\"age\" < 30) OR (\"age\" = 30 AND \"score\" > 5) OR (\"age\" = 30 AND \"score\" = 5 AND \"id\" > 2)))"
        ),
        "each column seeks with its own direction, got: {statement}"
    );
}

#[tokio::test]
async fn get_table_data_page_ignores_cursor_when_decision_is_unavailable() {
    // A table without a key has no total order, so the boundary cannot
    // locate anything: the cursor is dropped, not used.
    let mock = target_driver(MockDriverOptions {
        columns: vec![plain_column("name", false)],
        primary_keys: Vec::new(),
        supports_keyset_pagination: true,
        query_rows: rows(),
        ..Default::default()
    });
    let boundary = vec![CursorValue::Integer(2)];
    let result = read_page(&mock, Some(&boundary), None).await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Offset);
    assert_eq!(
        paging.unavailable_reason,
        Some(KeysetUnavailableReason::NoStableOrder)
    );
    let log = mock.query_log();
    let statement = log.last().expect("a statement was sent");
    assert!(
        !statement.contains("> 2"),
        "a dropped cursor must not reach the statement, got: {statement}"
    );
}

#[tokio::test]
async fn stale_cursor_signature_mismatch_returns_page_zero() {
    // The boundary has one value, the order has two columns: the cursor
    // belongs to another sort and cannot be used.
    let mock = target_driver(MockDriverOptions {
        columns: vec![key_column("id"), plain_column("name", false)],
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        query_rows: rows(),
        ..Default::default()
    });
    let boundary = vec![CursorValue::Integer(2)];
    let result = read_page(
        &mock,
        Some(&boundary),
        Some(vec![SortCondition {
            column: "name".to_string(),
            descending: false,
        }]),
    )
    .await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Offset);
    assert_eq!(
        paging.unavailable_reason,
        Some(KeysetUnavailableReason::StaleCursor)
    );
}

#[tokio::test]
async fn get_table_data_without_after_key_still_compiles_and_behaves() {
    // An ordinary first page still emits the original offset statement.
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        query_rows: rows(),
        ..Default::default()
    });
    let result = read_page(&mock, None, None).await;
    assert_eq!(result.rows.len(), 2);
    let log = mock.query_log();
    assert_eq!(
        log.last().map(String::as_str),
        Some("SELECT \"id\", \"name\" FROM \"users\" ORDER BY \"id\" ASC LIMIT 50 OFFSET 0")
    );
}

#[tokio::test]
async fn a_null_boundary_degrades_to_offset() {
    let mock = target_driver(MockDriverOptions {
        columns: columns(),
        primary_keys: vec!["id".into()],
        supports_keyset_pagination: true,
        query_rows: rows(),
        ..Default::default()
    });
    let boundary = vec![CursorValue::Null];
    let result = read_page(&mock, Some(&boundary), None).await;

    let paging = result.paging.expect("the read reports its paging");
    assert_eq!(paging.mode, PagingMode::Offset);
    assert_eq!(
        paging.unavailable_reason,
        Some(KeysetUnavailableReason::NullBoundary)
    );
    let log = mock.query_log();
    let statement = log.last().expect("a statement was sent");
    assert!(
        !statement.contains("> NULL"),
        "a NULL must never become a comparison, got: {statement}"
    );
}
