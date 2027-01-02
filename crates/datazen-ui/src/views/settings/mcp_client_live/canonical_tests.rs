use super::*;
use datazen_ui_api::McpClientStatus;

#[test]
fn materialized_defaults_preserve_wire_values_and_existing_allocations() {
    for command in [None, Some(String::new()), Some("synthetic-command".into())] {
        for args in [
            None,
            Some(Vec::new()),
            Some(vec!["--fixture".into(), "测试".into()]),
        ] {
            for env in [
                None,
                Some(Default::default()),
                Some(std::collections::BTreeMap::from([(
                    "SYNTHETIC".into(),
                    "值".into(),
                )])),
            ] {
                for enabled_for_ai in [None, Some(false), Some(true)] {
                    for enabled in [false, true] {
                        let config = McpServerConfig {
                            id: "fixture".into(),
                            name: "Fixture 测试".into(),
                            transport: datazen_ui_api::McpServerTransport::Stdio,
                            command: command.clone(),
                            args: args.clone(),
                            env: env.clone(),
                            enabled,
                            enabled_for_ai,
                        };
                        let expected = serde_json::json!({
                            "id": config.id,
                            "name": config.name,
                            "transport": "stdio",
                            "command": command.as_deref().unwrap_or_default(),
                            "args": args.as_deref().unwrap_or_default(),
                            "env": env.clone().unwrap_or_default(),
                            "enabled": enabled,
                            "enabledForAi": enabled_for_ai.unwrap_or(true),
                        });
                        let mut configs = vec![config];
                        let list_ptr = configs.as_ptr();
                        let id_ptr = configs[0].id.as_ptr();
                        let name_ptr = configs[0].name.as_ptr();
                        let command_ptr = configs[0].command.as_ref().map(|s| s.as_ptr());
                        let args_ptr = configs[0].args.as_ref().map(|v| v.as_ptr());
                        let env_ptr = configs[0]
                            .env
                            .as_ref()
                            .and_then(|m| m.values().next())
                            .map(|s| s.as_ptr());

                        materialize_defaults(&mut configs);
                        assert_eq!(serde_json::to_value(&configs[0]).unwrap(), expected);
                        assert_eq!(configs.as_ptr(), list_ptr);
                        assert_eq!(configs[0].id.as_ptr(), id_ptr);
                        assert_eq!(configs[0].name.as_ptr(), name_ptr);
                        if let Some(ptr) = command_ptr {
                            assert_eq!(configs[0].command.as_ref().unwrap().as_ptr(), ptr);
                        }
                        if let Some(ptr) = args_ptr {
                            assert_eq!(configs[0].args.as_ref().unwrap().as_ptr(), ptr);
                        }
                        if let Some(ptr) = env_ptr {
                            assert_eq!(
                                configs[0]
                                    .env
                                    .as_ref()
                                    .unwrap()
                                    .values()
                                    .next()
                                    .unwrap()
                                    .as_ptr(),
                                ptr
                            );
                        }

                        // The next persistence receipt must not change the normalized draft.
                        let once = configs.clone();
                        materialize_defaults(&mut configs);
                        assert_eq!(configs, once);

                        let (draft, rows) =
                            super::super::mcp_client_section_state::McpServerFormDraft::from_config(
                                &configs[0],
                            );
                        assert_eq!(draft.command.text, command.as_deref().unwrap_or_default());
                        assert_eq!(
                            draft.args.text,
                            args.as_deref().unwrap_or_default().join("\n")
                        );
                        assert_eq!(draft.enabled, enabled);
                        assert_eq!(draft.enabled_for_ai, enabled_for_ai.unwrap_or(true));
                        assert_eq!(
                            super::super::mcp_client_section_state::rows_to_env(&rows),
                            env.clone().unwrap_or_default()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn current_inventory_moves_both_native_vectors_and_rejects_stale_delivery() {
    let mut state = AppState::default();
    let section = &mut state.native_mcp_client;
    let epoch = 5;
    section.pending_epoch = Some(epoch);
    section.mcp_connecting = true;
    section.mcp_connecting_server_id = Some("fixture".into());
    section
        .mcp_server_errors
        .insert("fixture".into(), "synthetic prior error".into());
    section.mcp_error = Some("synthetic prior global error".into());
    let snapshot = NativeMcpClientSnapshot {
        servers: vec![McpClientStatus {
            server_id: "fixture".into(),
            server_name: "Fixture".into(),
            tools_count: 1,
        }],
        tools: vec![datazen_ui_api::McpToolInfo {
            server_id: "fixture".into(),
            server_name: "Fixture".into(),
            tool_name: "echo".into(),
            qualified_name: "mcp/fixture/echo".into(),
            description: Some("synthetic tool".into()),
            input_schema: serde_json::json!({"type":"object","properties":{"value":{"type":"string"}}}),
        }],
    };
    let expected = snapshot.clone();
    let servers_ptr = snapshot.servers.as_ptr();
    let tools_ptr = snapshot.tools.as_ptr();
    deliver(
        &mut state,
        epoch - 1,
        NativeMcpClientAction::Refresh,
        Ok(NativeMcpClientSnapshot::default()),
    );
    assert_eq!(state.native_mcp_client.pending_epoch, Some(epoch));
    assert!(state.native_mcp_client.mcp_connecting);
    assert!(state.native_mcp_client.mcp_servers.is_empty());
    assert!(state.native_mcp_client.mcp_error.is_some());

    deliver(
        &mut state,
        epoch,
        NativeMcpClientAction::Connect("fixture".into()),
        Ok(snapshot),
    );
    let section = &state.native_mcp_client;
    assert_eq!(section.mcp_servers, expected.servers);
    assert_eq!(section.mcp_tools, expected.tools);
    assert_eq!(section.mcp_servers.as_ptr(), servers_ptr);
    assert_eq!(section.mcp_tools.as_ptr(), tools_ptr);
    assert!(section.pending_epoch.is_none());
    assert!(!section.mcp_connecting);
    assert!(section.mcp_connecting_server_id.is_none());
    assert!(section.mcp_error.is_none());
    assert!(!section.mcp_server_errors.contains_key("fixture"));

    deliver(
        &mut state,
        epoch,
        NativeMcpClientAction::Refresh,
        Err("stale failure".into()),
    );
    assert_eq!(state.native_mcp_client.mcp_servers, expected.servers);
    assert_eq!(state.native_mcp_client.mcp_tools, expected.tools);
    assert!(state.native_mcp_client.mcp_error.is_none());
}
