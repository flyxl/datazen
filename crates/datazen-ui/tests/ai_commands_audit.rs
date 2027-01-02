use serde_json::json;

use datazen_ui::commands::ai as aic;
use datazen_ui::commands::ai::wire::{PromptOverrideEntry, PromptScenario};
use datazen_ui::views::prompt_settings_section::{
    PromptSettingsSectionState, PROMPT_ALL_DRIVERS,
};
use datazen_ui_api::{native_prompts::NativePromptChange, AiMemoryUpdateInput};

#[test]
fn typed_memory_patch_keeps_unspecified_fields_absent() {
    let patch = AiMemoryUpdateInput {
        content: Some("x".into()),
        ..Default::default()
    };
    assert_eq!(serde_json::to_value(&patch).unwrap(), json!({"content": "x"}));
    let decoded: AiMemoryUpdateInput = serde_json::from_value(json!({"content": "x"})).unwrap();
    assert_eq!(decoded.content.as_deref(), Some("x"));
    assert!(decoded.subject.is_none());
    assert!(decoded.status.is_none());
}

#[test]
fn native_prompt_list_preserves_explicit_driver_scope() {
    let mut state = PromptSettingsSectionState::new();
    let all = state.native_request(NativePromptChange::List);
    assert_eq!(all.driver, PROMPT_ALL_DRIVERS);
    assert_eq!(all.change, NativePromptChange::List);
    state.set_driver_type("sqlite");
    let sqlite = state.native_request(NativePromptChange::List);
    assert_eq!(sqlite.driver, "sqlite");
    assert_eq!(sqlite.change, NativePromptChange::List);
}

#[test]
fn mcp_approval_and_client_shapers_match_the_react_literal() {
    use datazen_ui::commands::ai::mcp::*;
    assert_eq!(
        mcp_respond_approval_request("req-1", "allow").value,
        json!({ "requestId": "req-1", "decision": "allow" })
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
        serde_json::to_value(entry).unwrap(),
        json!({"driverType": "sqlite", "scenario": "nl2sql", "system": "be brief"})
    );
    let mut state = PromptSettingsSectionState::new();
    state.set_driver_type("sqlite");
    assert_eq!(
        state.native_request(NativePromptChange::Reset {
            scenario: PromptScenario::Chat,
        }),
        datazen_ui_api::native_prompts::NativePromptRequest {
            driver: "sqlite".into(),
            change: NativePromptChange::Reset {
                scenario: PromptScenario::Chat,
            },
        }
    );
}

#[test]
fn the_stream_edges_carry_the_channel_names_and_payloads() {
    assert_eq!(aic::AI_STREAM_CHUNK_CHANNEL, "ai:stream-chunk");
    assert_eq!(aic::AI_STREAM_ERROR_CHANNEL, "ai:stream-error");
    assert_eq!(aic::AI_CONFIG_CHANGED_CHANNEL, "ai:config-changed");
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
