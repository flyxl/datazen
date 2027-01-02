
use serde_json::{json, Value};

use super::wire::AiRequest;


pub fn mcp_get_status_request() -> AiRequest {
    AiRequest::native("mcp_get_status", json!({}))
}

pub fn mcp_http_status_request() -> AiRequest {
    AiRequest::native("mcp_http_status", json!({}))
}

pub fn mcp_http_enable_request(port: Option<i64>) -> AiRequest {
    match port {
        Some(port) => AiRequest::native("mcp_http_enable", json!({ "port": port })),
        None => AiRequest::native("mcp_http_enable", json!({})),
    }
}

pub fn mcp_http_disable_request() -> AiRequest {
    AiRequest::native("mcp_http_disable", json!({}))
}

pub fn mcp_http_regenerate_token_request() -> AiRequest {
    AiRequest::native("mcp_http_regenerate_token", json!({}))
}

pub fn mcp_start_stdio_request() -> AiRequest {
    AiRequest::native("mcp_start_stdio", json!({}))
}

pub fn mcp_stop_request() -> AiRequest {
    AiRequest::native("mcp_stop", json!({}))
}

pub fn mcp_reload_request() -> AiRequest {
    AiRequest::native("mcp_reload", json!({}))
}

pub fn mcp_list_all_tools_request() -> AiRequest {
    AiRequest::native("mcp_list_all_tools", json!({}))
}


pub fn mcp_respond_approval_request(request_id: &str, decision: &str) -> AiRequest {
    AiRequest::native(
        "mcp_respond_approval",
        json!({ "requestId": request_id, "decision": decision }),
    )
}

pub fn mcp_list_audit_log_request(limit: Option<i64>) -> AiRequest {
    AiRequest::native("mcp_list_audit_log", json!({ "limit": limit }))
}


pub fn mcp_client_disconnect_request(server_id: &str) -> AiRequest {
    AiRequest::native("mcp_client_disconnect", json!({ "serverId": server_id }))
}

pub fn mcp_client_list_request() -> AiRequest {
    AiRequest::native("mcp_client_list", json!({}))
}

pub fn mcp_client_tools_request() -> AiRequest {
    AiRequest::native("mcp_client_tools", json!({}))
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct McpCallToolParams {
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(rename = "toolName")]
    pub tool_name: String,
    pub arguments: Value,
}

pub fn mcp_client_call_tool_request(params: &McpCallToolParams) -> AiRequest {
    AiRequest::native(
        "mcp_client_call_tool",
        serde_json::to_value(params).unwrap_or_default(),
    )
}
