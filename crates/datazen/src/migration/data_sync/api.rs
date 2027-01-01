//! Shared request helpers for Data Sync IPC, plus the write-SQL use cases
//! descended from the desktop host (host-boundary F4c-1).
//!
//! `api` 模块的写法沿用边界方案 §3：用例函数只收纯数据与已构造好的
//! 适配器/方言，不依赖 Tauri / Axum / `AppState`；宿主侧只保留租约与
//! 注册表查找（经 [`BatchSqlHost`] 端口）。错误走 `DataSyncError`，经宿主
//! 既有 `From<DataSyncError> for CommandError` 映射表转 IPC，文本逐字节
//! 不变。

use std::collections::HashMap;
use std::sync::Arc;

use datazen_driver_api::{
    DatabaseDriver, IRType, SqlDialect, SyncSourceAdapter, SyncTargetAdapter, TableSchema, Value,
};
use serde::Deserialize;

use super::job::artifact::RelationIdentity;
use super::{
    generate_table_sql_with_qualified_table_and_policy, types_eq::types_equivalent,
    ChangeOperation, ConflictPolicy, DataSyncError, IdentityInsertTarget, LargeValueMode,
    MatchingStrategy, RowChange, SqlStatement, SyncOptions, SyncSourceFilter, TableChangeSet,
    TableMapping, TableMappingStatus, TableResult,
};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncOptionsInput {
    pub insert: Option<bool>,
    pub update: Option<bool>,
    pub delete: Option<bool>,
    pub matching_strategy: Option<MatchingStrategy>,
    pub batch_size: Option<u32>,
    pub large_value_mode: Option<LargeValueMode>,
    pub conflict_policy: Option<ConflictPolicy>,
}

impl SyncOptionsInput {
    pub fn into_options(self) -> SyncOptions {
        let mut opts = SyncOptions::default();
        if let Some(v) = self.insert {
            opts.insert = v;
        }
        if let Some(v) = self.update {
            opts.update = v;
        }
        if let Some(v) = self.delete {
            opts.delete = v;
        }
        if let Some(v) = self.matching_strategy {
            opts.matching_strategy = v;
        }
        if let Some(v) = self.batch_size {
            opts.batch_size = v;
        }
        if let Some(v) = self.large_value_mode {
            opts.large_value_mode = v;
        }
        if let Some(v) = self.conflict_policy {
            opts.conflict_policy = v;
        }
        opts
    }
}

pub fn resolve_options(input: Option<SyncOptionsInput>) -> SyncOptions {
    input.unwrap_or_default().into_options()
}

