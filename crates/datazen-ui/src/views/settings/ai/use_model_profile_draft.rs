

use std::time::Duration;

use rune::TextEdit;
use serde_json::{json, Value};

use datazen_ui_api::{
    AiDataEgressLevel, AiModelProfile, AiProviderConfig, AiProviderType, AiSafetyGateConfig,
    AiToolPermissionPolicy, ProviderListItem,
};

pub const VALIDATE_OK_FEEDBACK: Duration = Duration::from_millis(3000);
pub const DEFAULT_MAX_TOKENS: u32 = 200_000;


crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SafetyPresetKey {
        CloudStrict => "cloud_strict",
        EnterpriseBalanced => "enterprise_balanced",
        LocalTrust => "local_trust",
    }
    pub fn as_str;
}

pub fn default_safety_gate(kind: SafetyPresetKey) -> AiSafetyGateConfig {
    let strict = AiSafetyGateConfig {
        redact_credentials: true,
        data_egress_level: AiDataEgressLevel::Strict,
        max_sample_rows: 0,
        db_tool_policy: AiToolPermissionPolicy::ReadOnly,
        mcp_tool_policy: AiToolPermissionPolicy::Disabled,
        require_sql_confirm: true,
        max_context_bytes: 32000,
        max_tool_rounds: 30,
        max_tool_tokens: 48000,
        max_tool_result_bytes: 8192,
        max_tool_duration_secs: 300,
        api_retries: 2,
    };
    match kind {
        SafetyPresetKey::CloudStrict => strict,
        SafetyPresetKey::EnterpriseBalanced => AiSafetyGateConfig {
            data_egress_level: AiDataEgressLevel::SampleMasked,
            max_sample_rows: 3,
            db_tool_policy: AiToolPermissionPolicy::RequireConfirm,
            mcp_tool_policy: AiToolPermissionPolicy::RequireConfirm,
            ..strict
        },
        SafetyPresetKey::LocalTrust => AiSafetyGateConfig {
            data_egress_level: AiDataEgressLevel::Unrestricted,
            max_sample_rows: 10,
            db_tool_policy: AiToolPermissionPolicy::Unrestricted,
            mcp_tool_policy: AiToolPermissionPolicy::Unrestricted,
            require_sql_confirm: false,
            max_context_bytes: 64000,
            ..strict
        },
    }
}

pub fn detect_safety_preset(gate: &AiSafetyGateConfig) -> crate::components::ai::AiSafetyPreset {
    crate::components::ai::detect_safety_preset(&crate::components::ai::AiSafetyGate::new(
        gate.data_egress_level.as_str(),
        gate.db_tool_policy.as_str(),
        gate.mcp_tool_policy.as_str(),
        gate.require_sql_confirm,
    ))
}

pub fn is_local_endpoint(endpoint: &str) -> bool {
    if endpoint.is_empty() {
        return false;
    }
    let lower = endpoint.to_lowercase();
    lower.contains("localhost")
        || lower.contains("127.0.0.1")
        || lower.contains("0.0.0.0")
        || lower.contains("192.168.")
        || lower.contains("10.")
        || lower.contains(":11434")
}

pub use datazen_ui_api::{
    normalize_ai_providers, provider_preset, LOCAL_CLI_PROVIDER_TYPES, PROVIDER_ORDER,
};

pub fn is_local_cli_provider(value: AiProviderType) -> bool {
    LOCAL_CLI_PROVIDER_TYPES.contains(&value)
}

pub fn provider_type_from_str(value: &str) -> Option<AiProviderType> {
    PROVIDER_ORDER.into_iter().find(|t| t.as_str() == value)
}


