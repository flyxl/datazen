//! Schema Diff 用例编排（host-boundary F4c-3）。
//!
//! 按《宿主边界后续方案》§3 的三层约定，把桌面宿主里剩下的 Schema Diff
//! 编排收回本 feature：源/目标目录与快照读取、表级与统一计划准备、复核
//! 消费与部署前验证、单表对比。`api` 只收纯数据与已构造好的端口，不依赖
//! Tauri / Axum / `AppState`；错误走 [`SchemaDiffApiError`]，宿主经
//! `From<SchemaDiffApiError> for CommandError` 映射，IPC 载荷逐字节不变。
//!
//! ## 端口
//!
//! * [`SchemaDiffAdapterHost`] —— 跨方言类型映射与对比预览要用的 sync
//!   适配器。实现在 data_transfer 的注册表上；schema_diff 不依赖
//!   data_transfer feature，四个迁移引擎保持独立门控，适配器经端口进入。
//! * [`ComparisonPreviewHost`] —— 对比预览的 DDL 渲染与全类型读取
//!   （`data_transfer::transfer::{ddl, full_types}` 的宿主侧薄转发）。
//!
//! 会话端点（driver / handle / config）由宿主解析后以
//! [`SchemaDiffEndpoint`] 传入；`packages/desktop` 的实现保持既有错误顺序
//! （先入参校验、后会话解析），本模块对同一批入参再校验一次，供未来的
//! Web 宿主独立调用（同 F4b `read_table_page` 的双检纪律）。

use std::{collections::HashMap, sync::Arc};

use datazen_driver_api::sync::{IRTable, SyncSourceAdapter, SyncTargetAdapter};
use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver, DriverError};

// ---------------------------------------------------------------- 错误

/// `api` 层错误：与桌面宿主此前内联构造的 `CommandError` 变体一一对应。
///
/// `Driver` 的转换沿用宿主 `From<DriverError> for CommandError` 的既有
/// 分叉（`NotSupported` 折叠为 `Validation`），保证 IPC 字节不变。
#[derive(Debug, thiserror::Error)]
pub enum SchemaDiffApiError {
    #[error("{0}")]
    Driver(DriverError),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Internal(String),
}

impl From<DriverError> for SchemaDiffApiError {
    fn from(error: DriverError) -> Self {
        match error {
            DriverError::NotSupported(message) => Self::Validation(message),
            other => Self::Driver(other),
        }
    }
}

// ---------------------------------------------------------------- 端点与端口

/// 已解析的会话端点：宿主完成租约与门面解析后传入。
pub struct SchemaDiffEndpoint {
    pub driver: Arc<dyn DatabaseDriver>,
    pub handle: ConnectionHandle,
    pub config: ConnectionConfig,
}

/// 跨方言计划准备所需的一对 sync 适配器。
pub struct PlanSyncAdapters {
    pub source: Arc<dyn SyncSourceAdapter>,
    pub target: Arc<dyn SyncTargetAdapter>,
}

/// 单表对比预览所需的四个适配器（源/目标方言各自的读、写两侧）。
pub struct ComparisonSyncAdapters {
    pub source_of_source: Arc<dyn SyncSourceAdapter>,
    pub source_of_target: Arc<dyn SyncSourceAdapter>,
    pub target_of_source: Arc<dyn SyncTargetAdapter>,
    pub target_of_target: Arc<dyn SyncTargetAdapter>,
}

/// sync 适配器解析端口（宿主实现，桌面挂 `state.sync_adapters` 注册表）。
///
/// 端口不做业务判断；失败字符串原样映射为 `Validation`，与桌面既有
/// `ensure_pair` / `missing * sync adapter` 文本一致。
pub trait SchemaDiffAdapterHost: Send + Sync {
    /// 跨方言计划准备的适配器对；错误文本即 IPC 文本。
    fn resolve_plan_pair(
        &self,
        source_type: &str,
        target_type: &str,
    ) -> Result<PlanSyncAdapters, String>;
    /// 对比预览的四个适配器；任一缺失即 `None`（调用方回退原始对比）。
    fn comparison_adapters(
        &self,
        source_type: &str,
        target_type: &str,
    ) -> Option<ComparisonSyncAdapters>;
}

/// 对比预览端口：DDL 渲染与全类型读取由 data_transfer 提供，经宿主转发。
#[async_trait::async_trait]
pub trait ComparisonPreviewHost: Send + Sync {
    /// 适配器声明的全类型查询；失败按「无全类型」处理（桌面原 `.ok()`）。
    async fn full_column_types(
        &self,
        adapter: &dyn SyncSourceAdapter,
        driver: &dyn DatabaseDriver,
        handle: &ConnectionHandle,
        table: &str,
    ) -> Option<HashMap<String, String>>;
    /// 以目标方言渲染建表 DDL 预览。
    fn create_table_ddl(&self, ir_table: &IRTable, target: &dyn SyncTargetAdapter) -> String;
}

mod comparison;
mod object_catalog;
mod review;
mod scope;
mod table_catalog;
mod table_plan;
mod unified_plan;

pub use comparison::{compare_table_schemas, TableSchemaComparison};
pub use object_catalog::{
    fetch_object_dependency_snapshot, fetch_object_snapshot, fetch_schema_object,
    list_schema_objects, read_mysql_view_scope_context, read_target_object_catalog,
    select_schema_object_pair,
};
pub use review::{
    consume_and_verify_reviewed_plan, revalidate_source_snapshot, verify_reopened_reviewed_plan,
};
pub use scope::{
    apply_sqlserver_object_scope_gate, ensure_distinct_schema_scope, is_table_missing_error,
    resolve_profile_table, resolve_reviewed_table_snapshot, schema_catalog_database,
    schema_catalog_scope, sqlserver_object_scope_requirement,
};
pub use table_catalog::{
    fetch_target_table_dependency_catalog, fetch_target_table_schema, has_table_drop_statement,
    read_target_table_identities, validate_target_dependency_catalog,
};
pub use table_plan::{prepare_table_plan, PrepareTablePlanRequest};
pub use unified_plan::{prepare_unified_plan, PrepareUnifiedPlanRequest};

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
