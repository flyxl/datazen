//! AI, MCP, prompt and stream payloads compared with the React client.
use serde_json::json;

use datazen_ui::commands::ai as aic;
use datazen_ui::commands::ai::wire::{
    memory_update_request, prompt_list_request, prompt_remove_override_request,
    prompt_set_override_request, E2eStubPolicy, PromptOverrideEntry, PromptScenario,
};

#[test]
fn scalar_and_bag_shapers_match_the_react_literal() {
    assert_eq!(
        memory_update_request("m-1", &json!({"content":"x"})).value,
        json!({ "id": "m-1", "patch": {"content": "x"} })
    );
    let request = memory_update_request("m-1", &json!({"content":"x"}));
    assert_eq!(request.command, "ai_memory_update");
    assert_eq!(request.stub, E2eStubPolicy::NativeOnly);
}

#[test]
fn null_normalizations_are_explicit_where_react_writes_them() {
    assert_eq!(
        prompt_list_request(None).value,
        json!({ "driverType": null })
    );
    assert_eq!(
        prompt_list_request(Some("sqlite")).value,
        json!({ "driverType": "sqlite" })
    );
    assert_eq!(prompt_list_request(None).stub, E2eStubPolicy::NativeOnly);
}

#[test]
fn mcp_shapers_match_the_react_literal() {
    use datazen_ui::commands::ai::mcp::*;
    assert_eq!(mcp_http_enable_request(None).value, json!({}));
    assert_eq!(
        mcp_http_enable_request(Some(8080)).value,
        json!({ "port": 8080 })
    );
    assert_eq!(
        mcp_respond_approval_request("req-1", "allow").value,
        json!({ "requestId": "req-1", "decision": "allow" })
    );
    assert_eq!(
        mcp_list_audit_log_request(None).value,
        json!({ "limit": null })
    );
    assert_eq!(
        mcp_client_disconnect_request("srv-1").value,
        json!({ "serverId": "srv-1" })
    );
    assert_eq!(
        mcp_client_call_tool_request(&McpCallToolParams {
            server_id: "srv".into(),
            tool_name: "query".into(),
            arguments: json!({ "sql": "SELECT 1" }),
        })
        .value,
        json!({ "serverId": "srv", "toolName": "query", "arguments": { "sql": "SELECT 1" } })
    );
    // Every mcp command is native-only (no e2e stubbing).
    assert_eq!(mcp_get_status_request().stub, E2eStubPolicy::NativeOnly);
}

#[test]
fn prompt_vocabulary_serializes_with_react_spellings() {
    assert_eq!(
        serde_json::to_value(PromptScenario::SchemaDocSelectTables).unwrap_or_default(),
        json!("schema_doc_select_tables")
    );
    assert_eq!(
        serde_json::to_value(PromptScenario::WorkflowGenerate).unwrap_or_default(),
        json!("workflow_generate")
    );
    let entry = PromptOverrideEntry {
        driver_type: "sqlite".into(),
        scenario: PromptScenario::Nl2sql,
        system: "be brief".into(),
    };
    assert_eq!(
        prompt_set_override_request(&entry).value,
        json!({ "entry": { "driverType": "sqlite", "scenario": "nl2sql", "system": "be brief" } })
    );
    assert_eq!(
        prompt_remove_override_request("sqlite", PromptScenario::Chat).value,
        json!({ "driverType": "sqlite", "scenario": "chat" })
    );
}

#[test]
fn the_stream_edges_carry_the_channel_names_and_payloads() {
    assert_eq!(aic::AI_STREAM_CHUNK_CHANNEL, "ai:stream-chunk");
    assert_eq!(aic::AI_STREAM_ERROR_CHANNEL, "ai:stream-error");
    assert_eq!(aic::AI_CONFIG_CHANGED_CHANNEL, "ai:config-changed");
    // StreamChunkPayload round-trips with the exact wire keys.
    let payload = aic::StreamChunkPayload {
        request_id: "r-1".into(),
        content: "SELECT".into(),
        reasoning: None,
        done: true,
        cancelled: Some(true),
        usage: Some(aic::StreamUsage {
            prompt_tokens: 10,
            completion_tokens: 5,
            total_tokens: 15,
        }),
        egress_summary: None,
    };
    let wire = serde_json::to_value(&payload).unwrap_or_default();
    assert_eq!(
        wire,
        json!({
            "requestId": "r-1",
            "content": "SELECT",
            "done": true,
            "cancelled": true,
            "usage": { "promptTokens": 10, "completionTokens": 5, "totalTokens": 15 },
        })
    );
    // The legacy stream mixes requestId with a snake_case egress summary.
    let with_summary = aic::StreamChunkPayload {
        egress_summary: Some("summary".into()),
        ..payload
    };
    let mut expected = wire;
    expected["egress_summary"] = json!("summary");
    assert_eq!(serde_json::to_value(&with_summary).unwrap(), expected);

    let error = aic::StreamErrorPayload {
        request_id: "r-2".into(),
        error: "boom".into(),
    };
    assert_eq!(
        serde_json::to_value(&error).unwrap_or_default(),
        json!({ "requestId": "r-2", "error": "boom" })
    );
}
