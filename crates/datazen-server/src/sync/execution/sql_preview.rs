//! Read-only SQL preview: consume bounded pages from the reviewed comparison
//! and render through the shared Data Sync API; this module never submits jobs.

use super::{
    endpoint_unavailable, scope_of, validate_requested_options, SyncExecution, SyncExecutionError,
};
use datazen::migration::data_sync::comparison_store::{ComparisonStorage, ComparisonTableMetadata};
use datazen::migration::data_sync::plan_store::{
    self as plans, SelectionMatcher, SyncRunSelection,
};
use datazen::migration::data_sync::{
    api, require_data_sync_family, ChangeSet, ComparisonResult, SqlStatement, SyncOptions,
    TableResult,
};
use datazen::services::schema_scope::metadata_schema;
use datazen::shared::context::RequestContext;

impl SyncExecution {
    /// `generateDataSyncSql`：已复核 ChangeSet 的 DML 预览（行级分页源 +
    /// IPC 上限；执行路径用同一分页源、从不累积这个预览向量）。桌面
    /// `generate_data_sync_sql_for_plan` 同链。
    pub async fn generate_sql(
        &self,
        ctx: &RequestContext,
        plan_id: &str,
        selection: SyncRunSelection,
        options: SyncOptions,
    ) -> Result<Vec<SqlStatement>, SyncExecutionError> {
        let scope = scope_of(ctx);
        let plan = self
            .plans
            .peek(&scope, plan_id)
            .map_err(SyncExecutionError::Validation)?;
        if selection.revision != plan.selection_revision {
            return Err(SyncExecutionError::Validation(
                "selection revision is stale; return to comparison".into(),
            ));
        }
        validate_requested_options(&plan, &options)?;
        let matcher = plans::validate_selection_streaming(&plan.comparison, &selection, &options)
            .map_err(SyncExecutionError::Validation)?;
        self.validate_plan_context(ctx, &plan).await?;
        let mut source = ComparisonPageSource {
            execution: self,
            ctx,
            target_db_session_id: plan.target_db_session_id.clone(),
            comparison: plan.comparison.clone(),
            matcher,
            options: options.clone(),
            target_database: plan.target_database.clone(),
            target_schema: plan.target_schema.clone(),
            summaries: plan
                .comparison
                .summaries()
                .map_err(SyncExecutionError::Validation)?,
            table_index: 0,
            row_offset: 0,
        };
        let mut statements = Vec::new();
        let mut response_bytes = 2usize; // JSON array brackets
        while let Some(batch) = source.next_sql_batch().await? {
            for statement in batch {
                api::append_bounded_preview_statement(
                    &mut statements,
                    &mut response_bytes,
                    statement,
                )
                .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
            }
        }
        Ok(statements)
    }