/// Normalize selected databases for self-sync checks (UI selection wins over config default).
pub fn resolve_db_name(selected: Option<&str>, config_default: Option<&str>) -> String {
    selected
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(config_default.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string()
}

pub fn is_self_sync(
    source_db_session_id: &str,
    target_db_session_id: &str,
    source_database: &str,
    target_database: &str,
    source_schema: Option<&str>,
    target_schema: Option<&str>,
) -> bool {
    if source_db_session_id != target_db_session_id {
        return false;
    }
    if source_database != target_database {
        return false;
    }
    normalize_schema(source_schema) == normalize_schema(target_schema)
}

fn normalize_schema(schema: Option<&str>) -> Option<&str> {
    schema.map(str::trim).filter(|s| !s.is_empty())
}

/// Keep only tables whose `TableInfo.schema` matches (case-sensitive, PostgreSQL).
pub fn filter_tables_by_schema(
    tables: Vec<datazen_driver_api::TableInfo>,
    schema: Option<&str>,
) -> Vec<datazen_driver_api::TableInfo> {
    match normalize_schema(schema) {
        Some(s) => tables
            .into_iter()
            .filter(|t| t.schema.as_deref() == Some(s))
            .collect(),
        None => tables,
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct GenerateSqlRequest {
    pub source_db_session_id: String,
    pub target_db_session_id: String,
    pub tables: Vec<TableResult>,
    pub options: SyncOptionsInput,
    pub source_database: Option<String>,
    pub target_database: Option<String>,
    pub source_schema: Option<String>,
    pub target_schema: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableMappingInput {
    pub source_table: String,
    pub target_table: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl From<TableMappingInput> for TableMapping {
    fn from(value: TableMappingInput) -> Self {
        TableMapping {
            source_table: value.source_table,
            target_table: value.target_table,
            enabled: value.enabled,
            matching_columns: Vec::new(),
            source_filter: None,
        }
    }
}

/// Everything one data sync comparison needs: the two sessions, the scope
/// and the selection.
///
/// The desktop window and the workflow migration step ask for the same
/// comparison, so the shape of the ask belongs to the feature: one contract
/// for the desktop host and a web host alike.
#[derive(Debug, Clone)]
pub struct SyncComparisonRequest {
    pub source_db_session_id: String,
    pub target_db_session_id: String,
    /// The source tables to compare.
    pub tables: Vec<String>,
    /// Client-chosen job id; the host mints one when it is empty.
    pub job_id: Option<String>,
    pub source_database: Option<String>,
    pub target_database: Option<String>,
    pub source_schema: Option<String>,
    pub target_schema: Option<String>,
    pub options: SyncOptions,
    /// The table mapping (source/target pairs) behind the comparison.
    pub mappings: Vec<TableMapping>,
    /// Per-source-table filters.
    pub source_filters: std::collections::HashMap<String, SyncSourceFilter>,
}

// ---------------------------------------------------------------------------
// Write-SQL assembly (host-boundary F4c-1)
// ---------------------------------------------------------------------------

/// Borrowed inputs for one table's write-SQL assembly.
///
/// Both callers — the reviewed-batch apply path and the SQL-preview command —
/// gather these from their own state; the assembly itself never sees a host.
pub struct WriteSqlContext<'a> {
    /// Canonical Data Sync family of the target (`mysql` / `postgresql` / …).
    pub family: &'a str,
    pub database: &'a str,
    pub schema: Option<&'a str>,
    /// The target's live table schema (compare-time cache or live read).
    pub schema_obj: &'a TableSchema,
    /// Source-side adapter: renders preview literal IR types.
    pub preview_source: &'a dyn SyncSourceAdapter,
    /// Target-side adapter: qualifies, quotes and renders literals.
    pub preview_target: &'a dyn SyncTargetAdapter,
    /// Placeholder rules for the live target driver.
    pub dialect: &'a dyn SqlDialect,
    /// Whether the live driver needs a session toggle for IDENTITY_INSERT.
    pub identity_insert_requires_session_toggle: bool,
}

/// Owned per-relation write-SQL inputs, gathered by the host that owns the
/// leases and the adapter registry.
pub struct BatchSqlContext {
    pub family: String,
    pub database: String,
    pub schema: Option<String>,
    pub schema_obj: TableSchema,
    /// Canonical projection cached at compare time (`mapped_table_schemas`).
    pub columns: Vec<String>,
    pub column_types: HashMap<String, String>,
    pub pk_columns: Vec<String>,
    pub preview_source: Arc<dyn SyncSourceAdapter>,
    pub preview_target: Arc<dyn SyncTargetAdapter>,
    /// The live target driver: placeholder syntax and identity-insert toggles
    /// are read from the connection that will run the statements, never from
    /// a cached one.
    pub target_driver: Arc<dyn DatabaseDriver>,
}

/// F4c-1 port: resolve one target relation's cached compare-time metadata,
/// its live adapters and the live target driver.
///
/// 实现方持有租约与注册表（桌面 = `HostDataSync`）；端口不做业务判断，
/// 失败一律 `DataSyncError`。调用顺序上它位于复核门禁**之后**：空批次与
/// 未复核行在触碰任何宿主状态前就被拒绝，与下沉前的宿主实现一致。
pub trait BatchSqlHost: Send + Sync {
    fn write_sql_context(&self, target_table: &str) -> Result<BatchSqlContext, DataSyncError>;
}

/// SQL generation for one reviewed batch.
///
/// The caller hands over the rows it is about to write and receives the
/// statements for the live target dialect. Nothing here re-reads schemas or
/// re-derives a projection: those were cached by `mapped_table_schemas` during
/// the compare Job, and §5.1 forbids executing anything that was not in the
/// reviewed selection.
pub fn generate_reviewed_batch_sql(
    host: &dyn BatchSqlHost,
    relation: &RelationIdentity,
    source_table: &str,
    target_table: &str,
    changes: Vec<RowChange>,
    options: &SyncOptions,
) -> Result<Vec<SqlStatement>, DataSyncError> {
    options.validate()?;
    if relation.table != target_table {
        return Err(DataSyncError::validation(format!(
            "batch relation {} does not match target table {target_table}",
            relation.table
        )));
    }
    // The handler only ever sends reviewed, selected rows. Anything else would
    // silently shrink the batch below the committed range, so it is rejected
    // rather than dropped.
    if let Some(change) = changes
        .iter()
        .find(|change| !change.selected || change.operation == ChangeOperation::Unchanged)
    {
        return Err(DataSyncError::validation(format!(
            "batch for {} carries an unreviewed {} row; compare again",
            target_table,
            match change.operation {
                ChangeOperation::Insert => "insert",
                ChangeOperation::Update => "update",
                ChangeOperation::Delete => "delete",
                ChangeOperation::Unchanged => "unchanged",
            }
        )));
    }
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let ctx = host.write_sql_context(target_table)?;
    let dialect = datazen_driver_api::LegacySqlDialect::new(ctx.target_driver.as_ref());
    let borrowed = WriteSqlContext {
        family: &ctx.family,
        database: &ctx.database,
        schema: ctx.schema.as_deref(),
        schema_obj: &ctx.schema_obj,
        preview_source: ctx.preview_source.as_ref(),
        preview_target: ctx.preview_target.as_ref(),
        dialect: &dialect,
        identity_insert_requires_session_toggle: ctx
            .target_driver
            .explicit_identity_insert_requires_session_toggle(),
    };
    // The canonical projection cached at compare time, in column order.
    let cached_types = ctx
        .columns
        .iter()
        .map(|column| ctx.column_types.get(column).cloned().unwrap_or_default())
        .collect::<Vec<_>>();
    let change_set = TableChangeSet {
        source_table: source_table.to_string(),
        target_table: target_table.to_string(),
        changes,
    };
    generate_write_sql_for_table(
        &borrowed,
        &change_set,
        &ctx.columns,
        &cached_types,
        &ctx.pk_columns,
        options.conflict_policy,
    )
}

/// Assemble the DML for one table: sqlserver preflight, projection
/// re-validation, preview literals, qualification, identity-insert stamping.
///
/// The reviewed-batch path and the SQL-preview command share this core; they
/// differ only in where the schema and projection came from, never in how the
/// statements are built.
pub fn generate_write_sql_for_table(
    ctx: &WriteSqlContext<'_>,
    change_set: &TableChangeSet,
    columns: &[String],
    cached_types: &[String],
    primary_keys: &[String],
    conflict_policy: ConflictPolicy,
) -> Result<Vec<SqlStatement>, DataSyncError> {
    if ctx.family == "sqlserver" {
        sqlserver_write_preflight(
            ctx.schema_obj,
            change_set,
            conflict_policy,
            ctx.preview_target.supports_explicit_identity_values(),
        )?;
        if ctx.preview_target.supports_explicit_identity_values() {
            validate_projected_identity_values(ctx.schema_obj, columns, change_set)?;
        }
    }
    let column_types = resolve_projection_types(
        columns,
        cached_types,
        primary_keys,
        ctx.schema_obj,
        ctx.family,
    )?;
    let preview_types = ctx
        .schema_obj
        .columns
        .iter()
        .map(|column| {
            let ir = ctx
                .preview_source
                .column_to_ir(column, Some(&column.data_type));
            (column.name.clone(), ir.ir_type)
        })
        .collect::<HashMap<String, IRType>>();
    let preview_literal = |column: &str, value: &Option<Value>, _data_type: Option<&str>| {
        let ir_type = preview_types.get(column).ok_or_else(|| {
            DataSyncError::validation(format!(
                "target preview metadata for column '{column}' is missing; compare again"
            ))
        })?;
        Ok(ctx.preview_target.format_literal(value, ir_type))
    };
    let qualified_table =
        ctx.preview_target
            .qualify_relation(ctx.database, ctx.schema, &change_set.target_table);
    let statements = generate_table_sql_with_qualified_table_and_policy(
        change_set,
        &qualified_table,
        primary_keys,
        columns,
        &column_types,
        |name| ctx.preview_target.quote_ident(name),
        |index, data_type| {
            ctx.dialect
                .parameter_placeholder(index, data_type)
                .map_err(|error| DataSyncError::validation(error.to_string()))
        },
        conflict_policy,
        preview_literal,
    )?;
    let has_insert = change_set
        .changes
        .iter()
        .any(|change| change.operation == ChangeOperation::Insert);
    let identity_insert_target = if has_insert {
        identity_insert_target_for_projection(
            ctx.family,
            ctx.schema_obj,
            columns,
            ctx.database,
            ctx.schema,
            &change_set.target_table,
            ctx.preview_target.supports_explicit_identity_values(),
            ctx.identity_insert_requires_session_toggle,
        )
    } else {
        None
    };
    Ok(statements
        .into_iter()
        .map(|mut statement| {
            if statement.operation == ChangeOperation::Insert {
                statement.identity_insert = identity_insert_target.clone();
            }
            statement
        })
        .collect())
}

/// Re-validate the compare-time projection against the target schema; what
/// turns a stale plan into a "compare again" rejection instead of a wrong
/// write.
fn resolve_projection_types(
    columns: &[String],
    cached_types: &[String],
    primary_keys: &[String],
    schema: &TableSchema,
    family: &str,
) -> Result<Vec<String>, DataSyncError> {
    let unique: std::collections::HashSet<_> = columns.iter().collect();
    if columns.is_empty()
        || unique.len() != columns.len()
        || columns.len() != schema.columns.len()
        || cached_types.len() != columns.len()
        || primary_keys != schema.effective_primary_keys()
    {
        return Err(DataSyncError::validation(
            "comparison projection is stale or missing; compare again",
        ));
    }
    columns
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let column = schema
                .columns
                .iter()
                .find(|c| &c.name == name)
                .ok_or_else(|| {
                    DataSyncError::validation(format!(
                        "target column {name} changed; compare again"
                    ))
                })?;
            if !types_equivalent(family, &cached_types[index], &column.data_type) {
                return Err(DataSyncError::validation(format!(
                    "target type for {name} changed; compare again"
                )));
            }
            Ok(column.data_type.clone())
        })
        .collect()
}

fn sqlserver_write_preflight(
    schema: &TableSchema,
    changes: &TableChangeSet,
    conflict_policy: ConflictPolicy,
    target_supports_explicit_identity: bool,
) -> Result<(), DataSyncError> {
    let has_insert = changes
        .changes
        .iter()
        .any(|change| change.operation == ChangeOperation::Insert);
    if has_insert && !target_supports_explicit_identity {
        if let Some(column) = schema
            .columns
            .iter()
            .find(|column| column.is_auto_increment)
        {
            return Err(DataSyncError::validation(format!(
                "SQL Server Data Sync cannot insert selected rows into identity column '{}' because scoped IDENTITY_INSERT support is unavailable",
                column.name
            )));
        }
    }

    let needs_optimistic_condition = conflict_policy != ConflictPolicy::Force
        && changes.changes.iter().any(|change| {
            matches!(
                change.operation,
                ChangeOperation::Update | ChangeOperation::Delete
            )
        });
    if needs_optimistic_condition {
        let primary_keys = schema.effective_primary_keys();
        for column in &schema.columns {
            if primary_keys.iter().any(|key| key == &column.name) {
                continue;
            }
            let base_type = column
                .data_type
                .trim()
                .split(['(', ' ', ','])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if matches!(
                base_type.as_str(),
                "char" | "nchar" | "varchar" | "nvarchar" | "text" | "ntext"
            ) {
                return Err(DataSyncError::validation(format!(
                    "SQL Server optimistic write conditions cannot verify column '{}' exactly because collation and trailing-space comparison semantics are unavailable; choose an explicit conflict policy that does not compare the prior row or use a table without this column type",
                    column.name
                )));
            }
            if matches!(
                base_type.as_str(),
                "xml" | "image" | "geography" | "geometry" | "hierarchyid" | "sql_variant"
            ) {
                return Err(DataSyncError::validation(format!(
                    "SQL Server optimistic write conditions do not support equality for column '{}' of type '{}'; refusing to generate UPDATE/DELETE SQL",
                    column.name, column.data_type
                )));
            }
        }
    }
    Ok(())
}

fn identity_insert_target_for_projection(
    family: &str,
    schema: &TableSchema,
    projection_columns: &[String],
    database: &str,
    target_schema: Option<&str>,
    table: &str,
    supports_explicit_values: bool,
    requires_session_toggle: bool,
) -> Option<IdentityInsertTarget> {
    if !family.eq_ignore_ascii_case("sqlserver")
        || !supports_explicit_values
        || !requires_session_toggle
    {
        return None;
    }
    let has_projected_identity = schema.columns.iter().any(|column| {
        column.is_auto_increment && projection_columns.iter().any(|name| name == &column.name)
    });
    has_projected_identity.then(|| IdentityInsertTarget {
        database: database.to_string(),
        schema: target_schema.map(str::to_string),
        table: table.to_string(),
    })
}

fn validate_projected_identity_values(
    schema: &TableSchema,
    projection_columns: &[String],
    changes: &TableChangeSet,
) -> Result<(), DataSyncError> {
    let identities = schema
        .columns
        .iter()
        .filter(|column| {
            column.is_auto_increment && projection_columns.iter().any(|name| name == &column.name)
        })
        .filter_map(|column| {
            projection_columns
                .iter()
                .position(|name| name == &column.name)
                .map(|index| (column.name.as_str(), index))
        })
        .collect::<Vec<_>>();
    for (column, index) in identities {
        for change in changes
            .changes
            .iter()
            .filter(|change| change.operation == ChangeOperation::Insert)
        {
            let value = change
                .source_row
                .as_ref()
                .and_then(|row| row.get(index))
                .and_then(Option::as_ref);
            if value.is_none() || matches!(value, Some(Value::Null)) {
                return Err(DataSyncError::validation(format!(
                    "SQL Server Data Sync cannot safely insert selected rows because identity column '{column}' has a missing or NULL source value"
                )));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- 行数估计

/// Count rows in a relation on a live connection (host-boundary F4c 残余收口，
/// 自桌面 `commands/sync/compare.rs` 下沉)。
///
/// 限定名经 `qualify_relation_sql` 装配（mysql 反引号，其余双引号）；计数
/// 载体放宽到非负整数 / 有限浮点 / 可解析数字字符串，读不出时回退 0——
/// 与桌面内联实现逐字节同语义。驱动错误原样透传（宿主 `cmd_err` 侧的
/// IPC 映射不变）。
pub async fn count_table_rows(
    driver: &dyn DatabaseDriver,
    handle: &datazen_driver_api::ConnectionHandle,
    family: &str,
    database: Option<&str>,
    schema: Option<&str>,
    table: &str,
) -> Result<u64, datazen_driver_api::DriverError> {
    let quote = if family == "mysql" { '`' } else { '"' };
    let qualified = datazen_driver_api::sql_identifiers::qualify_relation_sql(
        family, database, schema, table, quote,
    );
    let sql = format!("SELECT COUNT(*) FROM {qualified}");
    let res = driver
        .query_at(
            handle,
            &sql,
            datazen_driver_api::SqlTarget::new(database, schema),
        )
        .await?;
    if let Some(row) = res.rows.first() {
        if let Some(Some(value)) = row.first() {
            if let Some(count) = count_value_as_u64(value) {
                return Ok(count);
            }
        }
    }
    Ok(0)
}

/// 计数载体的宽容解析：非负整数、有限非负浮点、可解析数字字符串。
fn count_value_as_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Integer(n) if *n >= 0 => Some(*n as u64),
        Value::Float(f) if *f >= 0.0 && f.is_finite() => Some(*f as u64),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

// --------------------------------------------- 检视/预检装配（B2 sync 域刀下沉）

/// Refuse an apply whose side no longer sits on the planned database.
///
/// B2 sync 域刀自桌面 `commands/sync/exec.rs` 下沉（原
/// `validate_active_database`，`pub(super)`）：活动库必须能与比较时冻结的
/// 库**确认一致**（空/空白视作无法确认），错误文案逐字节不变，经宿主
/// `From<DataSyncError>` 映射仍落 `CommandError::Validation`。
pub fn validate_active_database(
    active_database: Option<&str>,
    planned_database: &str,
    side: &str,
) -> Result<(), DataSyncError> {
    let active = active_database
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let planned = planned_database.trim();
    if planned.is_empty() || active != Some(planned) {
        return Err(DataSyncError::validation(format!(
            "{side} session active database changed or cannot be confirmed; return to comparison"
        )));
    }
    Ok(())
}

/// Attach the inspect gates' final metadata to the classified rows.
///
/// B2 sync 域刀自桌面 `commands/sync/inspect.rs` 下沉：`classify_tables` 之后的
/// 两步收尾——①把 SQL Server 结构预检失败原因补到 `Incompatible` 行（只允许
/// 出现固定文案，不回显驱动诊断），②给 `Matched` 行补上源表投影
/// （列名/列型/主键）与结构化 `source_filter`。两步都是纯数据投影，Web 宿主
/// 复用同一份。
pub fn finalize_inspect_results(
    results: Vec<TableResult>,
    mappings: &[TableMapping],
    source_schemas: &HashMap<String, TableSchema>,
    source_schema_errors: &HashMap<String, String>,
    target_schema_errors: &HashMap<String, String>,
) -> Vec<TableResult> {
    let mut results = results;
    for result in &mut results {
        if result.status == TableMappingStatus::Incompatible {
            let source_error = source_schema_errors.get(&result.source_table);
            let target_error = target_schema_errors.get(&result.target_table);
            match (source_error, target_error) {
                (Some(source), Some(target)) => {
                    result.incompatible_reason = Some(format!(
                        "SQL Server schema preflight failed; source: {source}; target: {target}"
                    ));
                }
                (Some(error), None) => {
                    result.incompatible_reason = Some(format!(
                        "SQL Server source schema preflight failed: {error}"
                    ));
                }
                (None, Some(error)) => {
                    result.incompatible_reason = Some(format!(
                        "SQL Server target schema preflight failed: {error}"
                    ));
                }
                (None, None) => {}
            }
        }
        if result.status != TableMappingStatus::Matched {
            continue;
        }
        if let Some(schema) = source_schemas.get(&result.source_table) {
            result.columns = schema
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect();
            result.column_types = schema
                .columns
                .iter()
                .map(|column| column.data_type.clone())
                .collect();
            result.primary_keys = schema.effective_primary_keys();
        }
        result.source_filter = mappings
            .iter()
            .find(|mapping| mapping.source_table == result.source_table)
            .and_then(|mapping| mapping.source_filter.clone());
    }
    results
}

/// The stale-table report of the revalidate command (`ok` / `staleTables`).
///
/// B2 sync 域刀自桌面 `commands/sync/apply.rs` 下沉（原
/// `revalidate_data_sync_impl` 的投影段）：空选集视作「全表复核」，非
/// `Matched` 行进入 `staleTables`（`sourceTable`/`targetTable`/`status`/
/// `reason`）。载荷键是 IPC 契约，Web 宿主复用同一份。
pub fn revalidation_report(tables: Vec<String>, inspected: Vec<TableResult>) -> serde_json::Value {
    let wanted: std::collections::HashSet<String> = tables.into_iter().collect();
    let mut stale = Vec::new();
    for row in inspected {
        if !wanted.is_empty()
            && !wanted.contains(&row.source_table)
            && !wanted.contains(&row.target_table)
        {
            continue;
        }
        if row.status != TableMappingStatus::Matched {
            stale.push(serde_json::json!({
                "sourceTable": row.source_table,
                "targetTable": row.target_table,
                "status": row.status,
                "reason": row.incompatible_reason,
            }));
        }
    }
    serde_json::json!({
        "ok": stale.is_empty(),
        "staleTables": stale,
    })
}

/// The serialized SQL-preview IPC response is one JSON array, so it is rejected
/// as soon as its size would exceed the documented cap.
///
/// B2 sync 域刀自桌面 `commands/sync/exec.rs` 下沉：执行路径消费逐页生成的
/// 语句、从不累积这个预览向量；这里只钉「数组括号 + 逐语句字节数 + 分隔
/// 逗号」的保守估算与 16 MiB 上限，超限文案逐字节不变。
pub const SQL_PREVIEW_IPC_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Accumulate one preview statement under the [`SQL_PREVIEW_IPC_MAX_BYTES`]
/// budget; `response_bytes` carries the running serialized-array size.
pub fn append_bounded_preview_statement(
    statements: &mut Vec<SqlStatement>,
    response_bytes: &mut usize,
    statement: SqlStatement,
) -> Result<(), DataSyncError> {
    let statement_bytes = serde_json::to_vec(&statement)
        .map_err(|error| DataSyncError::validation(error.to_string()))?
        .len();
    let separator_bytes = usize::from(!statements.is_empty());
    let next_size = response_bytes
        .saturating_add(separator_bytes)
        .saturating_add(statement_bytes);
    if next_size > SQL_PREVIEW_IPC_MAX_BYTES {
        return Err(DataSyncError::validation(format!(
            "Data Sync SQL preview exceeds the {} MiB IPC limit; select fewer rows or operations",
            SQL_PREVIEW_IPC_MAX_BYTES / (1024 * 1024)
        )));
    }
    *response_bytes = next_size;
    statements.push(statement);
    Ok(())
}

#[cfg(test)]
mod write_sql_tests;

#[cfg(test)]
mod count_tests;
