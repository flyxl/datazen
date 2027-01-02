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
fn typed_mcp_approval_and_client_actions_preserve_exact_identity() {
    use datazen_ui_api::{
        native_approvals::ApprovalDecision, AdapterJob, McpApprovalDecision, NativeMcpClientAction,
    };
    for (decision, expected) in [
        (McpApprovalDecision::AllowOnce, "allow_once"),
        (McpApprovalDecision::Deny, "deny"),
        (McpApprovalDecision::Cancel, "cancel"),
        (McpApprovalDecision::Timeout, "timeout"),
    ] {
        let request = ApprovalDecision::Mcp {
            request_id: "req-1".into(),
            decision,
        };
        let ApprovalDecision::Mcp { request_id, decision: actual } = request else {
            panic!("MCP approval must retain its typed request");
        };
        assert_eq!(request_id, "req-1");
        assert_eq!(actual, decision);
        assert_eq!(serde_json::to_value(actual).unwrap(), json!(expected));
    }
    let job = AdapterJob::NativeMcpClient {
        epoch: 42,
        action: NativeMcpClientAction::Disconnect("srv-1".into()),
    };
    let AdapterJob::NativeMcpClient { epoch, action: disconnect } = job else {
        panic!("disconnect must retain its typed client action");
    };
    assert_eq!(epoch, 42);
    assert_eq!(disconnect, NativeMcpClientAction::Disconnect("srv-1".into()));
    assert_ne!(disconnect, NativeMcpClientAction::Disconnect("srv-2".into()));
    assert_ne!(disconnect, NativeMcpClientAction::Refresh);
    assert_ne!(disconnect, NativeMcpClientAction::Connect("srv-1".into()));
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