    /// 表级 SQL 装配（桌面 `generate_data_sync_sql_for_tables`：会话/适配器
    /// 解析、逐表读 schema、投影查找；装配本身在共享层
    /// `api::generate_write_sql_for_table`，与复核批次共用）。
    #[allow(clippy::too_many_arguments)]
    async fn generate_table_sql(
        &self,
        ctx: &RequestContext,
        target_db_session_id: &str,
        tables: Vec<TableResult>,
        options: SyncOptions,
        target_database: Option<String>,
        target_schema: Option<String>,
    ) -> Result<Vec<SqlStatement>, SyncExecutionError> {
        options
            .validate()
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
        let comparison = ComparisonResult::new(tables);
        let set = ChangeSet::from_comparison("server-preview", &comparison, &options);
        set.validate_executable()
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;

        let target = self
            .endpoints
            .resolve(
                ctx,
                target_db_session_id,
                datazen::execution::application::LivePurpose::Inspection,
            )
            .await
            .map_err(endpoint_unavailable)?;
        let tgt_config = target.config.clone();
        let family = require_data_sync_family(&tgt_config.database_type, &tgt_config.database_type)
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
        let tgt_driver = target.driver.clone();
        // 占位符规则来自 SqlDialect 契约，旧驱动 API 逐条转发。
        let dialect = datazen_driver_api::LegacySqlDialect::new(tgt_driver.as_ref());
        let target_database_name =
            api::resolve_db_name(target_database.as_deref(), tgt_config.database.as_deref());
        let target_schema = metadata_schema(
            tgt_driver.as_ref(),
            target_schema.as_deref(),
            None,
            tgt_config.schema.as_deref(),
        );
        self.adapters
            .ensure_type(&tgt_config.database_type)
            .map_err(SyncExecutionError::Validation)?;
        let preview_source = self
            .adapters
            .get_source(&tgt_config.database_type)
            .ok_or_else(|| {
                SyncExecutionError::Validation(
                    "target driver has no SQL preview type adapter".into(),
                )
            })?;
        let preview_target = self
            .adapters
            .get_target(&tgt_config.database_type)
            .ok_or_else(|| {
                SyncExecutionError::Validation(
                    "target driver has no SQL preview literal renderer".into(),
                )
            })?;

        let mut statements = Vec::new();
        for table in &set.tables {
            let schema = tgt_driver
                .get_table_schema(
                    &target.handle,
                    &table.target_table,
                    &target_database_name,
                    target_schema.as_deref(),
                )
                .await
                .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
            let projection = comparison
                .tables
                .iter()
                .find(|t| {
                    t.source_table == table.source_table && t.target_table == table.target_table
                })
                .ok_or_else(|| {
                    SyncExecutionError::Validation(
                        "comparison projection missing; compare again".into(),
                    )
                })?;
            let ctx = api::WriteSqlContext {
                family: &family,
                database: &target_database_name,
                schema: target_schema.as_deref(),
                schema_obj: &schema,
                preview_source: preview_source.as_ref(),
                preview_target: preview_target.as_ref(),
                dialect: &dialect,
                identity_insert_requires_session_toggle: tgt_driver
                    .explicit_identity_insert_requires_session_toggle(),
            };
            // sqlserver 预检、投影复验、preview 字面量、限定名与 identity 盖章
            // 全部在 modules 的同一份装配里（F4c-1），与复核批次路径共用。
            let stmts = api::generate_write_sql_for_table(
                &ctx,
                table,
                &projection.columns,
                &projection.column_types,
                &projection.primary_keys,
                options.conflict_policy,
            )
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
            statements.extend(stmts);
        }
        Ok(statements)
    }
}

/// SQL 预览的分页行源（桌面 `ComparisonStorageSqlPageSource`）。
struct ComparisonPageSource<'a> {
    execution: &'a SyncExecution,
    ctx: &'a RequestContext,
    target_db_session_id: String,
    comparison: ComparisonStorage,
    matcher: SelectionMatcher,
    options: SyncOptions,
    target_database: String,
    target_schema: Option<String>,
    summaries: Vec<ComparisonTableMetadata>,
    table_index: usize,
    row_offset: usize,
}

impl ComparisonPageSource<'_> {
    async fn next_sql_batch(&mut self) -> Result<Option<Vec<SqlStatement>>, SyncExecutionError> {
        while self.table_index < self.summaries.len() {
            let table = self.summaries[self.table_index].clone();
            if table.table.status != datazen::migration::data_sync::TableMappingStatus::Matched
                || self.row_offset >= table.row_count
            {
                self.table_index += 1;
                self.row_offset = 0;
                continue;
            }

            let rows = self
                .comparison
                .load_table_page(
                    &table.table.source_table,
                    &table.table.target_table,
                    self.row_offset,
                    plans::SYNC_COMPARISON_STREAM_PAGE_SIZE,
                )
                .map_err(SyncExecutionError::Validation)?;
            if rows.is_empty() {
                return Err(SyncExecutionError::Validation(
                    "comparison page did not advance while generating SQL".into(),
                ));
            }
            self.row_offset = self.row_offset.saturating_add(rows.len());
            let Some(table_page) =
                plans::selected_table_page(&table, rows, &self.matcher, &self.options)
                    .map_err(SyncExecutionError::Validation)?
            else {
                continue;
            };
            let statements = self
                .execution
                .generate_table_sql(
                    self.ctx,
                    &self.target_db_session_id,
                    vec![table_page],
                    self.options.clone(),
                    Some(self.target_database.clone()),
                    self.target_schema.clone(),
                )
                .await?;
            if !statements.is_empty() {
                return Ok(Some(statements));
            }
        }
        Ok(None)
    }
}
