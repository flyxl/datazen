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
    assert_eq!(
        manager
            .call_tool("isolated-fixture", "fixture_echo", serde_json::json!(["not", "an", "object"]))
            .await
            .err()
            .as_deref(),
        Some("Tool arguments must be a JSON object")
    );
    assert_eq!(
        manager
            .call_tool("wrong-isolated-fixture", "fixture_echo", serde_json::json!({}))
            .await
            .err()
            .as_deref(),
        Some("MCP server 'wrong-isolated-fixture' not connected")
    );
    let result = manager
        .call_tool("isolated-fixture", "fixture_echo", serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(
        format_call_tool_result(&result, &tools[0].qualified_name),
        "fixture-output"
    );

    let root = tempfile::tempdir().unwrap();
    let disconnected = perform_action(
        &manager,
        root.path(),
        &NativeMcpClientAction::Disconnect("isolated-fixture".into()),
    )
    .await
    .unwrap();
    assert!(disconnected.servers.is_empty());
    assert!(disconnected.tools.is_empty());
    let (servers, tools) = manager.snapshot().await;
    assert!(servers.is_empty());
    assert!(tools.is_empty());
    assert_eq!(
        manager
            .call_tool("isolated-fixture", "fixture_echo", serde_json::json!({}))
            .await
            .err()
            .as_deref(),
        Some("MCP server 'isolated-fixture' not connected")
    );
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
