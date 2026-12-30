//! MCP server and tool wire contracts consumed by the settings UI.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// One external MCP server's HTTP endpoint — no stdio/token fields by
/// construction (React `WebMcpServerConfig`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebMcpServerConfig {
    /// Registry key + AI routing segment (`mcp/{serverId}/{toolName}`).
    pub server_id: String,
    /// Streamable-HTTP endpoint of the MCP server.
    pub url: String,
    /// Extra request headers (auth etc.), sent on every request to this
    /// server.
    ///
    /// `Record<string, string>` → `BTreeMap` (header sets are name-keyed
    /// lookups; iteration order is not observable through HTTP or this
    /// client's seams — the same note the ai_types mirrors carry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
}

/// One tool surfaced by a connected server — mirror of the desktop
/// `McpToolInfo` (serde camelCase), same field names as React's
/// `WebMcpToolInfo`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebMcpToolInfo {
    pub server_id: String,
    pub server_name: String,
    pub tool_name: String,
    /// Routing name the model sees: `mcp/{serverId}/{toolName}` — same
    /// rule as [`mcp_qualified_name`].
    pub qualified_name: String,
    /// `string | null` — required-but-nullable: `None` serializes as
    /// `null` and the key stays present.
    pub description: Option<String>,
    /// `Record<string, unknown>` stays opaque.
    pub input_schema: Value,
}

/// One connected server row the manager reports — React's anonymous
/// inline `{serverId, serverName, toolCount}` (desktop
/// `connected_servers` parity, typed and serde'd camelCase for the IPC
/// convention).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebMcpConnectedServer {
    pub server_id: String,
    pub server_name: String,
    pub tool_count: usize,
}

pub fn mcp_qualified_name(server_id: &str, tool_name: &str) -> String {
    format!("mcp/{server_id}/{tool_name}")
}

/// A materialized response for the platform entry point. Header lookup is
/// ASCII case-insensitive, preserving the first value received.
#[derive(Clone, Debug, PartialEq)]
pub struct McpHttpResponse {
    /// 2xx only — fetch's `Response.ok`.
    pub ok: bool,
    pub status: u16,
    pub status_text: String,
    /// Response headers as raw pairs; lookup is case-insensitive.
    pub headers: Vec<(String, String)>,
    /// The body text `res.text()` would resolve with.
    pub body: String,
}

impl McpHttpResponse {
    /// Case-insensitive header lookup (`headers.get(name)`), first match.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[cfg(test)]
mod tests {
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
}
