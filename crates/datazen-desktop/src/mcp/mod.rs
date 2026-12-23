//! MCP Server module — exposes DataZen's database capabilities via MCP protocol.

pub mod approval;
pub mod auth;
pub mod client;
#[cfg(test)]
mod contract_tests;
mod handler;
pub mod http;
mod prompts;
mod redis_executor;
mod resources;
mod server;
pub mod session;
mod session_cleanup;
mod session_open;
pub mod tool_help;
mod tools;
mod types;

pub use approval::{approval_broker, McpApprovalBroker, MCP_APPROVAL_EVENT, MCP_AUDIT_ERROR_EVENT};
pub use client::{
    format_call_tool_result, is_valid_mcp_server_id, validate_mcp_server_id, McpClientManager,
    McpServerConfig, McpToolInfo,
};
pub use server::{DataZenMcpServer, MCP_ALL_TOOLS};

use crate::commands::AppState;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

/// Run MCP over real process stdio (`datazen --mcp`).
///
/// Caller must invoke [`auth::verify_stdio_token`] before this function (headless entry only).
pub async fn start_mcp_stdio(app_state: Arc<AppState>, cancel: CancellationToken) {
    use tokio::io::{stdin, stdout};
    // Keep the headless startup contract observable even when RUST_LOG filters
    // out the tracing info event below. This is stderr-only and does not touch
    // the MCP protocol stream on stdout.
    eprintln!("[mcp] stdio authentication accepted; starting MCP Server");
    start_mcp_transport(app_state, cancel, stdin(), stdout()).await;
}

/// Run MCP on an arbitrary async read/write pair (embedded GUI keepalive).
pub async fn start_mcp_transport<R, W>(
    app_state: Arc<AppState>,
    cancel: CancellationToken,
    reader: R,
    writer: W,
) where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let settings = app_state.store.get_settings().await;
    let server = DataZenMcpServer::new(app_state)
        .with_disabled_tools(&settings.mcp_disabled_tools)
        .with_permission_mode(settings.mcp_permission_mode)
        .with_allowed_connections(&settings.mcp_allowed_connection_ids)
        .with_allowed_scopes(
            &settings.mcp_allowed_databases,
            &settings.mcp_allowed_namespaces,
        );
    // `serve` consumes the server, so keep a handle for the disconnect cleanup below.
    // The clone shares the session registry (an `Arc`), so closing through it closes
    // exactly the mappings the served instance opened.
    let served = server.clone();

    use rmcp::ServiceExt;

    tracing::info!("[mcp] starting MCP Server");
    match served.serve((reader, writer)).await {
        Ok(service) => {
            tracing::info!("[mcp] MCP Server initialized");
            let ct = service.cancellation_token();
            let cancel_task = tokio::spawn(async move {
                cancel.cancelled().await;
                ct.cancel();
            });
            let reason = service.waiting().await;
            cancel_task.abort();
            // §4.2: on disconnect this client stops receiving requests, so the
            // sessions it opened must go with it. Scope is the client instance id,
            // never the connection id — another consumer on the same connection keeps
            // running.
            server.release_sessions().await;
            tracing::info!("[mcp] MCP Server shut down: {reason:?}");
        }
        // Stopping the embedded UI server before an MCP client has sent its
        // initialize request closes the keepalive pipe. rmcp reports that EOF
        // as an initialize error, but it is the expected cancellation path.
        Err(_) if cancel.is_cancelled() => {
            tracing::debug!("[mcp] MCP Server cancelled before initialization");
        }
        Err(e) => {
            tracing::error!("[mcp] failed to start MCP Server: {e}");
        }
    }
}
