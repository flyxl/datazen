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
