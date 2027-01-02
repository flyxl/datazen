
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::memory::AiMemorySettings;
use super::skills::AiSkillsSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderType {
    OpenAi,
    Anthropic,
    DeepSeek,
    Ollama,
    Custom,
    Gemini,
    Qwen,
    MiniMax,
    OpenAiCompatible,
    AnthropicCompatible,
    ClaudeCode,
    Codex,
    Cursor,
    #[serde(rename = "opencode")]
    OpenCode,
    Grok,
    Qoder,
    #[serde(rename = "codebuddy")]
    CodeBuddy,
    Pi,
}

impl AiProviderType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "open_ai",
            Self::Anthropic => "anthropic",
            Self::DeepSeek => "deep_seek",
            Self::Ollama => "ollama",
            Self::Custom => "custom",
            Self::Gemini => "gemini",
            Self::Qwen => "qwen",
            Self::MiniMax => "mini_max",
            Self::OpenAiCompatible => "open_ai_compatible",
            Self::AnthropicCompatible => "anthropic_compatible",
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::OpenCode => "opencode",
            Self::Grok => "grok",
            Self::Qoder => "qoder",
            Self::CodeBuddy => "codebuddy",
            Self::Pi => "pi",
        }
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiAgentMode {
        Ask => "ask",
        Agent => "agent",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiDataEgressLevel {
        Strict => "strict",
        SampleMasked => "sample_masked",
        Unrestricted => "unrestricted",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiToolPermissionPolicy {
        Disabled => "disabled",
        ReadOnly => "read_only",
        RequireConfirm => "require_confirm",
        Unrestricted => "unrestricted",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSafetyGateConfig {
    pub redact_credentials: bool,
    pub data_egress_level: AiDataEgressLevel,
    pub max_sample_rows: u32,
    pub db_tool_policy: AiToolPermissionPolicy,
    pub mcp_tool_policy: AiToolPermissionPolicy,
    pub require_sql_confirm: bool,
    pub max_context_bytes: usize,
    pub max_tool_rounds: usize,
    pub max_tool_tokens: usize,
    pub max_tool_result_bytes: usize,
    pub max_tool_duration_secs: u64,
    pub api_retries: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelProfile {
    pub id: String,
    pub name: String,
    pub provider_type: AiProviderType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
    pub safety_gate: AiSafetyGateConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
    pub id: String,
    pub name: String,
    pub content: String,
    pub database_types: Vec<String>,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsConfig {
    pub active_profile_id: String,
    pub profiles: Vec<AiModelProfile>,
    pub global_instructions: String,
    pub prompt_templates: Vec<PromptTemplate>,
    pub memory: AiMemorySettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<AiSkillsSettings>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderConfig {
    pub provider_type: AiProviderType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub context_window: u64,
    pub supports_streaming: bool,
    pub supports_tools: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderListItem {
    pub provider_type: AiProviderType,
    pub display_name: String,
    pub supports_streaming: bool,
    pub supports_tools: bool,
    pub default_endpoint: String,
    pub default_protocol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
}

#[cfg(test)]
mod tests;
