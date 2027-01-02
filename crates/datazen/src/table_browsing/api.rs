//! Host-facing use-case surface for table browsing (host-boundary F4b).
//!
//! 固定 `api` 模块的写法（边界方案 §3）：入参是请求上下文 + 已构造好的
//! 端口与驱动，不依赖宿主工具包 / Axum / `AppState`。桌面宿主在这里只保留
//! 传输胶水（profile / driver 查找、平台装配）与执行端口的实现；Web 宿主
//! 以后复用同一批用例函数而不必再抄一份编排。
//!
//! ## 端口：[`TargetCommandRunner`]
//!
//! 消费者定义端口（R1，同 `table_editing::ports` 的纪律）：本模块不命名
//! runtime 门面。目标解析（桌面 = 平台适配器的 `resolve_execution_target`）、
//! 提交、轮询与产物收集由**持有 runtime 门面的那一侧**实现；算法（SQL 拼装、
//! 批布局、计数回退、结果合并）留在这里。
//!
//! ## 错误：[`TableReadError`]
//!
//! 用例层校验/构建失败走 `Validation` / `Internal`，与桌面原内联
//! `CommandError` 构造一一对应；端口失败（runtime / 目标解析）走 `Runtime`
//! **原样透传**——宿主映射表里 `ResourceBusy` 等可处置变体不容折叠（折叠
//! 会改变 IPC 错误类别）。桌面实现 `From<TableReadError> for CommandError`
//! 是唯一一份桌面映射表，Web 宿主以后自持 HTTP 版。
//!
//! 本刀收表读取的两条用例：分页读（[`read_table_page`]）与 DB-15 预览
//! （[`preview_table_read`]）。写链路（commit/preview changes）在
//! `table_editing`；查询历史在 `history`；均不在本模块。

use datazen_driver_api::keyset::{
    CursorValue, KeysetUnavailableReason, PagePagingInfo, PagingMode,
};
use datazen_driver_api::sql_target::SqlTarget;
use datazen_driver_api::{
    ColumnSchema, ConnectionHandle, CountStrategy, DatabaseDriver, DriverError, LegacySqlDialect,
    SqlDialect, TableDataResult, TableSchema, Value,
};
use serde::Deserialize;
use serde_json::{json, Value as Json};

use crate::execution::application::command_policy::inject_sql_target_fields;
use crate::execution::target::{ExecutionTarget, NamespaceTarget, ObjectTarget};
use crate::execution::SessionHandle;
use crate::shared::context::RequestContext;
use crate::shared::error::{ApiError, ApiErrorCode};
use crate::shared::id::{ConnectionId, Counter};
use crate::table_editing::change_set::{validate_table_context, RowChangeTableContext};
use crate::table_editing::TableEditingError;

use super::browsing;
use super::executor::filter_sql::{validate_filters, FilterRejection};
use super::executor::raw_where::validate_raw_where;
use super::executor::table_read_sql::{
    build_unbounded_select_sql, build_unbounded_select_sql_for_relation, count_sql,
    paged_select_sql,
};
use super::executor::{
    keyset_refusal, paging_info, resolve_paging, FilterCondition, PagingPlan, SortCondition,
};
use super::paging::{keyset_decision, resolve_order_spec_multi, KeysetDecision, KeysetSeek};

#[cfg(feature = "retained-table-page")]
mod sqlite_retained_main;
#[cfg(feature = "retained-table-page")]
pub use sqlite_retained_main::{
    can_read_retained_page, read_retained_page, RetainedTablePage, RetainedTablePlan,
    RetainedTableReader, RetainedTableRows,
};

mod loaded_export;
pub use loaded_export::verified_loaded_page_sql;

/// Optional default order for the native host's interactive table reads.
/// A caller's explicit sort always wins. This is not part of the IPC DTO.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeTableDefaultOrder {
    #[default]
    Driver,
    SinglePrimaryKeyDescending,
    Unordered,
}

/// In-process evidence of how the rows were read, not a wire field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRowProvenance {
    DriverTyped,
    Unconfirmed,
}

/// Owned, in-process page receipt. The established transport response takes
/// only the column list; a Native adapter can warm a scoped structure cache
/// with the same schema the successful read used, without copying metadata.
pub struct NativeTableRead {
    pub schema: TableSchema,
    pub rows: Vec<Vec<Option<Value>>>,
    pub total_rows: Option<i64>,
    pub total_rows_kind: Option<CountStrategy>,
    pub paging: Option<PagePagingInfo>,
    pub page: u32,
    pub page_size: u32,
    pub applied_plan: Option<TableReadPreviewSql>,
    pub provenance: NativeRowProvenance,
    /// The typed page ran on the very same path and observed the planned
    /// relation's column names and order. This isn't a DDL lock or a grant.
    pub schema_matches_page: bool,
    pub loaded_export_order: Option<super::paging::OrderSpec>,
}

impl NativeTableRead {
    fn into_table_data(self) -> TableDataResult {
        TableDataResult {
            columns: self.schema.columns,
            rows: self.rows,
            total_rows: self.total_rows,
            total_rows_kind: self.total_rows_kind,
            page: self.page,
            page_size: self.page_size,
            paging: self.paging,
        }
    }
}

