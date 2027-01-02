
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::ai_types::{AiProviderType, ProviderListItem};

pub const PROVIDER_ORDER: [AiProviderType; 18] = [
    AiProviderType::Anthropic,
    AiProviderType::OpenAi,
    AiProviderType::Gemini,
    AiProviderType::DeepSeek,
    AiProviderType::Qwen,
    AiProviderType::MiniMax,
    AiProviderType::Ollama,
    AiProviderType::OpenAiCompatible,
    AiProviderType::AnthropicCompatible,
    AiProviderType::Custom,
    AiProviderType::ClaudeCode,
    AiProviderType::Codex,
    AiProviderType::Cursor,
    AiProviderType::OpenCode,
    AiProviderType::Grok,
    AiProviderType::Qoder,
    AiProviderType::CodeBuddy,
    AiProviderType::Pi,
];

pub const LOCAL_CLI_PROVIDER_TYPES: [AiProviderType; 8] = [
    AiProviderType::ClaudeCode,
    AiProviderType::Codex,
    AiProviderType::Cursor,
    AiProviderType::OpenCode,
    AiProviderType::Grok,
    AiProviderType::Qoder,
    AiProviderType::CodeBuddy,
    AiProviderType::Pi,
];

fn api_preset(
    provider_type: AiProviderType,
    display_name: &str,
    default_endpoint: &str,
    default_protocol: &str,
    default_model: &str,
) -> ProviderListItem {
    ProviderListItem {
        provider_type,
        display_name: display_name.to_owned(),
        supports_streaming: true,
        supports_tools: true,
        default_endpoint: default_endpoint.to_owned(),
        default_protocol: default_protocol.to_owned(),
        default_model: if default_model.is_empty() {
            None
        } else {
            Some(default_model.to_owned())
        },
    }
}

fn local_cli_preset(provider_type: AiProviderType, display_name: &str) -> ProviderListItem {
    ProviderListItem {
        provider_type,
        display_name: display_name.to_owned(),
        supports_streaming: true,
        supports_tools: false,
        default_endpoint: String::new(),
        default_protocol: "local_cli".to_owned(),
        default_model: None,
    }
}

pub fn provider_preset(provider_type: AiProviderType) -> ProviderListItem {
    match provider_type {
        AiProviderType::Anthropic => api_preset(
            provider_type,
            "Anthropic (Claude)",
            "https://api.anthropic.com",
            "anthropic_compatible",
            "claude-sonnet-4-20250514",
        ),
        AiProviderType::OpenAi => api_preset(
            provider_type,
            "OpenAI",
            "https://api.openai.com/v1",
            "open_ai_compatible",
            "gpt-4o",
        ),
        AiProviderType::Gemini => api_preset(
            provider_type,
            "Google Gemini",
            "https://generativelanguage.googleapis.com/v1beta/openai/",
            "open_ai_compatible",
            "gemini-2.5-pro",
        ),
        AiProviderType::DeepSeek => api_preset(
            provider_type,
            "DeepSeek",
            "https://api.deepseek.com",
            "open_ai_responses",
            "deepseek-chat",
        ),
        AiProviderType::Qwen => api_preset(
            provider_type,
            "Qwen",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "open_ai_compatible",
            "qwen-plus",
        ),
        AiProviderType::MiniMax => api_preset(
            provider_type,
            "MiniMax",
            "https://api.minimax.io/v1",
            "open_ai_compatible",
            "MiniMax-M3.1-Flash",
        ),
        AiProviderType::Ollama => api_preset(
            provider_type,
            "Ollama",
            "http://127.0.0.1:11434/v1",
            "open_ai_compatible",
            "llama3.2",
        ),
        AiProviderType::OpenAiCompatible => api_preset(
            provider_type,
            "OpenAI Compatible",
            "",
            "open_ai_compatible",
            "",
        ),
        AiProviderType::AnthropicCompatible => api_preset(
            provider_type,
            "Anthropic Compatible",
            "",
            "anthropic_compatible",
            "",
        ),
        AiProviderType::Custom => api_preset(provider_type, "Custom", "", "open_ai_compatible", ""),
        AiProviderType::ClaudeCode => local_cli_preset(provider_type, "Claude Code"),
        AiProviderType::Codex => local_cli_preset(provider_type, "Codex"),
        AiProviderType::Cursor => local_cli_preset(provider_type, "Cursor"),
        AiProviderType::OpenCode => local_cli_preset(provider_type, "OpenCode"),
        AiProviderType::Grok => local_cli_preset(provider_type, "Grok"),
        AiProviderType::Qoder => local_cli_preset(provider_type, "Qoder"),
        AiProviderType::CodeBuddy => local_cli_preset(provider_type, "CodeBuddy"),
        AiProviderType::Pi => local_cli_preset(provider_type, "Pi"),
    }
}

pub static DEEP_SEEK_PROVIDER: LazyLock<ProviderListItem> =
    LazyLock::new(|| provider_preset(AiProviderType::DeepSeek));
pub static OLLAMA_PROVIDER: LazyLock<ProviderListItem> =
    LazyLock::new(|| provider_preset(AiProviderType::Ollama));

pub fn is_local_cli_provider(value: &str) -> bool {
    LOCAL_CLI_PROVIDER_TYPES
        .iter()
        .any(|kind| kind.as_str() == value)
}

pub fn is_known_provider_type(value: &str) -> bool {
    PROVIDER_ORDER.iter().any(|kind| kind.as_str() == value)
}

fn string_or<'a>(provider_value: &'a str, preset_value: &'a str) -> &'a str {
    if provider_value.is_empty() {
        preset_value
    } else {
        provider_value
    }
}

fn merge_provider(provider: &ProviderListItem, preset: &ProviderListItem) -> ProviderListItem {
    ProviderListItem {
        provider_type: preset.provider_type,
        display_name: string_or(&provider.display_name, &preset.display_name).to_owned(),
        supports_streaming: provider.supports_streaming,
        supports_tools: provider.supports_tools,
        default_endpoint: string_or(&provider.default_endpoint, &preset.default_endpoint)
            .to_owned(),
        default_protocol: string_or(&provider.default_protocol, &preset.default_protocol)
            .to_owned(),
        default_model: match &provider.default_model {
            Some(value) if !value.is_empty() => Some(value.clone()),
            _ => preset.default_model.clone(),
        },
    }
}

pub fn normalize_ai_providers(providers: &[ProviderListItem]) -> Vec<ProviderListItem> {
    let by_type: HashMap<_, _> = providers
        .iter()
        .map(|provider| (provider.provider_type, provider))
        .collect();
    PROVIDER_ORDER
        .into_iter()
        .map(|kind| {
            let preset = provider_preset(kind);
            match (kind, by_type.get(&kind)) {
                (AiProviderType::DeepSeek | AiProviderType::Ollama, _) | (_, None) => preset,
                (_, Some(provider)) => merge_provider(provider, &preset),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
