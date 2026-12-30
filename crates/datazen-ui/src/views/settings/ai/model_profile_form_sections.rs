//! The two tab bodies of
//! `packages/frontend/src/windows/settings/ai/ModelProfileForm.tsx` (the
//! basic-configuration and safety-gate panels), split out of
//! [`super::model_profile_form`] for the file-size rule. The module doc,
//! slot table and key/delta tables live there.

use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;
use rune::{text, El};
use rune_kit::{ButtonVariant, Kit};

use datazen_ui_api::{AiDataEgressLevel, AiToolPermissionPolicy};

use crate::components::ai::AiSafetyPreset;
use crate::i18n::t;
use crate::icons::{ICON_LAYERS, ICON_SHIELD};
use crate::ui::field::TextField;
use crate::ui::palette::{
    ai_preset_amber_border, ai_preset_blue_border, ai_preset_emerald_border,
    ai_shield_cloud_strict, ai_shield_enterprise_balanced, ai_shield_local_trust,
};
use crate::ui::toggle::Checkbox;
use crate::views::settings::ai::model_profile_form::{ModelFormSelect, ModelProfileForm};
use crate::views::settings::ai::model_profile_form_controls::LocalCliField;
use crate::views::settings::ai::use_model_profile_draft::{
    normalize_ai_providers, provider_type_from_str, SafetyPresetKey,
};

/// One of the always-on gate sliders behind its cast: the slot's typed
/// signature plus the integer type React's `parseInt` lands on.
#[derive(Clone, Copy)]
enum GateSlot<S: 'static> {
    U32(fn(&mut S, u32)),
    Usize(fn(&mut S, usize)),
    U64(fn(&mut S, u64)),
}

impl<S: 'static> GateSlot<S> {
    fn call(&self, s: &mut S, v: f64) {
        match self {
            GateSlot::U32(f) => f(s, v as u32),
            GateSlot::Usize(f) => f(s, v as usize),
            GateSlot::U64(f) => f(s, v as u64),
        }
    }
}