/// A table read request as it arrives over IPC (camelCase on the wire).
///
/// The context is the grid's [`RowChangeTableContext`]: the read and the write
/// address the same table identity, so the vocabulary is shared rather than
/// duplicated field-by-field.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableReadRequest {
    pub manual_handle: Option<SessionHandle>,
    pub context: RowChangeTableContext,
    pub page: u32,
    pub page_size: u32,
    pub filters: Option<Vec<FilterCondition>>,
    pub sorts: Option<Vec<SortCondition>>,
    pub skip_count: Option<bool>,
    pub filter_logic: Option<String>,
    /// The raw `WHERE` predicate of the raw filter mode (DBR-04): a single
    /// boolean expression, validated by the host before anything is built.
    ///
    /// An empty or whitespace-only fragment means "no raw filter", exactly
    /// as an absent `filters` list means "no structured filter". `None` and
    /// `Some("")` are therefore the same request, which is what a caller
    /// that clears its raw draft without touching the structured list needs
    /// to be able to say.
    pub raw_where: Option<String>,
    /// The row-count strategy the caller asks for. `None` leaves the choice
    /// to the driver.
    pub count_strategy: Option<CountStrategy>,
    /// The columns to order by when the caller did not ask for an order. An
    /// empty list means "do not order at all".
    pub default_order_columns: Option<Vec<String>>,
    /// The boundary of the page: the key values of the last row of the
    /// previous page. `None` — the default — is the first page of a read.
    ///
    /// The field is optional so that a caller that does not know about it is
    /// not broken by it: an older front end sends no boundary and gets the
    /// offset read it always got.
    pub after_key: Option<Vec<CursorValue>>,
    /// "This read needs keyset paging; do not fall back to an offset."
    ///
    /// The default is `false`, and `false` means the read **degrades**: when
    /// the page cannot be read by seek, the host reads it by offset and says
    /// so in the answer. A caller that cannot accept an offset read asks for
    /// it explicitly and gets an error instead of a different page.
    pub require_keyset: Option<bool>,
    /// How many boundaries the caller holds in its chain.
    ///
    /// The host refuses a chain that is deeper than it accepts: a boundary
    /// that far from the first page describes a moment in the past that the
    /// data underneath has almost certainly left.
    pub cursor_depth: Option<u32>,
}

/// The request of a DB-15 preview: the query shape of a page read, plus the
/// one switch that only a preview makes sense of.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableReadPreviewRequest {
    pub manual_handle: Option<SessionHandle>,
    pub context: RowChangeTableContext,
    pub page: u32,
    pub page_size: u32,
    pub filters: Option<Vec<FilterCondition>>,
    pub sorts: Option<Vec<SortCondition>>,
    pub filter_logic: Option<String>,
    /// The raw `WHERE` predicate of the raw filter mode (DBR-04). The same
    /// field, the same validation and the same refusal a read applies — a
    /// preview of a statement the read would refuse is a lie, not a preview.
    pub raw_where: Option<String>,
    pub count_strategy: Option<CountStrategy>,
    pub default_order_columns: Option<Vec<String>>,
    pub after_key: Option<Vec<CursorValue>>,
    pub require_keyset: Option<bool>,
    pub cursor_depth: Option<u32>,
    /// Read the whole filtered table instead of one page: the paging frame
    /// (`LIMIT`/`OFFSET` and the seek predicate) is dropped.
    ///
    /// The filtered full-table export streams this statement — the export and
    /// the grid read the same builder, so the exported rows are the rows the
    /// filters really select (DB-15).
    pub unbounded: Option<bool>,
}

pub use datazen_sql::table_read::TableReadPreviewSql;

/// The error surface of the table-read use cases.
///
/// 变体与桌面原内联 `CommandError` 构造一一对应（`Validation` / `Internal`
/// 同文案直转）；`Runtime` 不折不动——`ResourceBusy` 在宿主映射表里是独立
/// 可处置类别，折叠成 `Internal` 会改变 IPC 错误外观。
#[derive(Debug, thiserror::Error)]
pub enum TableReadError {
    /// 执行端口失败（目标解析、提交、轮询、产物收集），原样交给宿主映射。
    #[error(transparent)]
    Runtime(#[from] ApiError),
    /// 用例层校验或构建失败。
    #[error("{0}")]
    Validation(String),
    /// 用例层内部故障（如驱动声明了估计计数却不给语句）。
    #[error("{0}")]
    Internal(String),
}

impl From<FilterRejection> for TableReadError {
    fn from(rejection: FilterRejection) -> Self {
        Self::Validation(rejection.contract_message())
    }
}

/// Where and under which identity a table command runs.
///
/// One read resolves these once and reuses them for every statement it sends
/// (schema round trip, page batch, fallback count), so a page and its count
/// cannot drift onto different targets.
#[derive(Clone)]
pub struct TargetBinding {
    /// The explicit target the commands run at.
    pub target: ExecutionTarget,
    /// The connection config revision the caller read; a mismatch fails closed.
    pub revision: Counter,
    /// An editor session handle to run in, when the caller holds one. `None`
    /// runs at the target through the host's resolution path.
    pub manual_handle: Option<SessionHandle>,
}

/// Run table reads at a resolved target (F4b port).
///
/// 消费者定义端口（R1）：实现方持有 runtime 门面与目标解析（桌面 = 平台
/// 适配器），完成提交令牌、执行、终态轮询与产物分块收集。返回的
/// `Vec<Json>` 是产物输出块的原样序列（`rows` / `commandResult` 两种形状
/// 都真实存在，由 [`statement_row_sets`] 统一解读）。
///
/// 端口**不重试、不缓存、不做业务判断**；失败一律 `ApiError`。
#[async_trait::async_trait]
pub trait TargetCommandRunner: Send + Sync {
    /// A handle already resolved for this entire ordinary read. Runners
    /// with artifact or manual-transaction semantics must leave this absent.
    fn inline_table_session(&self) -> Option<(&dyn DatabaseDriver, &ConnectionHandle)> {
        None
    }

    /// Execute `command` with `input` under `binding`, returning every output
    /// chunk the execution published.
    async fn run(
        &self,
        context: &RequestContext,
        binding: &TargetBinding,
        command: &str,
        input: Json,
    ) -> Result<Vec<Json>, ApiError>;
}

/// What a read does about its row count.
///
/// "Reuse the total you already have" and "this database cannot count" are
/// two different facts and they answer differently: the first means the
/// response carries no count at all, the second means it carries a count
/// nobody can provide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CountPlan {
    Reuse,
    Unsupported,
    Exact,
    Estimated,
}

/// The query-shape half of a read request (DB-15).
///
/// Everything the statement assembly needs, independent of where the request
/// came from: a real page read and a preview differ only in whether the
/// assembled statements are executed, never in how they are built.
struct ReadQueryShape<'a> {
    page: u32,
    page_size: u32,
    filters: Option<&'a [FilterCondition]>,
    sorts: Option<&'a [SortCondition]>,
    filter_logic: Option<&'a str>,
    /// The validated raw predicate (DBR-04), or `None`. Empty by the time it
    /// reaches here: the request handlers map an empty fragment to `None`
    /// before the shape is built.
    raw_where: Option<&'a str>,
    count_strategy: Option<CountStrategy>,
    default_order_columns: Option<&'a [String]>,
    native_default_order: NativeTableDefaultOrder,
    after_key: Option<&'a [CursorValue]>,
    require_keyset: bool,
    cursor_depth: u32,
    /// The caller already holds a total and wants no count statement.
    skip_count: bool,
}

