use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::{ColumnInfo, ColumnSchema, TableOptions};

use super::*;
use crate::shared::id::{ClientInstanceId, OrganizationId, PrincipalId, RequestId};

const TABLE: &str = r#"main.表"Data"#;
const KEY: &str = r#"key."ID"#;
const STAMP: &str = "EVENT.DATE";
const EXPECTED_DATA: &str = r#"SELECT "key.""ID", "EVENT.DATE" FROM "main"."main.表""Data" ORDER BY "key.""ID" ASC LIMIT 25 OFFSET 0"#;
const EXPECTED_COUNT: &str = r#"SELECT COUNT(*) FROM "main"."main.表""Data""#;

fn driver(options: MockDriverOptions) -> Arc<MockDriver> {
    MockDriver::new("sqlite", options)
}

fn request() -> TableReadRequest {
    serde_json::from_value(json!({
        "context": {
            "connectionId": "retained-test", "dbSessionId": "native",
            "driverType": "sqlite", "database": "main", "table": TABLE
        },
        "page": 0, "pageSize": 25
    }))
    .expect("valid first page request")
}

fn context() -> RequestContext {
    RequestContext::new(
        OrganizationId::new("test"),
        PrincipalId::new("test"),
        None,
        ClientInstanceId::new("test"),
        RequestId::new("test"),
        None,
    )
}

