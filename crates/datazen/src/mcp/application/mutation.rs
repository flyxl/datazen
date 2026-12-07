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
    still_authorized: impl FnOnce() -> bool,
) -> Result<u64, ToolError> {
    dialect
        .verify_single_mutation(sql)
        .map_err(|message| ToolError::InvalidParams(message.into()))?;
    check_sql_allowed(sql, mode).map_err(ToolError::InvalidParams)?;
    check_sql(sql, config.read_only, safe_mode).map_err(ToolError::InvalidParams)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let handle = tokio::time::timeout_at(deadline, driver.connect(config))
        .await
        .map_err(|_| ToolError::Internal("MCP connection timed out before SQL dispatch".into()))?
        .map_err(|error| {
            let (code, message) = sanitized_driver_error(&error);
            ToolError::Internal(format!("{code}: {message}"))
        })?;
    if !still_authorized() || tokio::time::Instant::now() >= deadline {
        let _ = driver.disconnect(handle).await;
        return Err(ToolError::Internal(
            "MCP request retired before SQL dispatch".into(),
        ));
    }
    let result = tokio::time::timeout_at(deadline, driver.execute(&handle, sql)).await;
    let _ = driver.disconnect(handle).await;
    result
        .map_err(|_| ToolError::Internal("MCP execution timed out".into()))?
        .map_err(|error| {
            let (code, message) = sanitized_driver_error(&error);
            ToolError::Internal(format!("{code}: {message}"))
        })
}