impl<'a> ReadQueryShape<'a> {
    fn for_page(
        request: &'a TableReadRequest,
        native_default_order: NativeTableDefaultOrder,
        raw_where: Option<&'a str>,
    ) -> Self {
        Self {
            page: request.page,
            page_size: request.page_size,
            filters: request.filters.as_deref(),
            sorts: request.sorts.as_deref(),
            filter_logic: request.filter_logic.as_deref(),
            raw_where,
            count_strategy: request.count_strategy,
            default_order_columns: request.default_order_columns.as_deref(),
            native_default_order,
            after_key: request.after_key.as_deref(),
            require_keyset: request.require_keyset.unwrap_or(false),
            cursor_depth: request.cursor_depth.unwrap_or(0),
            skip_count: request.skip_count.unwrap_or(false),
        }
    }
}

/// The statements a read (or a preview) would run, before anything runs.
struct AssembledStatements {
    /// The statement that reads the rows of the page.
    select: String,
    /// The statement that counts the rows, when one runs with the read —
    /// the exact `COUNT(*)` for an exact plan, the driver's estimate for an
    /// estimated plan, `None` when no count runs at all.
    count_statement: Option<String>,
    /// The exact `COUNT(*)` of the filtered table, whatever the plan is.
    ///
    /// A read that asked for an estimate still falls back to this statement
    /// when the estimate comes back unusable, and a preview shows it — the
    /// fallback and the plan must ask the same question.
    exact_count_statement: String,
    /// How the count is obtained.
    count_plan: CountPlan,
    /// The paging plan the select was built with.
    plan: PagingPlan,
}

impl AssembledStatements {
    /// Present the SQL the driver's target-aware execution will actually send.
    /// Both a prospective preview and a retained page use the same rewrite;
    /// the planner does not open another session or send any of these statements.
    fn preview(
        &self,
        driver: &dyn DatabaseDriver,
        target: SqlTarget<'_>,
        data_sql: &str,
    ) -> TableReadPreviewSql {
        let qualify = |sql: &str| driver.qualified_sql(sql, target);
        TableReadPreviewSql {
            data_sql: qualify(data_sql),
            count_sql: self.count_statement.as_deref().map(qualify),
            exact_count_sql: qualify(&self.exact_count_statement),
            count_kind: match self.count_plan {
                CountPlan::Reuse | CountPlan::Unsupported => CountStrategy::Unsupported,
                CountPlan::Exact => CountStrategy::Exact,
                CountPlan::Estimated => CountStrategy::Estimated,
            },
        }
    }
}

fn resolve_read_paging(
    driver: &dyn DatabaseDriver,
    dialect: &dyn SqlDialect,
    schema: &TableSchema,
    shape: &ReadQueryShape<'_>,
) -> Result<PagingPlan, TableReadError> {
    // The primary key has one source: the schema's own normalised list. The
    // column flags are a second, possibly stale, copy of the same fact, and
    // a driver that fills one and not the other used to lose its key here
    // and order by the first column instead.
    let primary_keys = schema.effective_primary_keys();
    browsing::report_pk_source_disagreement(&schema.table_name, &schema.columns, &primary_keys);
    let unordered = shape.native_default_order == NativeTableDefaultOrder::Unordered
        && shape.sorts.unwrap_or_default().is_empty();
    // Deliberately unordered reads cannot reuse a boundary from a different
    // ordering. The stock native caller does not hold such a cursor.
    if unordered && shape.after_key.is_some() {
        return Err(TableReadError::Validation(
            "An unordered native table read cannot use a seek boundary.".into(),
        ));
    }
    let default_order = if unordered {
        Vec::new()
    } else {
        browsing::resolve_default_order(
            driver,
            &schema.columns,
            &primary_keys,
            shape.default_order_columns,
        )
    };
    // The order of this read, and whether it is a total order. The decision
    // is made once, here: the statement, the boundary and the answer to the
    // caller all read it from the same place.
    //
    // The caller's explicit sort list is ordered (DB-11): its positions are
    // the ORDER BY positions, and a one-entry list resolves to the exact
    // single-column order this path always built. This is the IPC edge that
    // used to truncate `sorts` to its first entry — every column after the
    // first silently disappeared here, which is why the grid could not sort
    // by more than one column even with a plural contract on the wire.
    let mut explicit_sorts: Vec<(&str, bool)> = shape
        .sorts
        .unwrap_or_default()
        .iter()
        .map(|sort| (sort.column.as_str(), sort.descending))
        .collect();
    if explicit_sorts.is_empty()
        && shape.native_default_order == NativeTableDefaultOrder::SinglePrimaryKeyDescending
    {
        if let [primary_key] = primary_keys.as_slice() {
            explicit_sorts.push((primary_key.as_str(), true));
        }
    }
    let order = resolve_order_spec_multi(&explicit_sorts, &default_order, &primary_keys);
    let decision = if unordered {
        // A regular keyset decision may add primary keys even to an empty
        // order. Do not silently order an explicitly unordered native read.
        KeysetDecision {
            order,
            seek: KeysetSeek::Unavailable {
                reason: KeysetUnavailableReason::NoStableOrder,
            },
        }
    } else {
        keyset_decision(order, &schema.columns)
    };
    let plan = resolve_paging(
        driver,
        &decision,
        shape.after_key,
        shape.page,
        dialect,
        u64::from(shape.page_size),
    );

    // A caller that needs keyset paging and cannot have it is told so; a
    // caller that does not care reads the page by offset and is told that
    // too, in the answer.
    if let Some(message) = keyset_refusal(&plan, shape.require_keyset, shape.cursor_depth) {
        return Err(TableReadError::Validation(message));
    }

    Ok(plan)
}

