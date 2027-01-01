//! Canonical AI-provider preset metadata and normalization — ported from
//! React `packages/frontend/src/lib/aiProviders.ts` (236 lines, task T251).
//!
//! The connection dialog shows one row per provider. React keeps the rows in
//! a `Record<AiProviderType, ProviderListItem>` ([`provider_preset`] here —
//! an exhaustive lookup, not a `HashMap` that could silently omit a variant),
//! plus two ordered `AiProviderType[]` lists ([`PROVIDER_ORDER`] and
//! [`LOCAL_CLI_PROVIDER_TYPES`]) and a handful of pure helpers.
//!
//! ## Coverage: all 18 variants, no fabricated entries
//!
//! React's doc comment says "the ten API presets", but the actual table has
//! **18** keys — ten API presets first, then the eight local-CLI agents — and
//! its own test pins `Object.keys(PROVIDER_PRESETS)).toHaveLength(18)`.
//! Those 18 spellings are exactly the 18 variants of
//! [`AiProviderType`](crate::ai_types::AiProviderType) (T042). There is no
//! variant the React table leaves out, so this port covers all 18 too and
//! invents no metadata for any of them. The "missing provider" behaviour in
//! this file is the *backend-input* fallback in [`normalize_ai_providers`]:
//! a preset absent from the backend's list is filled from the local table,
//! never guessed from a neighbouring provider.
//!
//! ## Mirror rules applied
//!
//! - `PROVIDER_ORDER` is a distinct PRD order (it starts with `anthropic`,
//!   not the enum's `open_ai`) and is the single source for both the
//!   `is_known_provider_type` predicate and the output order of
//!   [`normalize_ai_providers`]. Both predicates are case-sensitive exact
//!   string matches, like JS `Array.includes` on a string array.
//! - React's `defaultModel?: string` is optional. The T042 wire mirror
//!   ([`ProviderListItem`](crate::ai_types::ProviderListItem)) models it as
//!   `Option<String>`; a preset whose React literal is the empty string maps
//!   to `None` there, and `merge_provider` treats both `None` and `Some("")`
//!   as JS-falsy so the preset's value wins.
//! - JS `a || b` on a string falls back only when `a` is empty; on the
//!   optional model it falls back on `None` *and* `Some("")`. The `...preset,
//!   ...provider` spread means `supportsStreaming`/`supportsTools` come from
//!   the backend entry verbatim (only the four string fields and
//!   `providerType` are explicitly overridden).
//! - DeepSeek/Ollama are the documented exception: the backend's stale
//!   defaults are discarded wholesale and the canonical preset is used.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::ai_types::{AiProviderType, ProviderListItem};

/// React `PROVIDER_ORDER`: ten API presets then the eight local-CLI agents,
/// in the PRD order the connection dialog shows. Unlike the enum's
/// declaration order this begins with `anthropic`.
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

/// React `LOCAL_CLI_PROVIDER_TYPES`: the agents advertised after the API
/// presets, each using the `local_cli` protocol and no tool support.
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

/// One API preset. `default_model == ""` in React maps to `None`; every API
/// preset advertises both streaming and tools (`supportsBoth`).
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

/// One local-CLI preset: streaming on, tools off, empty endpoint/model,
/// `local_cli` protocol (React's three-field pin for these entries).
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

/// React `PROVIDER_PRESETS[providerType]` — the canonical metadata for all
/// 18 provider types. The match is exhaustive: adding a new enum variant is
/// a compile error here, which is exactly the "no silently missing preset"
/// guarantee the React record gives at runtime.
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

/// React's `DEEP_SEEK_PROVIDER` / `OLLAMA_PROVIDER` const aliases to their
/// presets. `LazyLock` keeps the exact exported names while owning `String`
/// fields (a Rust `const` cannot allocate).
pub static DEEP_SEEK_PROVIDER: LazyLock<ProviderListItem> =
    LazyLock::new(|| provider_preset(AiProviderType::DeepSeek));
pub static OLLAMA_PROVIDER: LazyLock<ProviderListItem> =
    LazyLock::new(|| provider_preset(AiProviderType::Ollama));

/// React `isLocalCliProvider(value)` — `LOCAL_CLI_PROVIDER_TYPES.includes`.
/// Case-sensitive: `"Codex"` is not the `"codex"` agent.
pub fn is_local_cli_provider(value: &str) -> bool {
    LOCAL_CLI_PROVIDER_TYPES
        .iter()
        .any(|kind| kind.as_str() == value)
}

/// React `isKnownProviderType(value)` — `PROVIDER_ORDER.includes`. The
/// argument is a plain string in React (hence the type guard); here the
/// `&str` signature carries the same "caller may pass anything" contract.
pub fn is_known_provider_type(value: &str) -> bool {
    PROVIDER_ORDER.iter().any(|kind| kind.as_str() == value)
}

/// JS `a || b` for a required string field: only the empty string is falsy.
fn string_or<'a>(provider_value: &'a str, preset_value: &'a str) -> &'a str {
    if provider_value.is_empty() {
        preset_value
    } else {
        provider_value
    }
}

/// React `mergeProvider(provider, preset)`: the spread takes every field
/// from `provider`, then the four string fields fall back to the preset on
/// an empty value, and `providerType` is pinned to the preset's value.
/// `supportsStreaming`/`supportsTools` are *not* overridden — the backend's
/// capability flags win, exactly as the JS spread order dictates.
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
            // JS `provider.defaultModel || preset.defaultModel`: `None` and
            // `Some("")` are both falsy.
            Some(value) if !value.is_empty() => Some(value.clone()),
            _ => preset.default_model.clone(),
        },
    }
}

/// React `normalizeAiProviders(providers)`: fold the backend list into the
/// canonical presets, then emit exactly [`PROVIDER_ORDER`] — every preset
/// present once, in PRD order, whether or not the backend sent it. Unknown
/// provider ids are dropped (React's `isKnownProviderType` guard); duplicate
/// ids take the last entry (JS `Map.set` overwrites).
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
                // Both providers historically advertised stale backend defaults.
                (AiProviderType::DeepSeek | AiProviderType::Ollama, _) | (_, None) => preset,
                (_, Some(provider)) => merge_provider(provider, &preset),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
