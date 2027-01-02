
use serde::{Deserialize, Serialize};
use serde_json::Value;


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