fn resolve_read_count(
    driver: &dyn DatabaseDriver,
    database: &str,
    schema_name: Option<&str>,
    table: &str,
    shape: &ReadQueryShape<'_>,
) -> CountPlan {
    if shape.skip_count {
        CountPlan::Reuse
    } else {
        match browsing::resolve_count_strategy(
            driver,
            shape.count_strategy,
            false,
            // A raw predicate filters as surely as a structured list does:
            // the count strategy decides with both in view (DBR-04).
            browsing::has_effective_filters(shape.filters) || shape.raw_where.is_some(),
            database,
            schema_name,
            table,
        ) {
            CountStrategy::Unsupported => CountPlan::Unsupported,
            CountStrategy::Exact => CountPlan::Exact,
            CountStrategy::Estimated => CountPlan::Estimated,
        }
    }
}

/// Assemble the statements of a table read without executing anything.
///
/// This is the single place the ordinary read's SQL exists (DB-15): the preview shows
/// what this builds, the filtered export streams what this builds, and a
/// page read executes what this builds — one builder, no drift. The byte
/// identity of the offset statement is the contract the tests pin.
fn assemble_statements(
    driver: &dyn DatabaseDriver,
    dialect: &dyn SqlDialect,
    schema: &TableSchema,
    database: &str,
    schema_name: Option<&str>,
    table: &str,
    shape: ReadQueryShape<'_>,
) -> Result<AssembledStatements, TableReadError> {
    let plan = resolve_read_paging(driver, dialect, schema, &shape)?;
    let select = paged_select_sql(
        &schema.table_name,
        &schema.columns,
        shape.filters,
        &plan.order,
        plan.mode,
        plan.predicate.as_deref(),
        dialect,
        u64::from(shape.page_size),
        u64::from(shape.page).saturating_mul(u64::from(shape.page_size)),
        shape.filter_logic,
        shape.raw_where,
    )?
    .sql;

    let count_plan = resolve_read_count(driver, database, schema_name, table, &shape);
    // The exact `COUNT(*)` is always built (DB-15): the preview shows it, and
    // a read whose estimate came back unusable falls back to it — the fallback
    // and the plan must ask the same question, so the statement exists in
    // exactly one place.
    let exact_count_statement = count_sql(
        &schema.table_name,
        shape.filters,
        dialect,
        shape.filter_logic,
        shape.raw_where,
    )?;
    let count_statement = match count_plan {
        CountPlan::Exact => Some(exact_count_statement.clone()),
        CountPlan::Estimated => Some(
            driver
                .count_estimate_sql(database, schema_name, table)
                .ok_or_else(|| {
                    TableReadError::Internal(
                        "the driver declared an estimated row count but produced no statement"
                            .into(),
                    )
                })?,
        ),
        CountPlan::Reuse | CountPlan::Unsupported => None,
    };

    Ok(AssembledStatements {
        select,
        count_statement,
        exact_count_statement,
        count_plan,
        plan,
    })
}

type InlineTablePath<'a> = (
    &'a dyn DatabaseDriver,
    &'a dyn datazen_driver_api::browsing::InlineTableQuery,
    &'a ConnectionHandle,
);

/// Choose one execution path before obtaining any metadata. A typed schema
/// may be used again only with row metadata from that same borrowed handle.
struct TableReadPath<'a> {
    context: &'a RequestContext,
    runner: &'a dyn TargetCommandRunner,
    binding: &'a TargetBinding,
    inline: Option<InlineTablePath<'a>>,
}

impl<'a> TableReadPath<'a> {
    fn new(
        context: &'a RequestContext,
        runner: &'a dyn TargetCommandRunner,
        binding: &'a TargetBinding,
    ) -> Self {
        let inline = if binding.manual_handle.is_none() {
            runner
                .inline_table_session()
                .and_then(|(driver, handle)| Some((driver, driver.inline_table_query()?, handle)))
        } else {
            None
        };
        Self {
            context,
            runner,
            binding,
            inline,
        }
    }

    /// The one schema a read (or preview) assembles against.
    async fn schema(
        &self,
        table: &str,
        database: &str,
        schema: Option<&str>,
    ) -> Result<TableSchema, TableReadError> {
        if let Some((driver, _, handle)) = self.inline {
            return driver
                .get_table_schema(
                    handle,
                    table,
                    database,
                    SqlTarget::new(None, schema).schema(),
                )
                .await
                .map_err(inline_table_error);
        }
        let outputs = self.runner
            .run(
                self.context,
                self.binding,
                "get_table_schema",
                // A selected catalog relation already has its namespace;
                // a dot in the name isn't a qualification separator.
                json!({"table": table, "database": database, "schema": schema, "tableIsLiteral": true}),
            )
            .await?;
        let definition = outputs
            .into_iter()
            .find(|output| output["kind"] == "commandResult")
            .and_then(|mut output| output.get_mut("data")?.get_mut("schema").map(Json::take))
            .ok_or_else(|| {
                TableReadError::Validation("Typed table schema result unavailable".into())
            })?;
        serde_json::from_value(definition)
            .map_err(|_| TableReadError::Validation("Invalid table schema result".into()))
    }

    /// Only an inline page with the expected observed columns can provide
    /// a cache receipt; legacy artifacts continue to report unconfirmed types.
    async fn rows(
        &self,
        sql: &str,
        target: SqlTarget<'_>,
        planned_page: Option<(usize, &[ColumnSchema])>,
    ) -> Result<(StatementRows, NativeRowProvenance, bool), TableReadError> {
        if let Some((_, query, handle)) = self.inline {
            let result = query
                .query_table_at(handle, sql, target)
                .await
                .map_err(inline_table_error)?;
            let schema_matches_page = planned_page.is_some_and(|(index, columns)| {
                result
                    .results
                    .get(index)
                    .is_some_and(|page| page_matches_schema(page, columns))
            });
            let rows = result
                .results
                .into_iter()
                .enumerate()
                .map(|(index, statement)| (index as u64, statement.rows))
                .collect();
            return Ok((rows, NativeRowProvenance::DriverTyped, schema_matches_page));
        }
        let mut input = json!({ "sql": sql });
        inject_sql_target_fields(&mut input, target.database(), target.schema());
        let outputs = self
            .runner
            .run(self.context, self.binding, "query", input)
            .await?;
        let rows = statement_row_sets(outputs)?;
        Ok((rows, NativeRowProvenance::Unconfirmed, false))
    }
}

