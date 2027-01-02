

use crate::ui::prelude::*;
use rune::{el, TextEdit};

use datazen_ui_api::{
    AiDataEgressLevel, AiProviderType, AiToolPermissionPolicy, ModelInfo, ProviderListItem,
};

use crate::icons::{ICON_ALERT_TRIANGLE, ICON_CIRCLE_CHECK, ICON_SETTINGS_2, ICON_SHIELD};
use crate::ui::dialog::Dialog;
use crate::ui::palette::{
    ai_amber_border, ai_amber_fill, ai_shield_enterprise_balanced, ai_shield_local_trust,
};
use crate::views::settings::ai::use_model_profile_draft::{
    DraftTab, ModelProfileDraft, SafetyPresetKey,
};

pub(super) const INPUT_H: f32 = 24.0;
pub(super) const LABEL_W: f32 = 160.0;
pub(super) const LABEL_MIN_H: f32 = 36.0;
pub(super) const MONO_XS: TextStyle = TextStyle::new(12.0, 400.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFormSelect {
    Provider,
    Protocol,
    Model,
    Egress,
    DbPolicy,
    McpPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormVariant {
    Dialog,
    Inline,
}

pub struct ModelProfileFormSlots<S: 'static> {
    pub draft: fn(&S) -> &ModelProfileDraft,
    pub draft_mut: fn(&mut S) -> &mut ModelProfileDraft,
    pub open: fn(&S) -> Option<ModelFormSelect>,
    pub set_open: fn(&mut S, Option<ModelFormSelect>),
    pub validating: fn(&S) -> bool,
    pub config_error: fn(&S) -> Option<String>,
    pub fetching_remote_models: fn(&S) -> bool,
    pub remote_models: fn(&S) -> &[ModelInfo],
    pub providers: fn(&S) -> &[ProviderListItem],
    pub validate_ok: fn(&S) -> bool,
    pub on_set_tab: fn(&mut S, DraftTab),
    pub on_provider_change: fn(&mut S, AiProviderType),
    pub on_protocol_change: fn(&mut S, String),
    pub on_fetch_models: Option<fn(&mut S)>,
    pub on_toggle_manual_model: fn(&mut S),
    pub on_model_change: fn(&mut S, String),
    pub on_validate: Option<fn(&mut S)>,
    pub on_apply_preset: fn(&mut S, SafetyPresetKey),
    pub on_egress_change: fn(&mut S, AiDataEgressLevel),
    pub on_gate_max_sample_rows: fn(&mut S, u32),
    pub on_gate_max_tool_rounds: fn(&mut S, usize),
    pub on_gate_api_retries: fn(&mut S, u32),
    pub on_gate_max_tool_tokens: fn(&mut S, usize),
    pub on_gate_max_tool_result_bytes: fn(&mut S, usize),
    pub on_gate_max_tool_duration_secs: fn(&mut S, u64),
    pub on_db_policy_change: fn(&mut S, AiToolPermissionPolicy),
    pub on_mcp_policy_change: fn(&mut S, AiToolPermissionPolicy),
    pub on_toggle_default: fn(&mut S),
    pub on_toggle_sql_confirm: fn(&mut S),
    pub on_cancel: fn(&mut S),
    pub on_save: fn(&mut S),
    pub on_cancel_high_risk: fn(&mut S),
    pub on_confirm_high_risk: fn(&mut S),
    pub name_edit: fn(&mut S) -> &mut TextEdit,
    pub api_key_edit: fn(&mut S) -> &mut TextEdit,
    pub endpoint_edit: fn(&mut S) -> &mut TextEdit,
    pub model_edit: fn(&mut S) -> &mut TextEdit,
    pub max_tokens_edit: fn(&mut S) -> &mut TextEdit,
    pub cli_path_edit: fn(&mut S) -> &mut TextEdit,
    pub cli_workspace_edit: fn(&mut S) -> &mut TextEdit,
}

macro_rules! native_profile_slots {
    ($($draft:ident).+; reset_catalog: $reset:expr; $($field:ident: $value:expr,)+) => {
        $crate::views::ai::model_profile_form::ModelProfileFormSlots {
            draft: |s| &s.$($draft).+,
            providers: |_| &[],
            on_set_tab: |s, tab| s.$($draft).+.tab = tab,
            on_provider_change: |s, provider| {
                ($reset)(s);
                s.$($draft).+.handle_provider_change(provider, &[]);
            },
            on_protocol_change: |s, protocol| {
                ($reset)(s);
                s.$($draft).+.handle_protocol_change(&protocol);
            },
            on_apply_preset: |s, preset| {
                ($reset)(s);
                s.$($draft).+.apply_preset(preset);
            },
            on_toggle_manual_model: |s| {
                let draft = &mut s.$($draft).+;
                draft.manual_model_input = !draft.manual_model_input;
            },
            on_egress_change: |s, value| s.$($draft).+.set_gate_data_egress(value),
            on_gate_max_sample_rows: |s, value| s.$($draft).+.set_gate_max_sample_rows(value),
            on_gate_max_tool_rounds: |s, value| s.$($draft).+.set_gate_max_tool_rounds(value),
            on_gate_api_retries: |s, value| s.$($draft).+.set_gate_api_retries(value),
            on_gate_max_tool_tokens: |s, value| s.$($draft).+.set_gate_max_tool_tokens(value),
            on_gate_max_tool_result_bytes: |s, value| s.$($draft).+.set_gate_max_tool_result_bytes(value),
            on_gate_max_tool_duration_secs: |s, value| s.$($draft).+.set_gate_max_tool_duration_secs(value),
            on_db_policy_change: |s, value| s.$($draft).+.set_gate_db_tool_policy(value),
            on_mcp_policy_change: |s, value| s.$($draft).+.set_gate_mcp_tool_policy(value),
            on_toggle_default: |s| {
                let draft = &mut s.$($draft).+;
                draft.is_default = !draft.is_default;
            },
            on_toggle_sql_confirm: |s| {
                let draft = &mut s.$($draft).+;
                draft.set_gate_require_sql_confirm(!draft.safety_gate.require_sql_confirm);
            },
            name_edit: |s| &mut s.$($draft).+.name,
            api_key_edit: |s| &mut s.$($draft).+.api_key,
            endpoint_edit: |s| &mut s.$($draft).+.endpoint,
            model_edit: |s| &mut s.$($draft).+.model,
            max_tokens_edit: |s| &mut s.$($draft).+.max_tokens,
            cli_path_edit: |s| &mut s.$($draft).+.local_cli_path,
            cli_workspace_edit: |s| &mut s.$($draft).+.local_cli_workspace,
            $($field: $value,)+
        }
    };
}
pub(crate) use native_profile_slots;

impl<S: 'static> Clone for ModelProfileFormSlots<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S: 'static> Copy for ModelProfileFormSlots<S> {}

pub struct ModelProfileForm<'a, S: 'static> {
    pub(super) key: &'a str,
    pub(super) variant: FormVariant,
    pub(super) slots: ModelProfileFormSlots<S>,
    pub(crate) catalog_connection_labels: bool,
    pub(crate) show_disabled_catalog_actions: bool,
    pub(crate) on_catalog_draft_edit: Option<fn(&mut S)>,
}

impl<'a, S: 'static> ModelProfileForm<'a, S> {
    pub(super) fn input_height(&self) -> f32 {
        if self.variant == FormVariant::Inline {
            34.0
        } else {
            INPUT_H
        }
    }

    pub fn new(slots: ModelProfileFormSlots<S>) -> Self {
        Self {
            key: "ai-profile-form",
            variant: FormVariant::Dialog,
            catalog_connection_labels: false,
            show_disabled_catalog_actions: false,
            on_catalog_draft_edit: None,
            slots,
        }
    }

    pub fn variant(mut self, variant: FormVariant) -> Self {
        self.key = match variant {
            FormVariant::Dialog => "ai-profile-form",
            FormVariant::Inline => "onboarding-ai-form",
        };
        self.variant = variant;
        self
    }

    pub fn build(&self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let draft = (self.slots.draft)(s);
        let tabs = self.tab_strip(s, &k);
        let body = match draft.tab {
            DraftTab::Basic => self.basic_tab(s, &k, layer),
            DraftTab::Safety => self.safety_tab(s, &k, layer),
        };
        let actions = self.actions_row(s, &k);
        if draft.show_high_risk_modal {
            self.high_risk_dialog(dark, layer);
        }
        layout::stack(self.key, 16.0)
            .child(tabs)
            .child(body)
            .child(actions)
    }


    fn tab_strip(&self, s: &S, k: &Kit) -> El {
        let basic = self.tab_button(
            s,
            k,
            DraftTab::Basic,
            t("settings.ai.tabBasic"),
            &ICON_SETTINGS_2,
        );
        let safety = self.tab_button(
            s,
            k,
            DraftTab::Safety,
            t("settings.ai.tabSafety"),
            &ICON_SHIELD,
        );
        layout::full_column(format!("{}-tabs", self.key))
            .child(row().w_full().child(basic).child(safety))
            .child(
                el().key(format!("{}-tabs-border", self.key))
                    .w_full()
                    .h(1.0)
                    .fill(k.c.border_base),
            )
    }

    fn tab_button(
        &self,
        s: &S,
        k: &Kit,
        tab: DraftTab,
        label: &str,
        icon: &'static rune::Icon,
    ) -> El {
        let active = (self.slots.draft)(s).tab == tab;
        let accent = k.c.text_accent;
        let ink = if active { accent } else { k.c.text_muted };
        let name = match tab {
            DraftTab::Basic => "basic",
            DraftTab::Safety => "safety",
        };
        let label_text = label.to_owned();
        let on_set_tab = self.slots.on_set_tab;
        let button = button::regular(label.to_owned(), ButtonVariant::Ghost)
            .icon(icon)
            .label_with(move |font, _ink| text(label_text.clone()).font(font).color(ink))
            .on_press(move |s: &mut S| (on_set_tab)(s, tab))
            .build_keyed(k, format!("{}-tab-{name}", self.key));
        col()
            .key(format!("{}-tab-{name}-group", self.key))
            .child(if self.variant == FormVariant::Inline {
                button.h(35.0)
            } else {
                button
            })
            .child(
                el().key(format!("{}-tab-{name}-active", self.key))
                    .h(2.0)
                    .fill(if active {
                        accent
                    } else {
                        rune::Color::TRANSPARENT
                    }),
            )
    }


    fn actions_row(&self, s: &S, k: &Kit) -> El {
        let draft = (self.slots.draft)(s);
        let validating = (self.slots.validating)(s);
        let validate_ok = (self.slots.validate_ok)(s);

        let validate_label = if self.catalog_connection_labels {
            t(if validating {
                "settings.ai.nativeCatalogTesting"
            } else if validate_ok {
                "settings.ai.nativeCatalogReachable"
            } else {
                "settings.ai.nativeCatalogTest"
            })
        } else if validating {
            t("settings.ai.validating")
        } else if validate_ok {
            t("settings.ai.validated")
        } else if draft.is_local_cli() {
            t("settings.ai.localCliDetect")
        } else {
            t("settings.ai.validate")
        };
        let on_validate = self.slots.on_validate;
        let validate_group =
            (on_validate.is_some() || self.show_disabled_catalog_actions).then(|| {
                let mut validate = button::large(validate_label, ButtonVariant::Neutral)
                    .disabled(validating || on_validate.is_none());
                if let Some(on_validate) = on_validate.filter(|_| !validating) {
                    validate = validate.on_press(move |state: &mut S| (on_validate)(state));
                }
                let validate = validate.build_keyed(k, "ai-profile-validate");
                if validate_ok && !validating {
                    layout::control_group("ai-profile-validate-group", 4.0)
                        .child(
                            rune::icon(&ICON_CIRCLE_CHECK, 14.0)
                                .key("ai-profile-validate-check")
                                .color(ai_shield_local_trust(k.dark)),
                        )
                        .child(validate)
                } else {
                    row().key("ai-profile-validate-group").child(validate)
                }
            });

        let mut buttons = None;
        if self.variant == FormVariant::Dialog {
            let mut cancel = button::large(t("common.cancel"), ButtonVariant::Ghost);
            let on_cancel = self.slots.on_cancel;
            cancel = cancel.on_press(move |state: &mut S| (on_cancel)(state));
            let mut save = button::large(
                if draft.saving {
                    t("settings.ai.saving")
                } else {
                    t("common.save")
                },
                ButtonVariant::Submit,
            )
            .disabled(draft.saving);
            if !draft.saving {
                let on_save = self.slots.on_save;
                save = save.on_press(move |state: &mut S| (on_save)(state));
            }
            buttons = Some(
                layout::control_group(format!("{}-actions-buttons", self.key), 8.0)
                    .child(cancel.build_keyed(k, "ai-profile-cancel"))
                    .child(save.build_keyed(k, "ai-profile-save")),
            );
        }

        let content = match buttons {
            Some(buttons) => layout::full_row(format!("{}-actions-row", self.key))
                .justify_between()
                .center_y()
                .children(validate_group)
                .child(buttons),
            None => layout::aligned_row(format!("{}-actions-row", self.key), 12.0)
                .children(validate_group),
        };
        layout::full_column(format!("{}-actions", self.key))
            .mt(16.0)
            .gap(16.0)
            .child(
                el().key(format!("{}-actions-border", self.key))
                    .w_full()
                    .h(1.0)
                    .fill(k.c.border_base),
            )
            .child(content)
    }


    fn high_risk_dialog(&self, dark: bool, layer: &mut Vec<El>) {
        let k = kit(dark);
        let on_cancel = self.slots.on_cancel_high_risk;
        let on_confirm = self.slots.on_confirm_high_risk;

        let warning = row()
            .key("ai-profile-high-risk-warning")
            .gap(12.0)
            .px(12.0)
            .py(12.0)
            .radius(k.radius.lg)
            .border(1.0, ai_amber_border(dark))
            .fill(ai_amber_fill(dark))
            .child(
                rune::icon(&ICON_ALERT_TRIANGLE, 20.0).color(ai_shield_enterprise_balanced(dark)),
            )
            .child(
                text(t("settings.ai.unrestrictedWarningMessage").to_owned())
                    .key("ai-profile-high-risk-message")
                    .font(k.ty.text_xsmall)
                    .color(ai_shield_enterprise_balanced(dark))
                    .flex_width()
                    .wrap(),
            );

        let cancel = button::small(t("common.cancel"), ButtonVariant::Neutral)
            .on_press(move |state: &mut S| (on_cancel)(state));
        let confirm = button::small(t("common.confirm"), ButtonVariant::Danger)
            .on_press(move |state: &mut S| (on_confirm)(state));

        let dialog = Dialog::new(
            "ai-profile-high-risk",
            t("settings.ai.unrestrictedWarningTitle"),
        )
        .open(true)
        .width(448.0)
        .fit()
        .child(
            layout::stack("ai-profile-high-risk-body", 16.0)
                .child(warning)
                .child(
                    layout::full_row("ai-profile-high-risk-buttons")
                        .gap(8.0)
                        .justify_end()
                        .child(
                            cancel
                                .build_keyed(&k, "ai-profile-high-risk-cancel")
                                .h(28.0)
                                .px(8.0),
                        )
                        .child(
                            confirm
                                .build_keyed(&k, "ai-profile-confirm-risk")
                                .h(28.0)
                                .px(8.0),
                        ),
                ),
        )
        .on_close(move |state: &mut S| (on_cancel)(state));
        dialog.build(&k, layer);
    }
}
