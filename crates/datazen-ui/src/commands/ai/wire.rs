
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum E2eStubPolicy {
    Capturable,
    NativeOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiRequest {
    pub command: &'static str,
    pub value: Value,
    pub stub: E2eStubPolicy,
}

impl AiRequest {
    pub fn native(command: &'static str, value: Value) -> Self {
        Self {
            command,
            value,
            stub: E2eStubPolicy::NativeOnly,
        }
    }
}


pub use datazen_ui_api::native_prompts::{
    PromptInfo, PromptOverrideEntry, PromptScenario, PromptSource,
};


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamChunkPayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<StreamUsage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub egress_summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamUsage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
}

pub use datazen_ui_api::StreamErrorPayload;


pub fn memory_list_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_memory_list", params.clone())
}

pub fn org_memory_list_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_org_memory_list", params.clone())
}

pub fn memory_search_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_memory_search", params.clone())
}

pub fn memory_stats_request() -> AiRequest {
    AiRequest::native("ai_memory_stats", json!({}))
}

pub fn memory_update_request(id: &str, patch: &Value) -> AiRequest {
    AiRequest::native("ai_memory_update", json!({ "id": id, "patch": patch }))
}

pub fn memory_delete_request(id: &str) -> AiRequest {
    AiRequest::native("ai_memory_delete", json!({ "id": id }))
}

pub fn memory_export_request(params: &Value) -> AiRequest {
    AiRequest::native("ai_memory_export", params.clone())
}


pub fn prompt_list_request(driver_type: Option<&str>) -> AiRequest {
    AiRequest::native("prompt_list", json!({ "driverType": driver_type }))
}

pub fn prompt_set_override_request(entry: &PromptOverrideEntry) -> AiRequest {
    AiRequest::native("prompt_set_override", json!({ "entry": entry }))
}

pub fn prompt_remove_override_request(driver_type: &str, scenario: PromptScenario) -> AiRequest {
    AiRequest::native(
        "prompt_remove_override",
        json!({ "driverType": driver_type, "scenario": scenario }),
    )
}
