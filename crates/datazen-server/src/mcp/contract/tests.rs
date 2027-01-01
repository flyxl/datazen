use super::*;

#[test]
fn mcp_all_tools_list_is_stable() {
    assert_eq!(MCP_ALL_TOOLS.len(), 15);
    assert!(MCP_ALL_TOOLS.contains(&"list_connections"));
    assert!(MCP_ALL_TOOLS.contains(&"open_session"));
    assert!(MCP_ALL_TOOLS.contains(&"close_session"));
}

#[test]
fn every_registered_tool_has_static_help() {
    for name in MCP_ALL_TOOLS {
        assert!(lookup(name).is_some(), "missing ToolHelp for {name}");
    }
}

#[test]
fn tool_definition_carries_snake_case_input_schema() {
    let def = tool_definition("open_session").expect("open_session definition");
    let props: Vec<String> = def["inputSchema"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(props, vec!["connection_id", "database", "schema", "ttl_ms"]);
    assert_eq!(
        def["inputSchema"]["required"],
        json!(["connection_id", "database"])
    );
}

#[test]
fn snapshot_orders_tools_and_keys_deterministically() {
    let snapshot = build_mcp_contract_snapshot();
    let names: Vec<&str> = snapshot["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted, "snapshot tool list must be name-sorted");
}