fn page_matches_schema(
    page: &datazen_driver_api::StatementResult,
    columns: &[ColumnSchema],
) -> bool {
    !columns.is_empty()
        && page
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .eq(columns.iter().map(|column| column.name.as_str()))
        && page.rows.iter().all(|row| row.len() == columns.len())
}

fn inline_table_error(error: DriverError) -> TableReadError {
    ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string()).into()
}

/// Decode the common JSON scalars without routing each cell through serde's
/// untagged-enum content buffer. Compound values retain the generic fallback
/// so the existing `Value` wire interpretation stays authoritative.
fn decode_table_cell(value: Json) -> Result<Option<Value>, ()> {
    match value {
        Json::Null => Ok(None),
        Json::Bool(value) => Ok(Some(Value::Bool(value))),
        Json::Number(number) => {
            if let Some(value) = number.as_i64() {
                Ok(Some(Value::Integer(value)))
            } else if let Some(value) = number.as_f64() {
                Ok(Some(Value::Float(value)))
            } else {
                serde_json::from_value(Json::Number(number))
                    .map(Some)
                    .map_err(|_| ())
            }
        }
        Json::String(value) => Ok(Some(Value::String(value))),
        other => serde_json::from_value(other).map(Some).map_err(|_| ()),
    }
}

/// Move a row-shaped JSON payload into its typed cells. The nested arrays are
/// the stable table result shape; malformed outer or row shapes remain errors.
fn decode_table_rows(rows: Json) -> Result<Vec<Vec<Option<Value>>>, ()> {
    let Json::Array(rows) = rows else {
        return Err(());
    };
    rows.into_iter()
        .map(|row| {
            let Json::Array(cells) = row else {
                return Err(());
            };
            cells.into_iter().map(decode_table_cell).collect()
        })
        .collect()
}

/// Tagged and untagged runtime row chunks, or a command result in batch order.
fn statement_row_sets(outputs: Vec<Json>) -> Result<StatementRows, TableReadError> {
    let mut statements = StatementRows::new();
    for mut output in outputs {
        let kind = output["kind"].as_str();
        let streamed_rows = kind == Some("rows")
            || (kind.is_none() && output.get("rows").is_some_and(serde_json::Value::is_array));
        if streamed_rows {
            let index = output["statementIndex"].as_u64().ok_or_else(|| {
                TableReadError::Validation("Result statement identity unavailable".into())
            })?;
            let rows = output.get_mut("rows").map(Json::take).unwrap_or_default();
            let chunk = decode_table_rows(rows)
                .map_err(|_| TableReadError::Validation("Invalid table result rows".into()))?;
            // Drivers publish a final empty result chunk after each statement;
            // appending it keeps the row data and adds nothing.
            statements.entry(index).or_default().extend(chunk);
            continue;
        }
        match kind {
            Some("commandResult") => {
                let results = output
                    .get_mut("data")
                    .and_then(|data| data.get_mut("results"))
                    .and_then(Json::as_array_mut)
                    .map(std::mem::take)
                    .unwrap_or_default();
                for (index, mut result) in results.into_iter().enumerate() {
                    let rows = result.get_mut("rows").map(Json::take).unwrap_or_default();
                    let rows = decode_table_rows(rows).map_err(|_| {
                        TableReadError::Validation("Invalid table result rows".into())
                    })?;
                    statements.entry(index as u64).or_default().extend(rows);
                }
            }
            _ => continue,
        }
    }
    Ok(statements)
}

/// Validate the grid's table context for a read-shaped request.
///
/// The host runs the same check before its profile lookup (its copy keeps the
/// error order stable for this transport); this copy is the one that holds
/// when a second transport calls the use case directly.
fn validate_read_context(context: &RowChangeTableContext) -> Result<(), TableReadError> {
    validate_table_context(context).map_err(|error| match error {
        TableEditingError::Validation(message) => TableReadError::Validation(message),
        other => TableReadError::Internal(other.to_string()),
    })
}

/// Bind the target a table command runs at: the table object inside its
/// namespace, under the config revision the caller read.
fn target_binding(
    context: &RowChangeTableContext,
    manual_handle: Option<SessionHandle>,
    revision: Counter,
) -> TargetBinding {
    TargetBinding {
        target: ExecutionTarget::new(
            ConnectionId::new(&context.connection_id),
            NamespaceTarget::new(
                context.database.clone(),
                None,
                context.schema.clone(),
                Vec::new(),
            ),
        )
        .with_object(ObjectTarget::new("table", context.table.clone())),
        revision,
        manual_handle,
    }
}

/// The raw predicate of a request after the two gates every channel has to
/// pass (DBR-04).
///
/// * The driver has to declare [`DatabaseDriver::supports_raw_where_filter`]
///   — a driver that cannot vouch for the fragment never sees one, and a
///   caller that sends one anyway is refused with a readable error instead
///   of a silent drop.
/// * The fragment has to be a single boolean expression
///   ([`validate_raw_where`]): no statement verbs, no `;`, no comments, no
///   paging or ordering clauses, balanced parentheses, closed literals.
///
/// An empty or whitespace-only fragment maps to `None`: "no raw filter" is
/// the same request whether the caller spelled it with an absent key or an
/// empty string, which is what a caller that clears its raw draft needs to
/// be able to say without touching the structured list.
fn validated_raw_where<'a>(
    driver: &dyn DatabaseDriver,
    raw_where: Option<&'a str>,
) -> Result<Option<&'a str>, TableReadError> {
    let Some(fragment) = raw_where.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if !driver.supports_raw_where_filter() {
        return Err(TableReadError::Validation(
            "grid.filter.rawWhereUnsupported: this database does not support the raw WHERE filter"
                .into(),
        ));
    }
    if let Err(rejection) = validate_raw_where(fragment) {
        return Err(TableReadError::Validation(rejection.contract_message()));
    }
    Ok(Some(fragment))
}

