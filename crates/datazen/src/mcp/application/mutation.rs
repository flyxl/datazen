//! Execute a previously approved single mutation on its immutable saved profile.

use std::time::Duration;

use datazen_driver_api::{ConnectionConfig, DatabaseDriver};

use super::batch::sanitized_driver_error;
use super::tools::ToolError;
use crate::execution::domain::{
    permission::{McpPermissionMode, check_sql_allowed},
    sql_guard::check_sql,
};
use crate::mcp::sql_scope::SqlScopeDialect;

/// The caller owns the approval check. The exact SQL is re-checked before
/// opening a driver connection; the executor never resolves another target.
pub async fn execute_approved_mutation(
    config: &ConnectionConfig,
    driver: &dyn DatabaseDriver,
    dialect: SqlScopeDialect,
    sql: &str,
    mode: McpPermissionMode,
    safe_mode: bool,
) -> Result<u64, ToolError> {
    dialect
        .verify_single_mutation(sql)
        .map_err(|message| ToolError::InvalidParams(message.into()))?;
    check_sql_allowed(sql, mode).map_err(ToolError::InvalidParams)?;
    check_sql(sql, config.read_only, safe_mode).map_err(ToolError::InvalidParams)?;
    let handle = driver.connect(config).await.map_err(|error| {
        let (code, message) = sanitized_driver_error(&error);
        ToolError::Internal(format!("{code}: {message}"))
    })?;
    let result = tokio::time::timeout(Duration::from_secs(30), driver.execute(&handle, sql)).await;
    let _ = driver.disconnect(handle).await;
    result
        .map_err(|_| ToolError::Internal("MCP execution timed out".into()))?
        .map_err(|error| {
            let (code, message) = sanitized_driver_error(&error);
            ToolError::Internal(format!("{code}: {message}"))
        })
}