impl<'a, S: 'static> ModelProfileForm<'a, S> {
    // ---- tab 1: basic configuration -------------------------------------------

    pub(super) fn basic_tab(&self, s: &S, k: &Kit, layer: &mut Vec<El>) -> El {
        let draft = (self.slots.draft)(s);
        let providers = normalize_ai_providers((self.slots.providers)(s));
        let mut tab = layout::stack(format!("{}-basic", self.key), 12.0).py(4.0);

        tab = tab.child(self.setting_row(
            t("settings.ai.modelName"),
            self.text_field(
                format!("{}-name", self.key),
                &draft.name,
                t("settings.ai.modelNamePlaceholder"),
                self.slots.name_edit,
                k,
            ),
            k,
        ));

        // Provider picker: labels are the normalized display names, values
        // the provider literals.
        let on_provider_change = self.slots.on_provider_change;
        let choices = providers
            .iter()
            .map(|p| (p.provider_type.as_str(), p.display_name.as_str()));
        let label = t("settings.ai.provider");
        let provider = self.select_field(
            "ai-provider-select",
            choices,
            draft.provider_type.as_str(),
            label,
            ModelFormSelect::Provider,
            s,
            k,
            layer,
            move |state, value| {
                if let Some(kind) = provider_type_from_str(value) {
                    on_provider_change(state, kind);
                }
            },
        );
        tab = tab.child(self.setting_row(label, provider, k));

        if draft.is_custom() {
            let choices = [
                ("open_ai_compatible", t("settings.ai.protocolOpenAiChat")),
                (
                    "open_ai_responses",
                    t("settings.ai.protocolOpenAiResponses"),
                ),
                ("anthropic_compatible", t("settings.ai.protocolAnthropic")),
            ];
            let label = t("settings.ai.protocol");
            let on_change = self.slots.on_protocol_change;
            let protocol = self.select_field(
                format!("{}-protocol", self.key),
                choices,
                &draft.custom_protocol,
                label,
                ModelFormSelect::Protocol,
                s,
                k,
                layer,
                move |state, value| on_change(state, value.to_owned()),
            );
            tab = tab.child(self.setting_row(label, protocol, k));
        }

        if draft.is_local_cli() {
            tab = tab.child(
                typography::caption(k, t("settings.ai.localCliHint").to_owned())
                    .key(format!("{}-local-cli-hint", self.key))
                    .px(12.0)
                    .py(8.0)
                    .outlined(k, k.radius.md)
                    .fill(k.alpha(k.c.bg_base, 0.6)),
            );
            let path = self.cli_field(
                "ai-local-cli-path",
                &draft.local_cli_path,
                t("settings.ai.localCliPathPlaceholder"),
                LocalCliField::Path,
                k,
            );
            tab = tab.child(self.setting_row(t("settings.ai.localCliPath"), path, k));
            let workspace = self.cli_field(
                "ai-local-cli-workspace",
                &draft.local_cli_workspace,
                t("settings.ai.localCliWorkspacePlaceholder"),
                LocalCliField::Workspace,
                k,
            );
            tab = tab.child(self.setting_row(t("settings.ai.localCliWorkspace"), workspace, k));
        } else {
            let api_key = TextField::new(format!("{}-api-key", self.key), &draft.api_key)
                .height(self.input_height())
                .border(1.0, k.c.border_base)
                .fill(k.c.bg_base)
                .secure()
                .placeholder(t("settings.ai.apiKeyPlaceholder"));
            let api_key = self
                .bind_edit(api_key, self.slots.api_key_edit)
                .build(k.dark);
            tab = tab.child(self.setting_row(t("settings.ai.apiKey"), api_key, k));

            let endpoint = self.text_field(
                format!("{}-endpoint", self.key),
                &draft.endpoint,
                t("settings.ai.endpointPlaceholder"),
                self.slots.endpoint_edit,
                k,
            );
            tab = tab.child(self.setting_row(t("settings.ai.endpoint"), endpoint, k));

            // Fetch models + the manual-input checkbox (only with options).
            let remote_models = (self.slots.remote_models)(s);
            let on_fetch = self.slots.on_fetch_models;
            if on_fetch.is_some() || self.show_disabled_catalog_actions {
                let fetching = (self.slots.fetching_remote_models)(s);
                let mut fetch = button::large(
                    if fetching {
                        t("settings.ai.fetchingModels")
                    } else {
                        t("settings.ai.fetchModels")
                    },
                    ButtonVariant::Neutral,
                )
                .disabled(fetching || on_fetch.is_none());
                if let Some(on_fetch) = on_fetch.filter(|_| !fetching) {
                    fetch = fetch.on_press(move |state: &mut S| (on_fetch)(state));
                }
                let mut fetch_row = layout::aligned_row(format!("{}-fetch-row", self.key), 8.0)
                    .child(fetch.build_keyed(k, format!("{}-fetch-models", self.key)));
                if !remote_models.is_empty() {
                    let mut manual = Checkbox::new(
                        format!("{}-model-manual", self.key),
                        draft.manual_model_input,
                    )
                    .label(t("settings.ai.modelManual"));
                    let on_toggle = self.slots.on_toggle_manual_model;
                    manual = manual.on_toggle(move |state: &mut S| (on_toggle)(state));
                    fetch_row = fetch_row.child(manual.build(k));
                }
                tab = tab.child(fetch_row);
            }

            // Model: the select while options exist and the manual toggle is
            // off; the free-text input otherwise.
            let model_control = if draft.manual_model_input || remote_models.is_empty() {
                self.text_field(
                    format!("{}-model", self.key),
                    &draft.model,
                    "e.g. gpt-4o, claude-3-7-sonnet, qwen2.5-coder",
                    self.slots.model_edit,
                    k,
                )
            } else {
                let choices = remote_models.iter().map(|m| {
                    let id = m.id.as_str();
                    (
                        id,
                        if m.display_name.is_empty() {
                            id
                        } else {
                            m.display_name.as_str()
                        },
                    )
                });
                let on_change = self.slots.on_model_change;
                self.select_field(
                    format!("{}-model-select", self.key),
                    choices,
                    &draft.model.text,
                    t("settings.ai.model"),
                    ModelFormSelect::Model,
                    s,
                    k,
                    layer,
                    move |state, value| on_change(state, value.to_owned()),
                )
            };
            tab = tab.child(self.setting_row(t("settings.ai.model"), model_control, k));

            let max_tokens = self.text_field(
                format!("{}-max-tokens", self.key),
                &draft.max_tokens,
                "",
                self.slots.max_tokens_edit,
                k,
            );
            tab = tab.child(self.setting_row(t("settings.ai.maxTokens"), max_tokens, k));
        }

        // The default toggle (React's raw-English hint, kept verbatim).
        tab = tab.child(self.toggle_row(
            format!("{}-default", self.key),
            t("settings.ai.setDefault"),
            "Use this profile as the default for AI features",
            draft.is_default,
            self.slots.on_toggle_default,
            k,
            layer,
        ));

        if let Some(error) = (self.slots.config_error)(s) {
            tab = tab.child(
                typography::error_caption(k, error).key(format!("{}-config-error", self.key)),
            );
        }
        tab
    }

    // ---- tab 2: safety gate ---------------------------------------------------

    pub(super) fn safety_tab(&self, s: &S, k: &Kit, layer: &mut Vec<El>) -> El {
        let draft = (self.slots.draft)(s);
        let current_preset = draft.current_preset();
        let dark = k.dark;
        let mut tab = layout::stack(format!("{}-safety", self.key), 16.0).py(4.0);

        // The three preset buttons.
        let presets = layout::full_row(format!("{}-presets", self.key))
            .gap(8.0)
            .child(self.preset_button(
                k,
                SafetyPresetKey::CloudStrict,
                current_preset == AiSafetyPreset::CloudStrict,
                t("settings.ai.presetCloudStrict"),
                &ICON_SHIELD,
                ai_preset_blue_border(dark),
                ai_shield_cloud_strict(dark),
            ))
            .child(self.preset_button(
                k,
                SafetyPresetKey::EnterpriseBalanced,
                current_preset == AiSafetyPreset::EnterpriseBalanced,
                t("settings.ai.presetEnterpriseBalanced"),
                &ICON_LAYERS,
                ai_preset_amber_border(dark),
                ai_shield_enterprise_balanced(dark),
            ))
            .child(self.preset_button(
                k,
                SafetyPresetKey::LocalTrust,
                current_preset == AiSafetyPreset::LocalTrust,
                t("settings.ai.presetLocalTrust"),
                &ICON_SHIELD,
                ai_preset_emerald_border(dark),
                ai_shield_local_trust(dark),
            ));
        tab = tab.child(
            layout::stack(format!("{}-safety-preset", self.key), 8.0)
                .child(
                    k.muted_text(
                        t("settings.ai.safetyPreset").to_owned(),
                        k.ty.text_xsmall_medium,
                    )
                    .key(format!("{}-safety-preset-label", self.key)),
                )
                .child(presets),
        );

        let levels = [
            (AiDataEgressLevel::Strict, t("settings.ai.egressStrict")),
            (
                AiDataEgressLevel::SampleMasked,
                t("settings.ai.egressSampleMasked"),
            ),
            (
                AiDataEgressLevel::Unrestricted,
                t("settings.ai.egressUnrestricted"),
            ),
        ];
        let label = t("settings.ai.dataEgressLevel");
        let on_change = self.slots.on_egress_change;
        let egress = self.select_field(
            format!("{}-egress", self.key),
            levels.map(|(v, l)| (v.as_str(), l)),
            draft.safety_gate.data_egress_level.as_str(),
            label,
            ModelFormSelect::Egress,
            s,
            k,
            layer,
            move |state, value| {
                if let Some((level, _)) = levels.iter().find(|(level, _)| level.as_str() == value) {
                    on_change(state, *level);
                }
            },
        );
        tab = tab.child(self.setting_row(label, egress, k));

        // The sample-rows slider, only while sample_masked.
        if draft.safety_gate.data_egress_level == AiDataEgressLevel::SampleMasked {
            let slot = self.slots.on_gate_max_sample_rows;
            tab = tab.child(self.setting_row(
                &format!("{} (1-10)", t("settings.ai.maxSampleRows")),
                self.slider_row(
                    format!("{}-max-sample-rows", self.key),
                    draft.safety_gate.max_sample_rows as f64,
                    1.0,
                    10.0,
                    1.0,
                    24.0,
                    k,
                    move |state: &mut S, v: f64| (slot)(state, v as u32),
                ),
                k,
            ));
        }

        // The five always-on sliders: key, label, value, min, max, step, the
        // readout width, and the slot behind the cast.
        let sliders: [(&str, String, f64, f64, f64, f64, f32, GateSlot<S>); 5] = [
            (
                "max-tool-rounds",
                format!("{} (1-50)", t("settings.ai.maxToolRounds")),
                draft.safety_gate.max_tool_rounds as f64,
                1.0,
                50.0,
                1.0,
                32.0,
                GateSlot::Usize(self.slots.on_gate_max_tool_rounds),
            ),
            (
                "api-retries",
                format!("{} (0-10)", t("settings.ai.apiRetries")),
                draft.safety_gate.api_retries as f64,
                0.0,
                10.0,
                1.0,
                24.0,
                GateSlot::U32(self.slots.on_gate_api_retries),
            ),
            (
                "max-tool-tokens",
                format!("{} (1000-200000)", t("settings.ai.maxToolTokens")),
                draft.safety_gate.max_tool_tokens as f64,
                1000.0,
                200000.0,
                1000.0,
                64.0,
                GateSlot::Usize(self.slots.on_gate_max_tool_tokens),
            ),
            (
                "max-tool-result-bytes",
                format!("{} (256-65536)", t("settings.ai.maxToolResultBytes")),
                draft.safety_gate.max_tool_result_bytes as f64,
                256.0,
                65536.0,
                256.0,
                64.0,
                GateSlot::Usize(self.slots.on_gate_max_tool_result_bytes),
            ),
            (
                "max-tool-duration-secs",
                format!("{} (10-1800)", t("settings.ai.maxToolDurationSecs")),
                draft.safety_gate.max_tool_duration_secs as f64,
                10.0,
                1800.0,
                10.0,
                40.0,
                GateSlot::U64(self.slots.on_gate_max_tool_duration_secs),
            ),
        ];
        for (suffix, label, value, min, max, step, value_w, slot) in sliders {
            tab = tab.child(self.setting_row(
                &label,
                self.slider_row(
                    format!("{}-{suffix}", self.key),
                    value,
                    min,
                    max,
                    step,
                    value_w,
                    k,
                    move |state: &mut S, v: f64| slot.call(state, v),
                ),
                k,
            ));
        }

        let policies = [
            (
                AiToolPermissionPolicy::Disabled,
                t("settings.ai.policyDisabled"),
            ),
            (
                AiToolPermissionPolicy::ReadOnly,
                t("settings.ai.policyReadOnly"),
            ),
            (
                AiToolPermissionPolicy::RequireConfirm,
                t("settings.ai.policyRequireConfirm"),
            ),
            (
                AiToolPermissionPolicy::Unrestricted,
                t("settings.ai.policyUnrestricted"),
            ),
        ];
        for (suffix, label, current_value, which, on_change) in [
            (
                "db-policy",
                t("settings.ai.dbToolPolicy"),
                draft.safety_gate.db_tool_policy,
                ModelFormSelect::DbPolicy,
                self.slots.on_db_policy_change,
            ),
            (
                "mcp-policy",
                t("settings.ai.mcpToolPolicy"),
                draft.safety_gate.mcp_tool_policy,
                ModelFormSelect::McpPolicy,
                self.slots.on_mcp_policy_change,
            ),
        ] {
            let control = self.select_field(
                format!("{}-{suffix}", self.key),
                policies.map(|(v, l)| (v.as_str(), l)),
                current_value.as_str(),
                label,
                which,
                s,
                k,
                layer,
                move |state, value| {
                    if let Some((policy, _)) =
                        policies.iter().find(|(policy, _)| policy.as_str() == value)
                    {
                        on_change(state, *policy);
                    }
                },
            );
            tab = tab.child(self.setting_row(label, control, k));
        }

        tab = tab.child(self.toggle_row(
            format!("{}-require-sql-confirm", self.key),
            t("settings.ai.requireSqlConfirm"),
            "Always show a confirmation prompt before executing AI-generated SQL",
            draft.safety_gate.require_sql_confirm,
            self.slots.on_toggle_sql_confirm,
            k,
            layer,
        ));
        tab
    }

    /// One safety-preset button: icon + label stacked in a tinted border box.
    fn preset_button(
        &self,
        k: &Kit,
        kind: SafetyPresetKey,
        active: bool,
        label: &str,
        icon: &'static rune::Icon,
        border: rune::Color,
        ink: rune::Color,
    ) -> El {
        let on_apply_preset = self.slots.on_apply_preset;
        let mut button = layout::split_column(format!("{}-preset-{}", self.key, kind.as_str()))
            .px(10.0)
            .py(10.0)
            .gap(4.0)
            .items_center()
            .radius(crate::ui::BUTTON_RADIUS)
            .border(1.0, if active { border } else { k.c.border_base })
            .fill(if active {
                k.alpha(border, 0.10)
            } else {
                k.c.bg_base
            })
            .on_press(move |state: &mut S| (on_apply_preset)(state, kind))
            .focusable(true);
        button = button
            .child(rune::icon(icon, 16.0).color(if active { ink } else { k.c.text_muted }))
            .child(
                text(label.to_owned())
                    .font(k.ty.text_xsmall_medium)
                    .color(if active { ink } else { k.c.text_muted }),
            );
        button
    }
}