/// Read one page of a table through an explicit target execution.
///
/// The count and the rows travel in one statement batch; a failed estimate
/// degrades to a rows-only batch and then to the exact `COUNT(*)`, never to a
/// missing page (DB-15). The host has already validated the profile, the
/// driver type and the filters; every check here re-runs because it must also
/// hold when a second transport calls this function.
pub async fn read_table_page(
    driver: &dyn DatabaseDriver,
    request: TableReadRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
) -> Result<TableDataResult, TableReadError> {
    read_native_table_page(
        driver,
        request,
        revision,
        context,
        runner,
        NativeTableDefaultOrder::Driver,
    )
    .await
}

/// Read the same qualified table as the legacy entry point, with an optional
/// native-only default. A user-authored sort and the existing wire shape are
/// unchanged; the policy is resolved using this read's authoritative schema.
pub async fn read_native_table_page(
    driver: &dyn DatabaseDriver,
    request: TableReadRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
) -> Result<TableDataResult, TableReadError> {
    read_native_table_page_with_plan(
        driver,
        &request,
        revision,
        context,
        runner,
        native_default_order,
        false,
    )
    .await
    .map(NativeTableRead::into_table_data)
}

/// Optionally retain the plan assembled for this very native page read.
/// Opening a UI preview subsequently performs no metadata or query work.
/// The caller can move the accepted request into its export receipt after the read.
pub async fn read_native_table_page_with_plan(
    driver: &dyn DatabaseDriver,
    request: &TableReadRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
    retain_plan: bool,
) -> Result<NativeTableRead, TableReadError> {
    validate_read_context(&request.context)?;
    if request.page_size == 0 || request.page_size > 10000 {
        return Err(TableReadError::Validation("Invalid table page size".into()));
    }
    // The filter list is checked before anything is built or fetched: a filter
    // this database cannot serve, or one that is missing a value, has to fail
    // before the statement is assembled and before the connection is used.
    validate_filters(
        driver.supported_filter_operators(),
        request.filters.as_deref().unwrap_or_default(),
    )?;
    // The raw predicate passes the same two gates before anything is built
    // (DBR-04): the driver has to declare the channel, and the fragment has
    // to be a single boolean expression.
    let raw_where = validated_raw_where(driver, request.raw_where.as_deref())?;
    let binding = target_binding(&request.context, request.manual_handle.clone(), revision);
    let database = request
        .context
        .database
        .as_deref()
        .ok_or_else(|| TableReadError::Validation("Table database required".into()))?;
    let path = TableReadPath::new(&context, runner, &binding);
    let schema = path
        .schema(
            &request.context.table,
            database,
            request.context.schema.as_deref(),
        )
        .await?;
    // SQL construction depends on the dialect contract only; execution below
    // still goes through the driver's explicit target path.
    let dialect = LegacySqlDialect::new(driver);
    // One assembly for everything (DB-15): the page statement, the count
    // statement and the count plan are built in the one place a preview can
    // reach, so what runs is what a preview would have shown.
    let assembled = assemble_statements(
        driver,
        &dialect,
        &schema,
        database,
        request.context.schema.as_deref(),
        &request.context.table,
        ReadQueryShape::for_page(request, native_default_order, raw_where),
    )?;
    // Every statement qualifies its bare relation against the same target (F7).
    let target = SqlTarget::new(Some(database), request.context.schema.as_deref());
    let applied_plan = retain_plan.then(|| assembled.preview(driver, target, &assembled.select));
    let select = assembled.select;
    let mut count_plan = assembled.count_plan;
    // The count travels in the same statement batch as the rows, so a read
    // still costs one round trip.
    let sql = match count_plan {
        CountPlan::Reuse | CountPlan::Unsupported => select.clone(),
        // The statement is assembled already; the batch is the only way the
        // count and the rows share one round trip.
        CountPlan::Exact => {
            let count = assembled.count_statement.ok_or_else(|| {
                TableReadError::Internal("Exact count statement unavailable".into())
            })?;
            format!("{count};\n{select}")
        }
        CountPlan::Estimated => {
            let estimate = assembled.count_statement.ok_or_else(|| {
                TableReadError::Internal(
                    "the driver declared an estimated row count but produced no statement".into(),
                )
            })?;
            format!("{estimate};\n{select}")
        }
    };
    let mut estimate_failed = false;
    let initial_row_index = usize::from(matches!(
        count_plan,
        CountPlan::Exact | CountPlan::Estimated
    ));
    let executed = path
        .rows(&sql, target, Some((initial_row_index, &schema.columns)))
        .await;
    let (statements, provenance, schema_matches_page) = match executed {
        Ok(batch) => batch,
        // The estimate shares the batch with the rows, so a failed estimate
        // takes the batch down with it. The rows are then asked for on their
        // own: a missing row count must not cost the user the rows.
        Err(TableReadError::Runtime(error)) if count_plan == CountPlan::Estimated => {
            tracing::warn!(
                %database,
                table = %request.context.table,
                %error,
                "table read: the row count estimate failed; reading the rows on their own"
            );
            estimate_failed = true;
            path.rows(&select, target, Some((0, &schema.columns)))
                .await?
        }
        Err(error) => return Err(error),
    };
    // A batch that carries a count puts it first and the rows second; a
    // batch that carries only the rows has the rows at index 0.
    let count_at = match count_plan {
        CountPlan::Exact | CountPlan::Estimated if !estimate_failed => Some(0u64),
        _ => None,
    };
    let rows_at = u64::from(count_at.is_some());
    let mut rows = Vec::new();
    let mut total_rows = None;
    for (index, result_rows) in statements {
        if count_at == Some(index) {
            // Drivers publish a final empty result chunk after each statement.
            // Do not let that metadata-only chunk erase the count row.
            let cell = result_rows
                .first()
                .and_then(|row| row.first())
                .and_then(Option::as_ref);
            // The shared layer owns both readings, so the two host entry
            // points cannot drift into two different shapes of the same DTO.
            let count = match count_plan {
                // An estimate has its own gate: a negative number is not an
                // estimate of anything — it is what PostgreSQL says about a
                // relation the planner never looked at. It must not travel
                // as a row count.
                CountPlan::Estimated => cell.and_then(browsing::estimated_count_cell),
                // The exact count keeps the reading this path has always had.
                _ => cell.and_then(browsing::target_count_cell),
            };
            if let Some(count) = count {
                total_rows = Some(count);
            }
        } else if index == rows_at {
            rows = result_rows;
        }
    }
    // An unusable estimate is the absence of a fact, not a fact.
    //
    // PostgreSQL answers `-1` for a relation the planner never looked at, and
    // that is exactly the state of a table created and filled moments ago —
    // the common case for "open the table I just made". Reporting "the count
    // is unavailable" there is worse than paying one `COUNT(*)`: the rows are
    // already in hand, the table is small by construction, and the same read
    // already counts exactly whenever the driver cannot estimate at all.
    if count_plan == CountPlan::Estimated && total_rows.is_none() {
        let counted = path
            .rows(&assembled.exact_count_statement, target, None)
            .await;
        if let Some(count) = counted.ok().and_then(|(rows, _, _)| {
            browsing::target_count_cell(rows.get(&0)?.first()?.first()?.as_ref()?)
        }) {
            total_rows = Some(count);
            count_plan = CountPlan::Exact;
        }
    }
    let paging = paging_info(
        &assembled.plan,
        &schema.columns,
        &rows,
        request.page,
        request.page_size,
        total_rows,
    );
    let loaded_export_order = (schema_matches_page
        && provenance == NativeRowProvenance::DriverTyped
        && request.manual_handle.is_none()
        && request.raw_where.is_none()
        && (assembled.plan.mode == PagingMode::Offset
            || (request.page == 0
                && request.after_key.is_none()
                && assembled.plan.predicate.is_none()))
        && loaded_export::complete_key_order(&schema, &assembled.plan.order))
    .then_some(assembled.plan.order);
    Ok(NativeTableRead {
        schema_matches_page: schema_matches_page && schema.table_name == request.context.table,
        schema,
        rows,
        total_rows,
        total_rows_kind: row_count_kind(count_plan, estimate_failed, total_rows),
        paging: Some(paging),
        page: request.page,
        page_size: request.page_size,
        applied_plan,
        provenance,
        loaded_export_order,
    })
}

