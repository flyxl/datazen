
use serde_json::{json, Value};

use super::wire::AiRequest;


pub fn mcp_respond_approval_request(request_id: &str, decision: &str) -> AiRequest {
    AiRequest::native(
        "mcp_respond_approval",
        json!({ "requestId": request_id, "decision": decision }),
    )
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
