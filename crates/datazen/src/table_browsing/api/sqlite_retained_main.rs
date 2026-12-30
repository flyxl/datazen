//! Structured plan for the opt-in Native SQLite first page. The host owns
//! attachment admission, the retained connection, and the rollback fence;
//! Core owns the ordinary browse decisions and result shaping.

// The reader accepts the exact structured plan validated by this use case.
// Keep the provider-specific wire type behind the table browsing API.
pub use datazen_driver_api::sqlite_retained_main::SqliteRetainedMainPlan as RetainedTablePlan;
use datazen_driver_api::sqlite_retained_main::{SqliteRetainedCount, SqliteRetainedPageSize};
use datazen_driver_api::QueryResult;

use super::*;

/// Private Native host port for a single already-retained, read-only SQLite
/// connection. Metadata and the structured read must use the same snapshot.
/// This port does not accept SQL text or resolve a new connection.
#[async_trait::async_trait]
pub trait RetainedTableReader: Send + Sync {
    /// Returns verified schema of the exact ordinary table in literal main.
    async fn schema(
        &self,
        context: &RequestContext,
        binding: &TargetBinding,
    ) -> Result<TableSchema, ApiError>;

    /// Execute only this structured count/page plan on the retained snapshot.
    async fn read(
        &self,
        context: &RequestContext,
        binding: &TargetBinding,
        plan: RetainedTablePlan,
    ) -> Result<RetainedTableRows, ApiError>;
}

/// Typed driver result kept in process. A verified SQL NULL travels as
/// `Some(Value::Null)`, distinct from missing data (`None`).
pub struct RetainedTableRows {
    pub page: QueryResult,
    pub exact_total: Option<u64>,
}

/// The ordinary page and the truthful preview of the statements that read it.
/// Return the retained schema as well: warming the host cache does not require
/// another metadata read or attach separately obtained schema to this page.
pub struct RetainedTablePage {
    pub page: TableDataResult,
    pub preview: TableReadPreviewSql,
    pub schema: TableSchema,
}

fn candidate(
    driver: &dyn DatabaseDriver,
    request: &TableReadRequest,
    shape: &ReadQueryShape<'_>,
) -> Option<(SqliteRetainedPageSize, CountPlan, SqliteRetainedCount)> {
    if driver.driver_type() != "sqlite"
        || request.context.driver_type != "sqlite"
        || request.context.database.as_deref() != Some("main")
        || request.context.schema.is_some()
        || request.manual_handle.is_some()
        || shape.page != 0
        || !shape.filters.unwrap_or_default().is_empty()
        || shape.raw_where.is_some()
        || shape.filter_logic.is_some()
        || !shape.sorts.unwrap_or_default().is_empty()
        || shape.default_order_columns.is_some()
        || shape.native_default_order != NativeTableDefaultOrder::Driver
        || shape.after_key.is_some()
        || shape.require_keyset
        || shape.cursor_depth != 0
        || !driver.supports_offset()
        || driver
            .pagination_syntax(u64::from(shape.page_size), 0)
            .clause
            .is_empty()
    {
        return None;
    }

    let page_size = match shape.page_size {
        25 => SqliteRetainedPageSize::Rows25,
        50 => SqliteRetainedPageSize::Rows50,
        100 => SqliteRetainedPageSize::Rows100,
        200 => SqliteRetainedPageSize::Rows200,
        500 => SqliteRetainedPageSize::Rows500,
        _ => return None,
    };
    // Auto is the ordinary driver's exact/estimated/unsupported decision, not
    // a guessed row count or a different policy at this new boundary.
    let count_plan = resolve_read_count(driver, "main", None, &request.context.table, shape);
    let count = match count_plan {
        CountPlan::Exact => SqliteRetainedCount::Exact,
        CountPlan::Reuse | CountPlan::Unsupported => SqliteRetainedCount::None,
        CountPlan::Estimated => return None,
    };
    Some((page_size, count_plan, count))
}

fn candidate_shape<'a>(
    request: &'a TableReadRequest,
    default_order: NativeTableDefaultOrder,
) -> ReadQueryShape<'a> {
    let raw_where = request
        .raw_where
        .as_deref()
        .map(str::trim)
        .filter(|raw| !raw.is_empty());
    ReadQueryShape::for_page(request, default_order, raw_where)
}

/// Request-only gate the host may use before taking a lease. Does not attest
/// the table kind, live owner, attachment, read-only identity or resulting PK.
pub fn can_read_retained_page(
    driver: &dyn DatabaseDriver,
    request: &TableReadRequest,
    default_order: NativeTableDefaultOrder,
) -> bool {
    validate_read_context(&request.context).is_ok()
        && candidate(driver, request, &candidate_shape(request, default_order)).is_some()
}