type TableRows = Vec<Vec<Option<Value>>>;
type StatementRows = std::collections::BTreeMap<u64, TableRows>;

fn row_count_kind(
    count_plan: CountPlan,
    estimate_failed: bool,
    total_rows: Option<i64>,
) -> Option<CountStrategy> {
    match count_plan {
        // The caller reuses the total it already has: this response says
        // nothing about the count.
        CountPlan::Reuse => None,
        CountPlan::Unsupported => Some(CountStrategy::Unsupported),
        // The count was taken; if it did not come back as a number, the answer
        // is "the rows are there, the number is not".
        CountPlan::Exact => Some(CountStrategy::Exact),
        CountPlan::Estimated => match (estimate_failed, total_rows) {
            (false, Some(_)) => Some(CountStrategy::Estimated),
            _ => Some(CountStrategy::Unsupported),
        },
    }
}

#[cfg(feature = "retained-table-page")]
#[allow(clippy::too_many_arguments)]
fn table_page_result(
    columns: Vec<datazen_driver_api::ColumnSchema>,
    rows: TableRows,
    total_rows: Option<i64>,
    count_plan: CountPlan,
    estimate_failed: bool,
    plan: &PagingPlan,
    page: u32,
    page_size: u32,
) -> TableDataResult {
    let total_rows_kind = row_count_kind(count_plan, estimate_failed, total_rows);
    let paging = paging_info(plan, &columns, &rows, page, page_size, total_rows);
    TableDataResult {
        columns,
        rows,
        total_rows,
        total_rows_kind,
        page,
        page_size,
        paging: Some(paging),
    }
}

/// Show the statements a table read would send, without sending them (DB-15).
///
/// The preview assembles through the same code a real read executes
/// through — the schema round trip, the filter validation, the order and the
/// paging decision are all the real ones — so what the user is shown is the
/// statement the product actually sends, not a description of it.
pub async fn preview_table_read(
    driver: &dyn DatabaseDriver,
    request: TableReadPreviewRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
) -> Result<TableReadPreviewSql, TableReadError> {
    preview_table_read_with_order(
        driver,
        request,
        revision,
        context,
        runner,
        NativeTableDefaultOrder::Driver,
    )
    .await
}

/// Assemble the next read using the native table's default ordering policy.
/// Obtains current schema through the existing metadata path, but never runs
/// the generated data or count statements.
pub async fn preview_table_read_with_order(
    driver: &dyn DatabaseDriver,
    request: TableReadPreviewRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
) -> Result<TableReadPreviewSql, TableReadError> {
    preview_table_read_with_projection(
        driver,
        request,
        revision,
        context,
        runner,
        native_default_order,
        None,
    )
    .await
}

/// Assemble an unbounded export using the table read's filter and sort plan,
/// projecting the requested columns in display order.
pub async fn preview_table_read_with_projection(
    driver: &dyn DatabaseDriver,
    request: TableReadPreviewRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
    projection: Option<&[String]>,
) -> Result<TableReadPreviewSql, TableReadError> {
    preview_table_read_projection_impl(
        driver,
        request,
        revision,
        context,
        runner,
        native_default_order,
        projection,
        false,
    )
    .await
}

/// The verified SQL UPDATE export path needs a physical relation reference,
/// not a best-effort F7 target rewrite. Both policies share the same query
/// planner and preserve the actual filters/sorts.
pub async fn preview_table_read_for_export(
    driver: &dyn DatabaseDriver,
    request: TableReadPreviewRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
    projection: &[String],
    require_exact_relation: bool,
) -> Result<TableReadPreviewSql, TableReadError> {
    preview_table_read_projection_impl(
        driver,
        request,
        revision,
        context,
        runner,
        native_default_order,
        Some(projection),
        require_exact_relation,
    )
    .await
}

