//! AI-facing broker for Native's already-connected MCP Client processes.
//!
//! The UI manager owns subprocess lifetime. This adapter only exposes tools
//! whose saved server config still allows AI access and checks that same
//! setting again before dispatch.

use std::{collections::HashSet, path::PathBuf, sync::Arc};

use datazen::ai::application::ports::{McpBrokeredTool, McpToolBroker};
use datazen_ui_api::McpServerConfig;

pub(super) struct NativeAiMcpBroker {
    data_dir: PathBuf,
    manager: Arc<crate::native_mcp_client::NativeMcpClientManager>,
}

impl NativeAiMcpBroker {
    pub(super) fn new(
        data_dir: PathBuf,
        manager: Arc<crate::native_mcp_client::NativeMcpClientManager>,
    ) -> Self {
        Self { data_dir, manager }
    }

    fn configurations(&self) -> Result<Vec<McpServerConfig>, String> {
        crate::settings::read_native_mcp_client_configs(&self.data_dir)
            .map_err(|_| "Could not read saved MCP client settings.".to_owned())
    }

    fn ai_enabled(config: &McpServerConfig) -> bool {
        config.enabled && config.enabled_for_ai.unwrap_or(true)
    }
}

#[async_trait::async_trait]
impl McpToolBroker for NativeAiMcpBroker {
    async fn tools_for_ai(&self) -> Vec<McpBrokeredTool> {
        let Ok(configs) = self.configurations() else {
            return Vec::new();
        };
        let enabled_servers: HashSet<&str> = configs
            .iter()
            .filter(|config| Self::ai_enabled(config))
            .map(|config| config.id.as_str())
            .collect();
        let (_, tools) = self.manager.snapshot().await;
        tools
            .into_iter()
            .filter(|tool| enabled_servers.contains(tool.server_id.as_str()))
            .map(|tool| McpBrokeredTool {
                server_id: tool.server_id,
                tool_name: tool.tool_name,
                qualified_name: tool.qualified_name,
                description: tool.description,
                input_schema: tool.input_schema,
            })
            .collect()
    }

    async fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<String, String> {
        let configs = self.configurations()?;
        if !configs
            .iter()
            .find(|config| config.id == server_id)
            .is_some_and(Self::ai_enabled)
        {
            return Err("This MCP server is not enabled for AI.".to_owned());
        }

        let qualified = datazen::ai::mcp_tools::qualified_tool_name(server_id, tool_name);
        self.manager
            .call_tool(server_id, tool_name, arguments)
            .await
            .map(|result| crate::native_mcp_client::format_call_tool_result(&result, &qualified))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::McpServerTransport;

    fn python() -> Option<&'static str> {
        ["/usr/bin/python3", "/opt/homebrew/bin/python3"]
            .into_iter()
            .find(|path| std::path::Path::new(path).is_file())
    }

    fn fixture_config(command: &str, enabled_for_ai: Option<bool>) -> McpServerConfig {
        let script = r#"
import json, sys
for line in sys.stdin:
    try:
        request = json.loads(line)
    except Exception:
        continue
    request_id = request.get("id")
    if request_id is None:
        continue
    method = request.get("method")
    if method == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "ai-fixture", "version": "1.0"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "fixture_echo", "description": "isolated AI tool", "inputSchema": {"type": "object", "properties": {"value": {"type": "string"}}}}]}
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": "fixture:" + request["params"]["arguments"]["value"]}], "isError": False}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": result}, separators=(",", ":")), flush=True)
"#;
        McpServerConfig {
            id: "ai-fixture".into(),
            name: "AI fixture".into(),
            transport: McpServerTransport::Stdio,
            command: Some(command.to_owned()),
            args: Some(vec!["-u".into(), "-c".into(), script.into()]),
            env: Some(Default::default()),
            enabled: true,
            enabled_for_ai,
        }
    }

    #[tokio::test]
    async fn exposes_and_calls_only_connected_servers_that_allow_ai() {
        let python = python().expect("python3 is available for isolated MCP tool tests");
        let directory = tempfile::tempdir().expect("temporary MCP settings directory");
        // Older saved configs omit enabledForAi, which remains enabled by default.
        let config = fixture_config(python, None);
        crate::settings::save_native_mcp_client_configs(directory.path(), vec![config.clone()])
            .expect("save isolated MCP settings");
        let manager = Arc::new(crate::native_mcp_client::NativeMcpClientManager::new());
        manager
            .connect(&config)
            .await
            .expect("connect fixture server");
        let broker = NativeAiMcpBroker::new(directory.path().to_path_buf(), Arc::clone(&manager));

        let tools = broker.tools_for_ai().await;
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].qualified_name, "mcp/ai-fixture/fixture_echo");
        assert_eq!(
            broker
                .call_tool(
                    "ai-fixture",
                    "fixture_echo",
                    serde_json::json!({"value":"ok"}),
                )
                .await
                .expect("call connected AI tool"),
            "fixture:ok"
        );

        let mut disabled = config;
        disabled.enabled_for_ai = Some(false);
        crate::settings::save_native_mcp_client_configs(directory.path(), vec![disabled])
            .expect("disable AI access in saved settings");
        assert!(broker.tools_for_ai().await.is_empty());
        assert!(broker
            .call_tool(
                "ai-fixture",
                "fixture_echo",
                serde_json::json!({"value":"blocked"}),
            )
            .await
            .is_err());

        let mut disabled_server = fixture_config(python, None);
        disabled_server.enabled = false;
        crate::settings::save_native_mcp_client_configs(directory.path(), vec![disabled_server])
            .expect("disable the connected MCP server");
        assert!(broker.tools_for_ai().await.is_empty());
        assert!(broker
            .call_tool(
                "ai-fixture",
                "fixture_echo",
                serde_json::json!({"value":"blocked"}),
            )
            .await
            .is_err());

        manager.disconnect_all().await;
    }
}
