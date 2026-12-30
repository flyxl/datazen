//! Request payloads for memory, MCP and prompt settings.
//! Omitted optional members and explicit nulls follow each command's wire contract.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// ---- the request envelope -----------------------------------------------------

/// Whether the E2E stub harness may answer a captured call (React's
/// `e2eStubInvoke` vs `nativeInvoke` split).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum E2eStubPolicy {
    /// The E2E harness may capture the call and answer `''`
    /// (`ai_chat` / `ai_generate_sql` only).
    Capturable,
    /// Always reaches the native host: the stub's empty string would be
    /// an invalid receipt (the grant lifecycle commands).
    NativeOnly,
}

/// One shaped legacy command: the `legacyInvoke` name plus its payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiRequest {
    /// The legacy command name (React `LegacyCommandName`).
    pub command: &'static str,
    /// The exact `args` object the React wrapper passes.
    pub value: Value,
    /// The stub policy (`e2eStubInvoke` reach).
    pub stub: E2eStubPolicy,
}

impl AiRequest {
    /// A plain (non-stub-capturable) legacy call.
    pub fn native(command: &'static str, value: Value) -> Self {
        Self {
            command,
            value,
            stub: E2eStubPolicy::NativeOnly,
        }
    }
}

// ---- the prompt vocabulary (ai.ts's own exported types) ------------------------

pub use datazen_ui_api::native_prompts::{
    PromptInfo, PromptOverrideEntry, PromptScenario, PromptSource,
};

// ---- the stream event payloads -------------------------------------------------

/// React `StreamChunkPayload` (`types/ai.ts:579`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamChunkPayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    pub done: bool,
    /// `done && cancelled` is the terminal chunk of a cancelled run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<StreamUsage>,
    /// FR-13 egress scope; the host sends it on the first chunk only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub egress_summary: Option<String>,
}

/// `StreamChunkPayload.usage`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamUsage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
}

pub use datazen_ui_api::StreamErrorPayload;

// ---- memory

/// `memoryList(params = {})` → `ai_memory_list` (the params spread as-is).
pub fn memory_list_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_memory_list", params.clone())
}

/// `orgMemoryList(params = {})` → `ai_org_memory_list`.
pub fn org_memory_list_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_org_memory_list", params.clone())
}

/// `memorySearch(params & { query })` → `ai_memory_search`.
pub fn memory_search_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_memory_search", params.clone())
}

/// `memoryStats` → `ai_memory_stats`.
pub fn memory_stats_request() -> AiRequest {
    AiRequest::native("ai_memory_stats", json!({}))
}

/// `memoryUpdate(id, patch)` → `ai_memory_update`.
pub fn memory_update_request(id: &str, patch: &Value) -> AiRequest {
    AiRequest::native("ai_memory_update", json!({ "id": id, "patch": patch }))
}

/// `memoryDelete(id)` → `ai_memory_delete`.
pub fn memory_delete_request(id: &str) -> AiRequest {
    AiRequest::native("ai_memory_delete", json!({ "id": id }))
}

/// `memoryExport(params)` → `ai_memory_export`.
pub fn memory_export_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_memory_export", params.clone())
}

// ---- prompts -----------------------------------------------------------------------

/// `promptList(driverType?)` → `prompt_list` (`driverType ?? null`).
pub fn prompt_list_request(driver_type: Option<&str>) -> AiRequest {
    AiRequest::native("prompt_list", json!({ "driverType": driver_type }))
}

/// `promptSetOverride(entry)` → `prompt_set_override`.
pub fn prompt_set_override_request(entry: &PromptOverrideEntry) -> AiRequest {
    AiRequest::native("prompt_set_override", json!({ "entry": entry }))
}

/// `promptRemoveOverride(driverType, scenario)` → `prompt_remove_override`.
pub fn prompt_remove_override_request(driver_type: &str, scenario: PromptScenario) -> AiRequest {
    AiRequest::native(
        "prompt_remove_override",
        json!({ "driverType": driver_type, "scenario": scenario }),
    )
}