/// Read an admitted Native SQLite main first page without sending a free-form
/// query to the driver. On error, the caller must clean up the retained read;
/// Core never retries a failed schema/count/page on another connection.
pub async fn read_retained_page(
    driver: &dyn DatabaseDriver,
    request: TableReadRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn RetainedTableReader,
    default_order: NativeTableDefaultOrder,
) -> Result<RetainedTablePage, TableReadError> {
    validate_read_context(&request.context)?;
    let shape = candidate_shape(&request, default_order);
    let (page_size, count_plan, count) = candidate(driver, &request, &shape).ok_or_else(|| {
        TableReadError::Validation("Unsupported retained SQLite table read shape".into())
    })?;
    let binding = target_binding(&request.context, None, revision);
    let schema = runner.schema(&context, &binding).await?;
    let qualified_table = verify_schema(&schema, &request.context.table)?;
    let dialect = LegacySqlDialect::new(driver);
    let plan = resolve_read_paging(driver, &dialect, &schema, &shape)?;
    let [order] = plan.order.columns.as_slice() else {
        return Err(unsupported_order());
    };
    if plan.predicate.is_some() || order.descending || order.column != qualified_table.primary_key {
        return Err(unsupported_order());
    }

    let scoped_plan = RetainedTablePlan::new(
        schema.table_name.clone(),
        qualified_table.columns,
        qualified_table.primary_key,
        page_size,
        count,
    )
    .map_err(|_| TableReadError::Validation("Invalid retained SQLite table identifiers".into()))?;
    // The driver executes with this same renderer, independently of SQL that
    // the ordinary text path might have assembled for a different scope.
    let statements = scoped_plan.statements();
    let count_kind = match count_plan {
        CountPlan::Exact => CountStrategy::Exact,
        _ => CountStrategy::Unsupported,
    };
    let result = runner.read(&context, &binding, scoped_plan).await?;
    let page = shape_result(&schema, result, &plan, count_plan, shape.page_size)?;
    Ok(RetainedTablePage {
        page,
        preview: TableReadPreviewSql {
            data_sql: statements.data_sql,
            count_sql: statements.count_sql,
            exact_count_sql: statements.exact_count_sql,
            count_kind,
        },
        schema,
    })
}

fn unsupported_order() -> TableReadError {
    TableReadError::Validation(
        "Retained SQLite table read requires one primary key in ascending order".into(),
    )
}

struct QualifiedTable {
    primary_key: String,
    columns: Vec<String>,
}

fn verify_schema(
    schema: &TableSchema,
    expected_table: &str,
) -> Result<QualifiedTable, TableReadError> {
    if schema.table_name != expected_table || schema.columns.is_empty() {
        return Err(TableReadError::Validation(
            "Invalid retained SQLite table schema".into(),
        ));
    }
    // Require the exact catalog primary key, not first-column fallback or an
    // inferred key. Reject contradictory canonical keys and column flags.
    let [primary_key] = schema.primary_keys.as_slice() else {
        return Err(unsupported_order());
    };
    if browsing::pk_sources_disagree(&schema.columns, &schema.primary_keys) {
        return Err(unsupported_order());
    }
    Ok(QualifiedTable {
        primary_key: primary_key.clone(),
        columns: schema
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect(),
    })
}

fn shape_result(
    schema: &TableSchema,
    output: RetainedTableRows,
    plan: &PagingPlan,
    count_plan: CountPlan,
    page_size: u32,
) -> Result<TableDataResult, TableReadError> {
    let RetainedTableRows { page, exact_total } = output;
    let rows = page.rows;
    let expected_width = schema.columns.len();
    let row_count = rows.len() as u64;
    // The scoped driver returns the verified projection even on an empty
    // page. Require exact names in schema order (not a case-folded match).
    let headers_match = page.columns.len() == expected_width
        && page
            .columns
            .iter()
            .zip(&schema.columns)
            .all(|(actual, expected)| {
                actual.name == expected.name
                    && actual.data_type == expected.data_type
                    && actual.nullable == expected.nullable
            });
    if !headers_match
        || page.rows_affected.is_some()
        || row_count > u64::from(page_size)
        || rows.iter().any(|row| row.len() != expected_width)
    {
        return Err(TableReadError::Internal(
            "Invalid retained SQLite table result shape".into(),
        ));
    }
    let total_rows = match (count_plan, exact_total) {
        (CountPlan::Exact, Some(total)) if row_count == total.min(u64::from(page_size)) => {
            Some(i64::try_from(total).map_err(|_| invalid_count())?)
        }
        (CountPlan::Reuse | CountPlan::Unsupported, None) => None,
        _ => return Err(invalid_count()),
    };
    Ok(table_page_result(
        schema.columns.clone(),
        rows,
        total_rows,
        count_plan,
        false,
        plan,
        0,
        page_size,
    ))
}

fn invalid_count() -> TableReadError {
    TableReadError::Internal("Invalid retained SQLite exact count".into())
}

#[cfg(test)]
mod tests;