async fn preview_table_read_projection_impl(
    driver: &dyn DatabaseDriver,
    request: TableReadPreviewRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
    projection: Option<&[String]>,
    require_exact_relation: bool,
) -> Result<TableReadPreviewSql, TableReadError> {
    if require_exact_relation && !request.unbounded.unwrap_or(false) {
        return Err(TableReadError::Validation(
            "Exact export requires an unbounded selected table read.".into(),
        ));
    }
    validate_read_context(&request.context)?;
    if request.page_size == 0 || request.page_size > 10000 {
        return Err(TableReadError::Validation("Invalid table page size".into()));
    }
    // The same refusal a real read gives: a preview of a statement this
    // database would refuse is a lie, not a preview.
    validate_filters(
        driver.supported_filter_operators(),
        request.filters.as_deref().unwrap_or_default(),
    )?;
    // And the same two gates for the raw predicate (DBR-04): the preview and
    // the read must agree on what may run, statement for statement.
    let raw_where = validated_raw_where(driver, request.raw_where.as_deref())?;
    let binding = target_binding(&request.context, request.manual_handle.clone(), revision);
    let database = request
        .context
        .database
        .as_deref()
        .ok_or_else(|| TableReadError::Validation("Table database required".into()))?;
    let path = TableReadPath::new(&context, runner, &binding);
    let schema = path
        .schema(
            &request.context.table,
            database,
            request.context.schema.as_deref(),
        )
        .await?;
    if require_exact_relation && schema.table_name != request.context.table {
        return Err(TableReadError::Validation(
            "Exact SQL UPDATE table read no longer matches the selected table.".into(),
        ));
    }
    // SQLite's table-info PRAGMA returns an empty schema, not an error,
    // when a previously loaded table was renamed or removed.
    if driver.driver_type() == "sqlite" && schema.columns.is_empty() {
        return Err(TableReadError::Validation(format!(
            "SQLite table no longer exists: {}",
            request.context.table
        )));
    }
    let dialect = LegacySqlDialect::new(driver);
    let shape = ReadQueryShape {
        page: request.page,
        page_size: request.page_size,
        filters: request.filters.as_deref(),
        sorts: request.sorts.as_deref(),
        filter_logic: request.filter_logic.as_deref(),
        raw_where,
        count_strategy: request.count_strategy,
        default_order_columns: request.default_order_columns.as_deref(),
        native_default_order,
        after_key: request.after_key.as_deref(),
        require_keyset: request.require_keyset.unwrap_or(false),
        cursor_depth: request.cursor_depth.unwrap_or(0),
        // A preview never "reuses" a total: its job is to show the statements,
        // and the reuse decision is a caller's optimisation, not a statement.
        skip_count: false,
    };
    let assembled = assemble_statements(
        driver,
        &dialect,
        &schema,
        database,
        request.context.schema.as_deref(),
        &request.context.table,
        shape,
    )?;
    let unbounded_sql;
    let data_sql = if request.unbounded.unwrap_or(false) {
        let projected_columns;
        let columns = match projection {
            Some([]) => {
                return Err(TableReadError::Validation(
                    "No export columns selected".into(),
                ))
            }
            Some(names) => {
                projected_columns = names
                    .iter()
                    .map(|name| {
                        schema
                            .columns
                            .iter()
                            .find(|column| &column.name == name)
                            .cloned()
                            .ok_or_else(|| {
                                TableReadError::Validation(
                                    "A selected export column no longer exists".into(),
                                )
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                projected_columns.as_slice()
            }
            None => schema.columns.as_slice(),
        };
        unbounded_sql = if require_exact_relation {
            let relation = driver
                .exact_table_read_relation(
                    &schema.table_name,
                    SqlTarget::new(Some(database), request.context.schema.as_deref()),
                )
                .map_err(|_| {
                    TableReadError::Validation(
                        "Could not establish an exact selected table for SQL UPDATE export.".into(),
                    )
                })?;
            build_unbounded_select_sql_for_relation(
                &relation,
                columns,
                request.filters,
                &assembled.plan.order,
                &dialect,
                request.filter_logic.as_deref(),
                raw_where,
            )?
        } else {
            build_unbounded_select_sql(
                &schema.table_name,
                columns,
                request.filters,
                &assembled.plan.order,
                &dialect,
                request.filter_logic.as_deref(),
                raw_where,
            )?
        };
        unbounded_sql.as_str()
    } else {
        assembled.select.as_str()
    };
    let target = SqlTarget::new(Some(database), request.context.schema.as_deref());
    Ok(assembled.preview(driver, target, data_sql))
}

/// Estimate the row count of one table through a session-bound command run.
///
/// The estimate-only read: the driver's own estimate statement runs at the
/// binding and the number it reports is the answer. There is **no fallback** —
/// a driver that cannot estimate (or an estimate statement that fails) answers
/// `Ok(None)`, never a hidden exact `COUNT(*)`. Deciding to spend that work is
/// the caller's business (the desktop command's contract, DB-15 lineage).
///
/// The binding is minted by the host: an estimate is session-bound (the wire
/// request names `dbSessionId`), so the host resolves the session and hands
/// the binding over — the target branch of the runner port is never engaged
/// by this use case. The count cell is parsed with the same verdict the page
/// read applies to its estimated plan ([`browsing::estimated_count_cell`]):
/// a negative number is a failed lookup, zero is a legal answer.
pub async fn estimate_table_rows(
    driver: &dyn DatabaseDriver,
    binding: &TargetBinding,
    database: &str,
    schema: Option<&str>,
    table: &str,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
) -> Result<Option<i64>, TableReadError> {
    let Some(sql) = driver.count_estimate_sql(database, schema, table) else {
        // "This driver cannot estimate this table" is an answer, not a
        // failure: nothing ran, so there is no statement outcome to report.
        return Ok(None);
    };
    let (statements, _, _) = TableReadPath::new(&context, runner, binding)
        .rows(&sql, SqlTarget::default(), None)
        .await?;
    let rows = statements
        .into_values()
        .next()
        .ok_or_else(|| TableReadError::Internal("Estimate statement published no result".into()))?;
    let cell = rows
        .first()
        .and_then(|row| row.first())
        .and_then(|cell| cell.as_ref());
    Ok(cell.and_then(browsing::estimated_count_cell))
}

#[cfg(test)]
mod tests;
