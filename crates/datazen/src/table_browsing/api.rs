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

use datazen_driver_api::keyset::{CursorValue, KeysetUnavailableReason};
use datazen_driver_api::sql_target::SqlTarget;
use datazen_driver_api::{
    ConnectionHandle, CountStrategy, DatabaseDriver, DriverError, LegacySqlDialect, SqlDialect,
    TableDataResult, TableSchema, Value,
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
use super::executor::table_read_sql::{build_paged_select_sql, build_unbounded_select_sql};
use super::executor::{
    keyset_refusal, paging_info, resolve_paging, FilterCondition, PagingPlan, QueryExecutor,
    SortCondition,
};
use super::paging::{keyset_decision, resolve_order_spec_multi, KeysetDecision, KeysetSeek};

#[cfg(feature = "retained-table-page")]
mod sqlite_retained_main;
#[cfg(feature = "retained-table-page")]
pub use sqlite_retained_main::{
    can_read_retained_page, read_retained_page, RetainedTablePage, RetainedTablePlan,
    RetainedTableReader, RetainedTableRows,
};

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

/// The answer of a DB-15 preview: the statements a read would send.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableReadPreviewSql {
    /// The statement that reads the rows.
    ///
    /// Paged by default; the whole filtered table when the request asked for
    /// `unbounded`.
    pub data_sql: String,
    /// The statement that counts the rows, when one runs with the read.
    ///
    /// `None` when no count runs (the strategy is unsupported, or the caller
    /// of a real read would reuse a total it already holds — a preview never
    /// says "reuse": it shows the count statement the database would answer).
    pub count_sql: Option<String>,
    /// The exact `COUNT(*)` of the filtered table, always present.
    ///
    /// A preview that asked for an estimate still shows this: the estimate is
    /// what would run, the count is what the estimate falls back to.
    pub exact_count_sql: String,
    /// How the count would be read: `exact`, `estimated` or `unsupported`.
    pub count_kind: CountStrategy,
}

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
    let select = build_paged_select_sql(
        &schema.table_name,
        &schema.columns,
        shape.filters.map(<[FilterCondition]>::to_vec),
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
    let exact_count_statement = QueryExecutor::build_count_sql(
        &schema.table_name,
        &schema.columns,
        &shape.filters.map(<[FilterCondition]>::to_vec),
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

/// Fetch the typed schema a read (or a preview) assembles against.
///
/// One round trip; the statement assembly is local. Shared by the page read
/// and the DB-15 preview so the two cannot build against different schemas.
async fn fetch_table_schema(
    context: &RequestContext,
    runner: &dyn TargetCommandRunner,
    binding: &TargetBinding,
    table: &str,
    database: &str,
    schema: Option<&str>,
) -> Result<TableSchema, TableReadError> {
    if let Some((driver, _, handle)) = inline_table_read(runner, binding) {
        return driver
            .get_table_schema(
                handle, table, database, SqlTarget::new(None, schema).schema(),
            )
            .await
            .map_err(inline_table_error);
    }
    let outputs = runner
        .run(
            context,
            binding,
            "get_table_schema",
            // A table selected from the catalog already has its namespace. A
            // dot in its name is not a qualified identifier separator.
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

fn inline_table_read<'a>(
    runner: &'a dyn TargetCommandRunner,
    binding: &TargetBinding,
) -> Option<(
    &'a dyn DatabaseDriver,
    &'a dyn datazen_driver_api::browsing::InlineTableQuery,
    &'a ConnectionHandle,
)> {
    if binding.manual_handle.is_some() {
        return None;
    }
    let (driver, handle) = runner.inline_table_session()?;
    Some((driver, driver.inline_table_query()?, handle))
}

fn inline_table_error(error: DriverError) -> TableReadError {
    ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string()).into()
}

/// Consume typed rows directly from the same driver handle as the schema.
/// For runtime/legacy runners only, use the existing command artifact shape.
async fn query_table_rows(
    context: &RequestContext,
    runner: &dyn TargetCommandRunner,
    binding: &TargetBinding,
    sql: &str,
    target: SqlTarget<'_>,
) -> Result<(StatementRows, NativeRowProvenance), TableReadError> {
    if let Some((_, query, handle)) = inline_table_read(runner, binding) {
        return query
            .query_table_at(handle, sql, target)
            .await
            .map(|result| {
                let rows = result
                    .results
                    .into_iter()
                    .enumerate()
                    .map(|(index, statement)| (index as u64, statement.rows))
                    .collect();
                (rows, NativeRowProvenance::DriverTyped)
            })
            .map_err(inline_table_error);
    }
    let mut input = json!({ "sql": sql });
    inject_sql_target_fields(&mut input, target.database(), target.schema());
    let rows = statement_row_sets(runner.run(context, binding, "query", input).await?)?;
    // Untagged arrays may have decoded as Bytes, but that does not prove
    // their original database type.
    Ok((rows, NativeRowProvenance::Unconfirmed))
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
        request,
        revision,
        context,
        runner,
        native_default_order,
        false,
    )
    .await
    .map(|(result, _, _)| result)
}

/// Optionally retain the plan assembled for this very native page read.
/// Opening a UI preview subsequently performs no metadata or query work.
pub async fn read_native_table_page_with_plan(
    driver: &dyn DatabaseDriver,
    request: TableReadRequest,
    revision: Counter,
    context: RequestContext,
    runner: &dyn TargetCommandRunner,
    native_default_order: NativeTableDefaultOrder,
    retain_plan: bool,
) -> Result<
    (
        TableDataResult,
        Option<TableReadPreviewSql>,
        NativeRowProvenance,
    ),
    TableReadError,
> {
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
    let schema = fetch_table_schema(
        &context,
        runner,
        &binding,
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
        ReadQueryShape::for_page(&request, native_default_order, raw_where),
    )?;
    // Every statement qualifies its bare relation against the same target (F7).
    let target = SqlTarget::new(Some(database), request.context.schema.as_deref());
    let applied_plan = retain_plan.then(|| {
        let qualify = |sql: &str| driver.qualified_sql(sql, target);
        TableReadPreviewSql {
            data_sql: qualify(&assembled.select),
            count_sql: assembled.count_statement.as_deref().map(qualify),
            exact_count_sql: qualify(&assembled.exact_count_statement),
            count_kind: match assembled.count_plan {
                CountPlan::Reuse | CountPlan::Unsupported => CountStrategy::Unsupported,
                CountPlan::Exact => CountStrategy::Exact,
                CountPlan::Estimated => CountStrategy::Estimated,
            },
        }
    });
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
    let executed = query_table_rows(&context, runner, &binding, &sql, target).await;
    let (statements, provenance) = match executed {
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
            query_table_rows(&context, runner, &binding, &select, target).await?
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
        let counted = query_table_rows(
            &context,
            runner,
            &binding,
            &assembled.exact_count_statement,
            target,
        )
        .await;
        if let Some(count) = counted.ok().and_then(|(rows, _)| {
            browsing::target_count_cell(rows.get(&0)?.first()?.first()?.as_ref()?)
        }) {
            total_rows = Some(count);
            count_plan = CountPlan::Exact;
        }
    }
    Ok((
        table_page_result(
            schema.columns,
            rows,
            total_rows,
            count_plan,
            estimate_failed,
            &assembled.plan,
            request.page,
            request.page_size,
        ),
        applied_plan,
        provenance,
    ))
}

type TableRows = Vec<Vec<Option<Value>>>;
type StatementRows = std::collections::BTreeMap<u64, TableRows>;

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
    let total_rows_kind = match count_plan {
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
    };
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
    let schema = fetch_table_schema(
        &context,
        runner,
        &binding,
        &request.context.table,
        database,
        request.context.schema.as_deref(),
    )
    .await?;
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
        build_unbounded_select_sql(
            &schema.table_name,
            columns,
            request.filters,
            &assembled.plan.order,
            &dialect,
            request.filter_logic.as_deref(),
            raw_where,
        )?
    } else {
        assembled.select
    };
    let count_kind = match assembled.count_plan {
        CountPlan::Reuse | CountPlan::Unsupported => CountStrategy::Unsupported,
        CountPlan::Exact => CountStrategy::Exact,
        CountPlan::Estimated => CountStrategy::Estimated,
    };
    Ok(TableReadPreviewSql {
        data_sql,
        count_sql: assembled.count_statement,
        exact_count_sql: assembled.exact_count_statement,
        count_kind,
    })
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
    let (statements, _) =
        query_table_rows(&context, runner, binding, &sql, SqlTarget::default()).await?;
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
mod tests {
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
        let source = code_only(include_str!("api.rs"));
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
}