pub fn normalize_custom_protocol(value: &str) -> &'static str {
    match value {
        "anthropic" => "anthropic_compatible",
        "open_ai_compatible" => "open_ai_compatible",
        "open_ai_responses" => "open_ai_responses",
        "anthropic_compatible" => "anthropic_compatible",
        _ => "open_ai_compatible",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DraftTab {
    #[default]
    Basic,
    Safety,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalCliPathField {
    ExecutablePath,
    WorkspaceDir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchModelsRequest {
    pub protocol: String,
    pub endpoint: String,
    pub api_key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SaveRequest {
    ConfirmHighRisk,
    Save(AiModelProfile),
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct ModelProfileDraft {
        pub tab: DraftTab = DraftTab::Basic,
        pub id: String,
        pub name: TextEdit = TextEdit::new(String::new()),
        pub provider_type: AiProviderType = AiProviderType::OpenAi,
        pub api_key: TextEdit = TextEdit::new(String::new()),
        pub endpoint: TextEdit = TextEdit::new(String::new()),
        pub model: TextEdit = TextEdit::new(String::new()),
        pub max_tokens: TextEdit = TextEdit::new(DEFAULT_MAX_TOKENS.to_string()),
        pub extra: Option<Value>,
        pub local_cli_path: TextEdit = TextEdit::new(String::new()),
        pub local_cli_workspace: TextEdit = TextEdit::new(String::new()),
        pub safety_gate: AiSafetyGateConfig = default_safety_gate(SafetyPresetKey::CloudStrict),
        pub is_default: bool,
        pub custom_protocol: String = "open_ai_compatible".to_owned(),
        pub manual_model_input: bool,
        pub validate_ok_until: Option<f64>,
        pub show_high_risk_modal: bool,
        pub saving: bool,
    }
}

pub fn create_empty_profile(id: &str, providers: &[ProviderListItem]) -> AiModelProfile {
    let default_provider = providers
        .iter()
        .find(|p| p.provider_type == AiProviderType::OpenAi);
    AiModelProfile {
        id: id.to_owned(),
        name: String::new(),
        provider_type: AiProviderType::OpenAi,
        api_key: None,
        endpoint: default_provider.map(|p| p.default_endpoint.clone()),
        model: default_provider
            .and_then(|p| p.default_model.clone())
            .unwrap_or_default(),
        max_tokens: Some(DEFAULT_MAX_TOKENS),
        extra: None,
        safety_gate: default_safety_gate(SafetyPresetKey::CloudStrict),
        is_default: Some(false),
    }
}

impl ModelProfileDraft {
    pub fn reseed(
        &mut self,
        profile: Option<&AiModelProfile>,
        new_id: &str,
        providers: &[ProviderListItem],
    ) {
        let fresh;
        let profile = match profile {
            Some(existing) => existing,
            None => {
                fresh = create_empty_profile(new_id, &normalize_ai_providers(providers));
                &fresh
            }
        };
        self.id.clone_from(&profile.id);
        self.name = TextEdit::new(profile.name.clone());
        self.provider_type = profile.provider_type;
        self.api_key = TextEdit::new(profile.api_key.clone().unwrap_or_default());
        self.endpoint = TextEdit::new(profile.endpoint.clone().unwrap_or_default());
        self.model = TextEdit::new(profile.model.clone());
        self.max_tokens =
            TextEdit::new(profile.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS).to_string());
        self.extra = profile.extra.clone();
        let extra_text = |key: &str| profile.extra.as_ref()?.get(key)?.as_str();
        self.local_cli_path =
            TextEdit::new(extra_text("executablePath").unwrap_or_default().to_owned());
        self.local_cli_workspace =
            TextEdit::new(extra_text("workspaceDir").unwrap_or_default().to_owned());
        self.safety_gate = profile.safety_gate.clone();
        self.is_default = profile.is_default.unwrap_or(false);
        if self.is_custom() {
            if let Some(protocol) = extra_text("protocol") {
                self.custom_protocol = normalize_custom_protocol(protocol).to_owned();
            }
        }
        self.tab = DraftTab::Basic;
        self.validate_ok_until = None;
    }

    pub fn fill_provider_defaults(&mut self, providers: &[ProviderListItem]) {
        let Some(provider) = self.selected_provider(providers) else {
            return;
        };
        if self.endpoint.text.trim().is_empty() {
            self.endpoint = TextEdit::new(provider.default_endpoint);
        }
        if self.model.text.trim().is_empty() {
            self.model = TextEdit::new(provider.default_model.unwrap_or_default());
        }
    }


    pub fn is_custom(&self) -> bool {
        self.provider_type == AiProviderType::Custom
    }

    pub fn is_ollama(&self) -> bool {
        self.provider_type == AiProviderType::Ollama
    }

    pub fn is_local_cli(&self) -> bool {
        is_local_cli_provider(self.provider_type)
    }

    pub fn local_cli_path(&self) -> &str {
        &self.local_cli_path.text
    }

    pub fn local_cli_workspace(&self) -> &str {
        &self.local_cli_workspace.text
    }

    pub fn selected_provider(&self, providers: &[ProviderListItem]) -> Option<ProviderListItem> {
        normalize_ai_providers(providers)
            .into_iter()
            .find(|p| p.provider_type == self.provider_type)
    }

    pub fn current_preset(&self) -> crate::components::ai::AiSafetyPreset {
        detect_safety_preset(&self.safety_gate)
    }

    pub fn has_credentials(&self) -> bool {
        self.is_ollama() || self.is_local_cli() || !self.api_key.text.trim().is_empty()
    }

    pub fn validate_ok(&self, now: f64) -> bool {
        self.validate_ok_until.is_some_and(|until| until > now)
    }

    pub fn max_tokens_value(&self) -> u32 {
        match crate::support::formatters::parse_decimal_prefix(&self.max_tokens.text) {
            Ok(value) => value.clamp(0, u32::MAX as i64) as u32,
            Err(_) => DEFAULT_MAX_TOKENS,
        }
    }

    pub fn effective_extra(&self) -> Option<Value> {
        if self.is_custom() {
            Some(json!({ "protocol": self.custom_protocol }))
        } else if self.is_local_cli() {
            let mut extra = self.extra.clone().unwrap_or_else(|| json!({}));
            if let Some(object) = extra.as_object_mut() {
                object.insert("executablePath".to_owned(), json!(self.local_cli_path.text));
                object.insert(
                    "workspaceDir".to_owned(),
                    json!(self.local_cli_workspace.text),
                );
            }
            Some(extra)
        } else {
            self.extra.clone()
        }
    }


    pub fn handle_provider_change(
        &mut self,
        provider_type: AiProviderType,
        providers: &[ProviderListItem],
    ) {
        let provider = normalize_ai_providers(providers)
            .into_iter()
            .find(|p| p.provider_type == provider_type)
            .unwrap_or_else(|| provider_preset(provider_type));
        let is_ollama = provider_type == AiProviderType::Ollama;
        let is_cli = is_local_cli_provider(provider_type);
        let protocol = normalize_custom_protocol(&provider.default_protocol);
        self.provider_type = provider_type;
        self.api_key = TextEdit::new(if is_ollama {
            "ollama".to_owned()
        } else {
            String::new()
        });
        self.endpoint = TextEdit::new(if is_cli {
            String::new()
        } else {
            provider.default_endpoint.clone()
        });
        self.model = TextEdit::new(provider.default_model.unwrap_or_default());
        self.safety_gate = default_safety_gate(if is_ollama {
            SafetyPresetKey::LocalTrust
        } else {
            SafetyPresetKey::CloudStrict
        });
        self.extra = if is_cli {
            Some(json!({ "executablePath": "", "workspaceDir": "" }))
        } else if provider_type == AiProviderType::Custom {
            Some(json!({ "protocol": protocol }))
        } else {
            None
        };
        self.local_cli_path = TextEdit::new(String::new());
        self.local_cli_workspace = TextEdit::new(String::new());
        self.custom_protocol = protocol.to_owned();
        self.manual_model_input = false;
        self.validate_ok_until = None;
    }

    pub fn handle_protocol_change(&mut self, value: &str) {
        self.custom_protocol = value.to_owned();
        self.extra = Some(json!({ "protocol": value }));
    }

    pub fn note_cli_path_edit(&mut self) {
        self.validate_ok_until = None;
    }

    pub fn fetch_models_request(
        &self,
        providers: &[ProviderListItem],
    ) -> Option<FetchModelsRequest> {
        let endpoint = self.endpoint.text.trim();
        if endpoint.is_empty() {
            return None;
        }
        let api_key = match self.api_key.text.trim() {
            "" if self.is_ollama() => "ollama",
            "" => return None,
            key => key,
        };
        let protocol = if self.is_custom() {
            self.custom_protocol.clone()
        } else {
            normalize_custom_protocol(
                &self
                    .selected_provider(providers)
                    .map(|p| p.default_protocol)
                    .unwrap_or_default(),
            )
            .to_owned()
        };
        Some(FetchModelsRequest {
            protocol,
            endpoint: endpoint.to_owned(),
            api_key: api_key.to_owned(),
        })
    }

    pub fn validate_payload(&self) -> AiProviderConfig {
        AiProviderConfig {
            provider_type: self.provider_type,
            api_key: (!self.api_key.text.is_empty()).then(|| self.api_key.text.clone()),
            endpoint: (!self.endpoint.text.is_empty()).then(|| self.endpoint.text.clone()),
            model: self.model.text.clone(),
            max_tokens: Some(self.max_tokens_value()),
            extra: self.effective_extra(),
        }
    }

    pub fn note_validate(&mut self, ok: bool, now: f64) {
        self.validate_ok_until = ok.then_some(now + VALIDATE_OK_FEEDBACK.as_secs_f64());
    }

    pub fn apply_preset(&mut self, kind: SafetyPresetKey) {
        self.safety_gate = default_safety_gate(kind);
    }

    pub fn set_gate_data_egress(&mut self, level: AiDataEgressLevel) {
        self.safety_gate.data_egress_level = level;
    }

    pub fn set_gate_max_sample_rows(&mut self, rows: u32) {
        self.safety_gate.max_sample_rows = rows;
    }

    pub fn set_gate_max_tool_rounds(&mut self, rounds: usize) {
        self.safety_gate.max_tool_rounds = rounds;
    }

    pub fn set_gate_api_retries(&mut self, retries: u32) {
        self.safety_gate.api_retries = retries;
    }

    pub fn set_gate_max_tool_tokens(&mut self, tokens: usize) {
        self.safety_gate.max_tool_tokens = tokens;
    }

    pub fn set_gate_max_tool_result_bytes(&mut self, bytes: usize) {
        self.safety_gate.max_tool_result_bytes = bytes;
    }

    pub fn set_gate_max_tool_duration_secs(&mut self, secs: u64) {
        self.safety_gate.max_tool_duration_secs = secs;
    }

    pub fn set_gate_db_tool_policy(&mut self, policy: AiToolPermissionPolicy) {
        self.safety_gate.db_tool_policy = policy;
    }

    pub fn set_gate_mcp_tool_policy(&mut self, policy: AiToolPermissionPolicy) {
        self.safety_gate.mcp_tool_policy = policy;
    }

    pub fn set_gate_require_sql_confirm(&mut self, confirm: bool) {
        self.safety_gate.require_sql_confirm = confirm;
    }

    pub fn save_payload(&self, providers: &[ProviderListItem]) -> AiModelProfile {
        let config = self.validate_payload();
        let name = match self.name.text.trim() {
            "" if !config.model.is_empty() => config.model.clone(),
            "" => self
                .selected_provider(providers)
                .map(|provider| provider.display_name)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| self.provider_type.as_str().to_owned()),
            name => name.to_owned(),
        };
        AiModelProfile {
            id: self.id.clone(),
            name,
            provider_type: config.provider_type,
            api_key: config.api_key,
            endpoint: config.endpoint,
            model: config.model,
            max_tokens: config.max_tokens,
            extra: config.extra,
            safety_gate: self.safety_gate.clone(),
            is_default: Some(self.is_default),
        }
    }

    pub fn request_save(&mut self, providers: &[ProviderListItem]) -> SaveRequest {
        let is_egress_unrestricted =
            self.safety_gate.data_egress_level == AiDataEgressLevel::Unrestricted;
        let is_remote = !is_local_endpoint(&self.endpoint.text);
        if is_egress_unrestricted && is_remote {
            self.show_high_risk_modal = true;
            SaveRequest::ConfirmHighRisk
        } else {
            SaveRequest::Save(self.save_payload(providers))
        }
    }

    pub fn confirm_high_risk(&mut self, providers: &[ProviderListItem]) -> SaveRequest {
        self.show_high_risk_modal = false;
        SaveRequest::Save(self.save_payload(providers))
    }

    pub fn begin_save(&mut self) {
        self.saving = true;
    }

    pub fn end_save(&mut self) {
        self.saving = false;
    }
}

#[cfg(test)]
mod token_input_tests {
    use super::*;

    #[test]
    fn token_budget_keeps_its_fallback_for_invalid_and_overflowing_input() {
        let mut draft = ModelProfileDraft::default();
        for (raw, expected) in [
            (" +123个", 123),
            ("-10", 0),
            ("-9223372036854775808", 0),
            ("4294967296", u32::MAX),
            ("9223372036854775808", DEFAULT_MAX_TOKENS),
            ("-9223372036854775809", DEFAULT_MAX_TOKENS),
            ("+", DEFAULT_MAX_TOKENS),
            ("１２", DEFAULT_MAX_TOKENS),
        ] {
            draft.max_tokens = TextEdit::new(raw.to_owned());
            assert_eq!(draft.max_tokens_value(), expected, "{raw}");
        }
    }
}
