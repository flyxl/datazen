use super::*;

#[test]
fn error_codes_match_rmcp_semantics() {
    assert_eq!(INVALID_PARAMS, -32602);
    assert_eq!(INTERNAL_ERROR, -32603);
    assert_eq!(METHOD_NOT_FOUND, -32601);
}

#[test]
fn with_help_error_carries_reason_and_help_block() {
    let err = tool_call_error(ToolCallError::WithHelp {
        tool: "query".into(),
        reason: "missing connection_id".into(),
    });
    assert_eq!(err["code"], json!(INVALID_PARAMS));
    let message = err["message"].as_str().unwrap();
    assert!(message.contains("missing connection_id"));
    assert!(message.contains("Tool: query"));
    assert!(message.contains("Example:"));
}

#[test]
fn plain_error_is_bare_invalid_params_without_help() {
    // SessionLost 家族：桌面 wire 行为是裸 invalid_params（无帮助块）。
    let err = tool_call_error(ToolCallError::Plain(
        "SessionLost: MCP client disconnected".into(),
    ));
    assert_eq!(err["code"], json!(INVALID_PARAMS));
    assert_eq!(
        err["message"],
        json!("SessionLost: MCP client disconnected")
    );
}

#[test]
fn internal_error_maps_to_minus_32603() {
    let err = tool_call_error(ToolCallError::Internal("runtime gone".into()));
    assert_eq!(err["code"], json!(INTERNAL_ERROR));
}

#[test]
fn unknown_tool_error_lists_registered_tools() {
    let err = unknown_tool_error("not_a_real_tool");
    assert_eq!(err["code"], json!(INVALID_PARAMS));
    let message = err["message"].as_str().unwrap();
    assert!(message.contains("Unknown or disabled tool"));
    assert!(message.contains("list_connections"));
}

#[test]
fn initialize_result_announces_datazen_server() {
    let result = initialize_result();
    assert_eq!(result["serverInfo"]["name"], json!("datazen"));
    assert_eq!(result["protocolVersion"], json!(PROTOCOL_VERSION));
}

#[test]
fn list_tools_result_lists_all_fifteen_tools() {
    let result = list_tools_result();
    let tools = result["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 15);
    assert!(result["nextCursor"].is_null());
    for tool in tools {
        assert!(tool["name"].is_string());
        assert!(tool["description"].is_string());
        assert_eq!(tool["inputSchema"]["type"], json!("object"));
    }
}
