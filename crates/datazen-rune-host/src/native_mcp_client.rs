//! Native stdio client runtime for the shared MCP Client settings section.
//!
//! This is the Rune host adapter for the existing React `McpClientSection`.
//! Configuration stays in the settings repository; this module owns only
//! running child processes and their live tool inventory.

use std::collections::HashMap;
use std::time::Duration;

use datazen::mcp::domain::client_config::{validate_mcp_server_id, validate_mcp_spawn_command};
use datazen_ui_api::{
    McpClientStatus, McpServerConfig, McpServerTransport, McpToolInfo, NativeMcpClientAction,
    NativeMcpClientSnapshot,
};
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, Tool};
use rmcp::service::RunningService;
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use tokio::sync::RwLock;

struct ClientEntry {
    name: String,
    tools: Vec<Tool>,
    service: RunningService<RoleClient, ()>,
}

/// Owns connected stdio MCP subprocesses for the Rune host lifetime.
pub(crate) struct NativeMcpClientManager {
    clients: RwLock<HashMap<String, ClientEntry>>,
}

impl NativeMcpClientManager {
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

    pub(crate) fn new() -> Self {
        Self {
            clients: RwLock::new(HashMap::new()),
        }
    }

    pub(crate) async fn connect(&self, config: &McpServerConfig) -> Result<(), String> {
        validate_mcp_server_id(&config.id)?;
        if config.transport != McpServerTransport::Stdio {
            return Err(format!(
                "Unsupported transport: {}",
                config.transport.as_str()
            ));
        }
        let command = config
            .command
            .as_deref()
            .ok_or_else(|| "Missing command for stdio transport".to_owned())?;
        validate_mcp_spawn_command(command)?;

        let mut process = tokio::process::Command::new(command);
        process.args(config.args.as_deref().unwrap_or_default());
        // Only explicitly configured variables reach the child process.
        process.env_clear();
        if let Some(env) = &config.env {
            for (key, value) in env {
                process.env(key, value);
            }
        }
        let transport = TokioChildProcess::new(process.configure(|_| {}))
            .map_err(|error| format!("Failed to spawn MCP server process: {error}"))?;
        let service = tokio::time::timeout(Self::CONNECT_TIMEOUT, ().serve(transport))
            .await
            .map_err(|_| "Connection timed out (30s)".to_owned())?
            .map_err(|error| format!("Failed to initialize MCP client: {error}"))?;
        let tools = match tokio::time::timeout(
            Self::CONNECT_TIMEOUT,
            service.peer().list_all_tools(),
        )
        .await
        {
            Ok(Ok(tools)) => tools,
            Ok(Err(error)) => {
                let _ = service.cancel().await;
                return Err(format!("Failed to list tools: {error}"));
            }
            Err(_) => {
                let _ = service.cancel().await;
                return Err("Listing tools timed out (30s)".to_owned());
            }
        };

        let mut clients = self.clients.write().await;
        if let Some(previous) = clients.remove(&config.id) {
            let _ = previous.service.cancel().await;
        }
        clients.insert(
            config.id.clone(),
            ClientEntry {
                name: config.name.clone(),
                tools,
                service,
            },
        );
        Ok(())
    }

    pub(crate) async fn disconnect(&self, server_id: &str) {
        if let Some(client) = self.clients.write().await.remove(server_id) {
            let _ = client.service.cancel().await;
        }
    }

    pub(crate) async fn disconnect_all(&self) {
        let mut clients = self.clients.write().await;
        for (_, client) in clients.drain() {
            let _ = client.service.cancel().await;
        }
    }

    pub(crate) async fn snapshot(&self) -> (Vec<McpClientStatus>, Vec<McpToolInfo>) {
        let clients = self.clients.read().await;
        let mut servers = Vec::with_capacity(clients.len());
        let mut tools = Vec::new();
        for (server_id, client) in clients.iter() {
            servers.push(McpClientStatus {
                server_id: server_id.clone(),
                server_name: client.name.clone(),
                tools_count: client.tools.len(),
            });
            for tool in &client.tools {
                let tool_name = tool.name.to_string();
                tools.push(McpToolInfo {
                    server_id: server_id.clone(),
                    server_name: client.name.clone(),
                    qualified_name: datazen::ai::mcp_tools::qualified_tool_name(
                        server_id, &tool_name,
                    ),
                    tool_name,
                    description: tool.description.as_ref().map(ToString::to_string),
                    input_schema: serde_json::Value::Object(tool.input_schema.as_ref().clone()),
                });
            }
        }
        (servers, tools)
    }

