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
#[path = "native_ai_mcp_broker/tests.rs"]
mod tests;
