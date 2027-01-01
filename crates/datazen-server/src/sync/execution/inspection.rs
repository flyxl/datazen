//! Data Sync table inspection and revalidation without row comparison.
use std::collections::HashMap;

use datazen::migration::data_sync::{
    api, classify_tables, require_data_sync_family, TableMapping, TableResult,
};
use datazen::services::schema_scope::metadata_schema;
use datazen::shared::context::RequestContext;

use super::{
    endpoint_unavailable, SyncExecution, SyncExecutionError, SyncInspectRequest,
    SyncRevalidateRequest,
};

impl SyncExecution {
    // ── inspect / revalidate ────────────────────────────────────────────

    /// `inspectDataSync`：一对会话的表映射与硬门闸（无行比较）。桌面
    /// `inspect::run_inspect` 逐字对齐——分类之后的收尾投影在共享层
    /// `finalize_inspect_results`。
    pub async fn inspect(
        &self,
        ctx: &RequestContext,
        request: &SyncInspectRequest,
    ) -> Result<Vec<TableResult>, SyncExecutionError> {
        self.inspect_sessions(
            ctx,
            &request.source_db_session_id,
            &request.target_db_session_id,
            request.source_database.as_deref(),
            request.target_database.as_deref(),
            request.source_schema.as_deref(),
            request.target_schema.as_deref(),
            request.tables.as_deref().unwrap_or(&[]),
        )
        .await
    }

    /// `revalidateDataSync`：重跑 inspect 门闸，返回过期表投影（结构/主键
    /// 漂移的表名）。
    pub async fn revalidate(
        &self,
        ctx: &RequestContext,
        request: &SyncRevalidateRequest,
    ) -> Result<serde_json::Value, SyncExecutionError> {
        let inspected = self
            .inspect_sessions(
                ctx,
                &request.source_db_session_id,
                &request.target_db_session_id,
                request.source_database.as_deref(),
                request.target_database.as_deref(),
                request.source_schema.as_deref(),
                request.target_schema.as_deref(),
                &[],
            )
            .await?;
        Ok(api::revalidation_report(
            request.tables.clone().unwrap_or_default(),
            inspected,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn inspect_sessions(
        &self,
        ctx: &RequestContext,
        source_db_session_id: &str,
        target_db_session_id: &str,
        source_database: Option<&str>,
        target_database: Option<&str>,
        source_schema: Option<&str>,
        target_schema: Option<&str>,
        mappings: &[TableMapping],
    ) -> Result<Vec<TableResult>, SyncExecutionError> {
        let source = self
            .endpoints
            .resolve(
                ctx,
                source_db_session_id,
                datazen::execution::application::LivePurpose::Inspection,
            )
            .await
            .map_err(endpoint_unavailable)?;
        let target = self
            .endpoints
            .resolve(
                ctx,
                target_db_session_id,
                datazen::execution::application::LivePurpose::Inspection,
            )
            .await
            .map_err(endpoint_unavailable)?;
        let src_config = source.config.clone();
        let tgt_config = target.config.clone();

        require_data_sync_family(&src_config.database_type, &tgt_config.database_type)
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;

        let src_db = api::resolve_db_name(source_database, src_config.database.as_deref());
        let tgt_db = api::resolve_db_name(target_database, tgt_config.database.as_deref());

        let source_schema = metadata_schema(
            source.driver.as_ref(),
            source_schema,
            None,
            src_config.schema.as_deref(),
        );
        let target_schema = metadata_schema(
            target.driver.as_ref(),
            target_schema,
            None,
            tgt_config.schema.as_deref(),
        );

        if api::is_self_sync(
            source_db_session_id,
            target_db_session_id,
            &src_db,
            &tgt_db,
            source_schema.as_deref(),
            target_schema.as_deref(),
        ) {
            return Err(SyncExecutionError::Validation(
                "self-sync of the same database is not allowed".into(),
            ));
        }

        let src_tables = api::filter_tables_by_schema(
            source
                .driver
                .get_tables(&source.handle, &src_db, source_schema.as_deref())
                .await
                .map_err(|error| SyncExecutionError::Validation(error.to_string()))?,
            source_schema.as_deref(),
        );
        let tgt_tables = api::filter_tables_by_schema(
            target
                .driver
                .get_tables(&target.handle, &tgt_db, target_schema.as_deref())
                .await
                .map_err(|error| SyncExecutionError::Validation(error.to_string()))?,
            target_schema.as_deref(),
        );

        let mut source_schemas = HashMap::new();
        let mut source_schema_errors = HashMap::new();
        for table in src_tables
            .iter()
            .filter(|t| matches!(t.table_type, datazen_driver_api::TableType::Table))
        {
            let table_schema = metadata_schema(
                source.driver.as_ref(),
                source_schema.as_deref(),
                table.schema.as_deref(),
                None,
            );
            match source
                .driver
                .get_table_schema(
                    &source.handle,
                    &table.name,
                    &src_db,
                    table_schema.as_deref(),
                )
                .await
            {
                Ok(schema) => {
                    source_schemas.insert(table.name.clone(), schema);
                }
                Err(error) if src_config.database_type == "sqlserver" => {
                    source_schema_errors.insert(table.name.clone(), error.to_string());
                }
                Err(_) => {}
            }
        }
        let mut target_schemas = HashMap::new();
        let mut target_schema_errors = HashMap::new();
        for table in tgt_tables
            .iter()
            .filter(|t| matches!(t.table_type, datazen_driver_api::TableType::Table))
        {
            let table_schema = metadata_schema(
                target.driver.as_ref(),
                target_schema.as_deref(),
                table.schema.as_deref(),
                None,
            );
            match target
                .driver
                .get_table_schema(
                    &target.handle,
                    &table.name,
                    &tgt_db,
                    table_schema.as_deref(),
                )
                .await
            {
                Ok(schema) => {
                    target_schemas.insert(table.name.clone(), schema);
                }
                Err(error) if tgt_config.database_type == "sqlserver" => {
                    target_schema_errors.insert(table.name.clone(), error.to_string());
                }
                Err(_) => {}
            }
        }

        let family = require_data_sync_family(&src_config.database_type, &tgt_config.database_type)
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
        let results = classify_tables(
            &family,
            &src_tables,
            &tgt_tables,
            mappings,
            &source_schemas,
            &target_schemas,
        );
        Ok(api::finalize_inspect_results(
            results,
            mappings,
            &source_schemas,
            &source_schema_errors,
            &target_schema_errors,
        ))
    }
}
