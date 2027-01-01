//! Provider identity, the safety gate, model profiles and the persisted
//! settings config — React `types/ai.ts` lines 5–165.
//!
//! The provider type list is the one place a string union here spans 18
//! literals, several of them multi-word (`open_ai_compatible`,
//! `anthropic_compatible`); serde's `snake_case` rename covers all of them
//! except the deliberately-unhyphenated local-CLI spellings
//! `opencode`/`codebuddy`, which get explicit renames. The kernel twin
//! (`datazen::ai::domain::types::AiProviderType`) additionally accepts
//! legacy wire aliases (`minimax`, `open-code`, `code-buddy`, …) for old
//! encrypted configs; this UI mirror takes none of them — see the module
//! docs for the cfg-gated-dependency trade.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::memory::AiMemorySettings;
use super::skills::AiSkillsSettings;

/// React `AiProviderType` — the 18 provider spellings the UI and the
/// persisted config use.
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
    /// Local CLI agent; the wire spelling is the unhyphenated `opencode`
    /// (serde's snake_case would say `open_code`, so it is renamed here).
    #[serde(rename = "opencode")]
    OpenCode,
    Grok,
    Qoder,
    /// Local CLI agent; the wire spelling is the unhyphenated `codebuddy`.
    #[serde(rename = "codebuddy")]
    CodeBuddy,
    Pi,
}

impl AiProviderType {
    /// The wire spelling React (and its tests) knows this provider by.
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
    /// React `AiAgentMode = 'ask' | 'agent'` — Ask answers from supplied
    /// context only; Agent may use database and MCP tools.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiAgentMode {
        Ask => "ask",
        Agent => "agent",
    }
}

wire_enum! {
    /// React `AiDataEgressLevel` — how much row data may leave the machine.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiDataEgressLevel {
        Strict => "strict",
        SampleMasked => "sample_masked",
        Unrestricted => "unrestricted",
    }
}

wire_enum! {
    /// React `AiToolPermissionPolicy` — what the model may do with one tool
    /// class (DB tools, MCP tools).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiToolPermissionPolicy {
        Disabled => "disabled",
        ReadOnly => "read_only",
        RequireConfirm => "require_confirm",
        Unrestricted => "unrestricted",
    }
}

/// React `AiSafetyGateConfig` — the per-profile safety gate. All twelve
/// fields are required on the React interface (the settings dialog always
/// materializes a full gate), so nothing here is `Option`.
///
/// Integer widths follow the kernel twin (`max_tokens: u32`, byte/round
/// caps `usize`, duration `u64`, retries `u32`) to keep a future adapter
/// conversion lossless; the wire carries them as plain JSON numbers.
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

/// React `AiModelProfile` — one persisted provider profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelProfile {
    pub id: String,
    pub name: String,
    pub provider_type: AiProviderType,
    /// Optional secret; the persisted store keeps it out of summaries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Custom endpoint URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// Provider-specific extra config (pass-through).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
    pub safety_gate: AiSafetyGateConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
}

/// React `PromptTemplate` — a reusable prompt skeleton, scoped to the
/// database types it applies to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
    pub id: String,
    pub name: String,
    pub content: String,
    /// Empty list = applies to every database type.
    pub database_types: Vec<String>,
    pub is_default: bool,
}

/// React `AiSettingsConfig` — the persisted `ai_config` root. `skills` is
/// optional because pre-T17 hosts returned the config without it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsConfig {
    pub active_profile_id: String,
    pub profiles: Vec<AiModelProfile>,
    pub global_instructions: String,
    pub prompt_templates: Vec<PromptTemplate>,
    pub memory: AiMemorySettings,
    /// Absent on settings returned by pre-T17 hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<AiSkillsSettings>,
}

/// React `AiProviderConfig` — the connection half of a profile (what a
/// chat request actually needs: no ids, no safety gate).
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

/// React `ModelInfo` — one entry of a provider's model list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub context_window: u64,
    pub supports_streaming: bool,
    pub supports_tools: bool,
}

/// React `ProviderListItem` — one entry of the provider preset list the
/// connection dialog shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderListItem {
    pub provider_type: AiProviderType,
    pub display_name: String,
    pub supports_streaming: bool,
    pub supports_tools: bool,
    pub default_endpoint: String,
    pub default_protocol: String,
    /// Model preselected by the preset; empty for compatible/custom
    /// endpoints (absent in React rather than empty — `None` here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
}

#[cfg(test)]
mod tests;
