use super::*;
use serde_json::json;
const MCP_URL: &str = "https://mcp.example.com/mcp";

#[test]
fn mcp_qualified_name_matches_the_shared_routing_rule() {
    // The kernel rule (datazen::ai::application::mcp_tools) is
    // `mcp/{serverId}/{toolName}` — mirrored here, pinned by this row.
    assert_eq!(
        mcp_qualified_name("my-server_1", "search"),
        "mcp/my-server_1/search"
    );
    assert_eq!(mcp_qualified_name("example", "echo"), "mcp/example/echo");
}

#[test]
fn web_mcp_wire_shapes_pin_the_camel_case_spelling() {
    // The serde faces mirror the React/desktop wire exactly
    // (desktop `test_mcp_tool_info_serialization` parity).
    let info = WebMcpToolInfo {
        server_id: "s1".to_string(),
        server_name: "Server 1".to_string(),
        tool_name: "tool1".to_string(),
        qualified_name: mcp_qualified_name("s1", "tool1"),
        description: None,
        input_schema: json!({
            "type": "object",
            "properties": { "query": { "type": "string" } }
        }),
    };
    let wire = serde_json::to_string(&info).unwrap_or_default();
    assert_eq!(
        wire,
        r#"{"serverId":"s1","serverName":"Server 1","toolName":"tool1","qualifiedName":"mcp/s1/tool1","description":null,"inputSchema":{"properties":{"query":{"type":"string"}},"type":"object"}}"#
    );

    let config = match serde_json::from_str::<WebMcpServerConfig>(
        r#"{"serverId":"example","url":"https://mcp.example.com/mcp","headers":{"Authorization":"Bearer t"}}"#,
    ) {
        Ok(config) => config,
        Err(error) => panic!("expected the config wire, got {error}"),
    };
    assert_eq!(
        serde_json::to_string(&config).unwrap_or_default(),
        r#"{"serverId":"example","url":"https://mcp.example.com/mcp","headers":{"Authorization":"Bearer t"}}"#
    );
    let bare = WebMcpServerConfig {
        server_id: "stateless".to_string(),
        url: MCP_URL.to_string(),
        headers: None,
    };
    assert_eq!(
        serde_json::to_string(&bare).unwrap_or_default(),
        r#"{"serverId":"stateless","url":"https://mcp.example.com/mcp"}"#
    );

    let server_row = WebMcpConnectedServer {
        server_id: "example".to_string(),
        server_name: "Example MCP".to_string(),
        tool_count: 2,
    };
    assert_eq!(
        serde_json::to_string(&server_row).unwrap_or_default(),
        r#"{"serverId":"example","serverName":"Example MCP","toolCount":2}"#
    );
}