fn schema() -> TableSchema {
    let col = |name: &str, data_type: &str, pk: bool| ColumnSchema {
        name: name.into(),
        data_type: data_type.into(),
        nullable: !pk,
        is_primary_key: pk,
        is_auto_increment: false,
        default_value: None,
        comment: None,
    };
    TableSchema {
        table_name: TABLE.into(),
        columns: vec![col(KEY, "INTEGER", true), col(STAMP, "DATETIME", false)],
        primary_keys: vec![KEY.into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: TableOptions::default(),
    }
}

const DEFAULT: NativeTableDefaultOrder = NativeTableDefaultOrder::Driver;

fn spy(schema: TableSchema, count: Option<u64>, rows: TableRows) -> Runner {
    Runner {
        schema,
        calls: AtomicUsize::new(0),
        count,
        rows,
        reverse_headers: false,
    }
}

struct Runner {
    calls: AtomicUsize,
    schema: TableSchema,
    rows: TableRows,
    count: Option<u64>,
    reverse_headers: bool,
}

fn assert_binding(binding: &TargetBinding) {
    assert_eq!(
        binding.target.connection_id,
        ConnectionId::new("retained-test")
    );
    assert_eq!(binding.target.namespace.database.as_deref(), Some("main"));
    assert_eq!(binding.target.namespace.schema, None);
    assert_eq!(
        binding.target.object,
        Some(ObjectTarget::new("table", TABLE))
    );
    assert_eq!(binding.revision, Counter::new(1));
    assert!(binding.manual_handle.is_none());
}

#[async_trait::async_trait]
impl RetainedTableReader for Runner {
    async fn schema(
        &self,
        _context: &RequestContext,
        binding: &TargetBinding,
    ) -> Result<TableSchema, ApiError> {
        assert_binding(binding);
        assert_eq!(self.calls.fetch_add(1, Ordering::SeqCst), 0);
        Ok(self.schema.clone())
    }

    async fn read(
        &self,
        _context: &RequestContext,
        binding: &TargetBinding,
        plan: RetainedTablePlan,
    ) -> Result<RetainedTableRows, ApiError> {
        assert_binding(binding);
        assert_eq!(self.calls.fetch_add(1, Ordering::SeqCst), 1);
        let statements = plan.statements();
        assert_eq!(statements.data_sql, EXPECTED_DATA);
        assert_eq!(statements.exact_count_sql, EXPECTED_COUNT);
        assert_eq!(
            statements.count_sql.as_deref(),
            self.count.map(|_| EXPECTED_COUNT)
        );
        let mut columns: Vec<_> = self
            .schema
            .columns
            .iter()
            .map(|column| ColumnInfo {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
                nullable: column.nullable,
            })
            .collect();
        if self.reverse_headers {
            columns.reverse();
        }
        Ok(RetainedTableRows {
            page: QueryResult {
                columns,
                rows: self.rows.clone(),
                rows_affected: None,
                execution_time_ms: 0,
            },
            exact_total: self.count,
        })
    }
}

#[tokio::test]
async fn retained_preview_and_page_share_ordinary_shape_and_keep_raw_typed_cells() {
    let driver = driver(MockDriverOptions {
        supports_keyset_pagination: true,
        ..Default::default()
    });
    let raw_rows = vec![
        vec![
            Some(Value::Integer(1)),
            Some(Value::String("2020-01-02 03:04:05".into())),
        ],
        vec![Some(Value::Integer(2)), Some(Value::Null)],
        vec![Some(Value::Integer(3)), Some(Value::String(String::new()))],
        vec![Some(Value::Integer(4)), None],
    ];
    let runner = spy(schema(), Some(4), raw_rows.clone());
    let request = request();
    assert!(can_read_retained_page(driver.as_ref(), &request, DEFAULT));
    let ordinary = assemble_statements(
        driver.as_ref(),
        &LegacySqlDialect::new(driver.as_ref()),
        &runner.schema,
        "main",
        None,
        TABLE,
        ReadQueryShape::for_page(&request, DEFAULT, None),
    )
    .expect("ordinary plan");
    let add_main_to_source = |sql: &str| {
        let bare = format!("FROM {}", driver.quote_ident(TABLE));
        let qualified = format!("FROM \"main\".{}", driver.quote_ident(TABLE));
        sql.replacen(&bare, &qualified, 1)
    };
    let page = read_retained_page(
        driver.as_ref(),
        request,
        Counter::new(1),
        context(),
        &runner,
        DEFAULT,
    )
    .await
    .expect("scoped typed page");
    assert_eq!(runner.calls.load(Ordering::SeqCst), 2);
    assert_eq!(page.preview.data_sql, add_main_to_source(&ordinary.select));
    assert_eq!(
        page.preview.exact_count_sql,
        add_main_to_source(&ordinary.exact_count_statement)
    );
    assert_eq!(page.preview.count_sql.as_deref(), Some(EXPECTED_COUNT));
    assert_eq!(page.preview.count_kind, CountStrategy::Exact);
    assert_eq!(page.schema, runner.schema);
    assert_eq!(page.page.columns, runner.schema.columns);
    assert_eq!(page.page.rows, raw_rows);
    assert_eq!(page.page.total_rows, Some(4));
    assert_eq!(page.page.total_rows_kind, Some(CountStrategy::Exact));
    assert_eq!(page.page.page, 0);
    assert_eq!(page.page.page_size, 25);
    let ordinary_paging = paging_info(
        &ordinary.plan,
        &runner.schema.columns,
        &raw_rows,
        0,
        25,
        Some(4),
    );
    assert_eq!(
        serde_json::to_value(page.page.paging).unwrap(),
        serde_json::to_value(ordinary_paging).unwrap()
    );
}

#[tokio::test]
async fn retained_no_count_does_not_turn_reuse_into_unsupported_or_empty_into_missing() {
    let driver = driver(Default::default());
    for (skip_count, count_strategy, exact_total, expected_kind) in [
        (
            None,
            Some(CountStrategy::Unsupported),
            None,
            Some(CountStrategy::Unsupported),
        ),
        (Some(true), Some(CountStrategy::Exact), None, None),
        (
            None,
            Some(CountStrategy::Exact),
            Some(0),
            Some(CountStrategy::Exact),
        ),
    ] {
        let mut request = request();
        request.skip_count = skip_count;
        request.count_strategy = count_strategy;
        let runner = spy(schema(), exact_total, vec![]);
        let page = read_retained_page(
            driver.as_ref(),
            request,
            Counter::new(1),
            context(),
            &runner,
            DEFAULT,
        )
        .await
        .expect("scoped empty page");
        assert_eq!(runner.calls.load(Ordering::SeqCst), 2);
        assert_eq!(page.page.rows, Vec::<Vec<Option<Value>>>::new());
        assert_eq!(page.page.columns.len(), 2);
        assert_eq!(page.page.total_rows, exact_total.map(|x| x as i64));
        assert_eq!(page.page.total_rows_kind, expected_kind);
        assert_eq!(
            page.preview.count_sql.as_deref(),
            exact_total.map(|_| EXPECTED_COUNT)
        );
        assert_eq!(page.preview.exact_count_sql, EXPECTED_COUNT);
    }
}

#[tokio::test]
async fn invalid_scope_never_calls_retained_metadata_and_true_estimates_are_not_replaced() {
    let ordinary = driver(Default::default());
    let estimate = driver(MockDriverOptions {
        count_estimate_rows: Some(500),
        count_strategy: Some(CountStrategy::Estimated),
        ..Default::default()
    });
    let mut later = request();
    later.page = 1;
    let mut attached = request();
    attached.context.database = Some("archive".into());
    let mut explicit_schema = request();
    explicit_schema.context.schema = Some("main".into());
    let mut sort = request();
    sort.sorts = Some(vec![SortCondition {
        column: KEY.into(),
        descending: false,
    }]);
    let mut filter = request();
    filter.raw_where = Some("1 = 1".into());
    let mut page_size = request();
    page_size.page_size = 26;
    let cases = [
        (ordinary.as_ref(), later, DEFAULT),
        (ordinary.as_ref(), attached, DEFAULT),
        (ordinary.as_ref(), explicit_schema, DEFAULT),
        (ordinary.as_ref(), sort, DEFAULT),
        (ordinary.as_ref(), filter, DEFAULT),
        (ordinary.as_ref(), page_size, DEFAULT),
        (
            ordinary.as_ref(),
            request(),
            NativeTableDefaultOrder::Unordered,
        ),
        (
            ordinary.as_ref(),
            request(),
            NativeTableDefaultOrder::SinglePrimaryKeyDescending,
        ),
        (estimate.as_ref(), request(), DEFAULT),
    ];
    for (driver, request, order) in cases {
        assert!(!can_read_retained_page(driver, &request, order));
        let runner = spy(schema(), None, vec![]);
        assert!(matches!(
            read_retained_page(driver, request, Counter::new(1), context(), &runner, order,).await,
            Err(TableReadError::Validation(_))
        ));
        assert_eq!(runner.calls.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn unexpected_snapshot_shape_is_terminal_without_running_count_or_data() {
    let driver = driver(Default::default());
    let mut wrong_table = schema();
    wrong_table.table_name = TABLE.to_uppercase();
    let mut keyless = schema();
    keyless.primary_keys.clear();
    keyless.columns[0].is_primary_key = false;
    let mut composite = schema();
    composite.primary_keys.push(STAMP.into());
    composite.columns[1].is_primary_key = true;
    let mut inconsistent = schema();
    inconsistent.columns[0].is_primary_key = false;
    inconsistent.columns[1].is_primary_key = true;
    for state in [wrong_table, keyless, composite, inconsistent] {
        let runner = spy(state, None, vec![]);
        assert!(matches!(
            read_retained_page(
                driver.as_ref(),
                request(),
                Counter::new(1),
                context(),
                &runner,
                DEFAULT,
            )
            .await,
            Err(TableReadError::Validation(_))
        ));
        assert_eq!(runner.calls.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn incompatible_typed_result_does_not_escape_as_a_successful_page() {
    let driver = driver(Default::default());
    let mut wrong_headers = spy(schema(), Some(0), vec![]);
    wrong_headers.reverse_headers = true;
    for runner in [wrong_headers, spy(schema(), Some(3), vec![])] {
        assert!(matches!(
            read_retained_page(
                driver.as_ref(),
                request(),
                Counter::new(1),
                context(),
                &runner,
                DEFAULT,
            )
            .await,
            Err(TableReadError::Internal(_))
        ));
        assert_eq!(runner.calls.load(Ordering::SeqCst), 2);
    }
}