    pub(crate) async fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<CallToolResult, String> {
        let peer = {
            let clients = self.clients.read().await;
            clients
                .get(server_id)
                .ok_or_else(|| format!("MCP server '{server_id}' not connected"))?
                .service
                .peer()
                .clone()
        };
        let arguments = arguments
            .as_object()
            .cloned()
            .ok_or_else(|| "Tool arguments must be a JSON object".to_owned())?;
        let mut request = CallToolRequestParams::new(tool_name.to_owned());
        request.arguments = Some(arguments);
        peer.call_tool(request)
            .await
            .map_err(|error| format!("Tool call failed: {error}"))
    }
}

pub(crate) async fn perform_action(
    manager: &NativeMcpClientManager,
    data_dir: &std::path::Path,
    action: &NativeMcpClientAction,
) -> Result<NativeMcpClientSnapshot, String> {
    match action {
        NativeMcpClientAction::Refresh => {}
        NativeMcpClientAction::Connect(id) => {
            let config = crate::settings::read_native_mcp_client_config(data_dir, id)?;
            if !config.enabled {
                return Err("This MCP server is disabled.".to_owned());
            }
            manager.connect(&config).await?;
        }
        NativeMcpClientAction::Disconnect(id) => manager.disconnect(id).await,
    }
    let (servers, tools) = manager.snapshot().await;
    Ok(NativeMcpClientSnapshot { servers, tools })
}

pub(crate) fn format_call_tool_result(result: &CallToolResult, qualified: &str) -> String {
    let mut text_parts = Vec::new();
    let mut non_text_count = 0usize;
    for block in &result.content {
        match block {
            ContentBlock::Text(text) => text_parts.push(text.text.clone()),
            _ => non_text_count += 1,
        }
    }
    let output = text_parts.join("\n");
    if result.is_error == Some(true) {
        return format!("MCP tool error ({qualified}): {output}");
    }
    if output.is_empty() && non_text_count > 0 {
        return format!(
            "MCP tool ({qualified}) returned {non_text_count} non-text content block(s); no text output available."
        );
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn isolated_stdio_server_connects_lists_tools_calls_and_disconnects() {
        let Some(python) = ["/usr/bin/python3", "/opt/homebrew/bin/python3"]
            .into_iter()
            .find(|path| std::path::Path::new(path).is_file())
        else {
            return;
        };
        let script = r#"
import json, sys
for line in sys.stdin:
    try:
        request = json.loads(line)
    except Exception:
        continue
    method = request.get("method")
    request_id = request.get("id")
    if request_id is None:
        continue
    if method == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "fixture", "version": "1.0"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "fixture_echo", "description": "isolated test tool", "inputSchema": {"type": "object", "properties": {}}}]}
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": "fixture-output"}], "isError": False}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": result}, separators=(",", ":")), flush=True)
"#;
        let config = McpServerConfig {
            id: "isolated-fixture".into(),
            name: "Isolated fixture".into(),
            transport: McpServerTransport::Stdio,
            command: Some(python.into()),
            args: Some(vec!["-u".into(), "-c".into(), script.into()]),
            env: Some(Default::default()),
            enabled: true,
            enabled_for_ai: Some(true),
        };
        let manager = NativeMcpClientManager::new();

        manager.connect(&config).await.unwrap();
        let (servers, tools) = manager.snapshot().await;
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].server_id, "isolated-fixture");
        assert_eq!(servers[0].tools_count, 1);
        assert_eq!(tools[0].qualified_name, "mcp/isolated-fixture/fixture_echo");
        let result = manager
            .call_tool("isolated-fixture", "fixture_echo", serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(
            format_call_tool_result(&result, &tools[0].qualified_name),
            "fixture-output"
        );

        manager.disconnect("isolated-fixture").await;
        let (servers, tools) = manager.snapshot().await;
        assert!(servers.is_empty());
        assert!(tools.is_empty());
    }

    #[tokio::test]
    async fn disabled_saved_config_is_refused_before_spawning_a_child() {
        let root = tempfile::tempdir().unwrap();
        let config = McpServerConfig {
            id: "isolated-disabled".into(),
            name: "Disabled isolated server".into(),
            transport: McpServerTransport::Stdio,
            command: Some("/usr/bin/python3".into()),
            args: Some(Vec::new()),
            env: Some(Default::default()),
            enabled: false,
            enabled_for_ai: Some(true),
        };
        crate::settings::save_native_mcp_client_configs(root.path(), vec![config]).unwrap();
        let manager = NativeMcpClientManager::new();

        let result = perform_action(
            &manager,
            root.path(),
            &NativeMcpClientAction::Connect("isolated-disabled".into()),
        )
        .await;
        assert_eq!(result, Err("This MCP server is disabled.".into()));
        let (servers, tools) = manager.snapshot().await;
        assert!(servers.is_empty());
        assert!(tools.is_empty());
    }
}
