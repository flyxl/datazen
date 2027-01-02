

use crate::ui::prelude::*;
use std::rc::Rc;

use rune_kit::{IconButton, IconButtonVariant};

use datazen_ui_api::{AiDataEgressLevel, AiModelProfile};

use crate::components::ai::AiSafetyPreset;
use crate::icons::{
    ICON_CIRCLE_CHECK, ICON_COPY, ICON_PENCIL, ICON_SHIELD, ICON_STAR, ICON_STAR_FILLED, ICON_TRASH,
};
use crate::ui::palette::{
    ai_preset_amber_border, ai_preset_blue_border, ai_preset_emerald_border,
    ai_preset_purple_border, ai_shield_cloud_strict, ai_shield_custom,
    ai_shield_enterprise_balanced, ai_shield_local_trust,
};
use crate::views::settings::ai::use_model_profile_draft::{detect_safety_preset, provider_preset};

type Act<S> = Rc<dyn Fn(&mut S) + 'static>;

const NAME: TextStyle = TextStyle::new(14.0, 600.0);
const TEXT_11_SEMIBOLD: TextStyle = TextStyle::new(11.0, 600.0);
const TEXT_11_MEDIUM: TextStyle = TextStyle::new(11.0, 500.0);
const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0);
const TEXT_12_MEDIUM: TextStyle = TextStyle::new(12.0, 500.0);
const TEXT_12: TextStyle = TextStyle::new(12.0, 400.0);
const MONO_11: TextStyle = TextStyle::new(11.0, 400.0).mono();
const MONO_12: TextStyle = TextStyle::new(12.0, 400.0).mono();
const SEP_GAP: f32 = 8.0;

pub struct ModelProfileListItem<'a, S: 'static> {
    profile: &'a AiModelProfile,
    is_default: bool,
    is_active: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for ModelProfileListItem<'_, S> {
        on_set_default(&mut S);
        on_edit(&mut S);
        on_duplicate(&mut S);
        on_delete(&mut S);
    }
}

impl<'a, S: 'static> ModelProfileListItem<'a, S> {
    pub fn new(profile: &'a AiModelProfile) -> Self {
        Self {
            profile,
            is_default: false,
            is_active: false,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub is_default: bool;
        pub is_active: bool;
    }

    pub fn build(&self, dark: bool) -> El {
        let k = kit(dark);
        crate::ui::layout::full_row(format!("model-profile-item-{}", self.profile.id))
            .justify_between()
            .center_y()
            .gap(12.0)
            .px(14.0)
            .py(14.0)
            .hover(k.c.surface_raised)
            .fill(if self.is_active {
                k.alpha(k.c.surface_raised, 0.60)
            } else {
                k.c.bg_base
            })
            .child(self.identity_block(&k, dark))
            .child(self.actions(&k))
    }


    fn identity_block(&self, k: &Kit, dark: bool) -> El {
        let id = &self.profile.id;
        let mut title = row()
            .key(format!("model-profile-item-{id}-title"))
            .flex_wrap()
            .center_y()
            .gap(SEP_GAP)
            .min_w(0.0)
            .child(
                k.base_text(self.display_name(), NAME)
                    .key(format!("model-profile-item-{id}-name"))
                    .truncate(),
            );
        title.push_if(self.is_default, || self.default_badge(k, dark));
        title.push_if(self.is_active && !self.is_default, || self.active_badge(k));
        title = title.child(
            col()
                .key(format!("model-profile-item-{id}-preset-slot"))
                .child(self.preset_badge(k, dark)),
        );

        let mut meta = row()
            .key(format!("model-profile-item-{id}-meta"))
            .flex_wrap()
            .center_y()
            .gap(SEP_GAP)
            .min_w(0.0)
            .child(self.provider_chip(k))
            .child(k.muted_text("·", TEXT_12));
        meta = meta.child(
            k.muted_text(self.profile.model.clone(), MONO_12)
                .key(format!("model-profile-item-{id}-model"))
                .truncate()
                .max_w(200.0)
                .help(self.profile.model.clone()),
        );
        if let Some(endpoint) = self
            .profile
            .endpoint
            .as_deref()
            .filter(|endpoint| !endpoint.is_empty())
        {
            meta = meta.child(k.muted_text("·", TEXT_12));
            meta = meta.child(
                k.muted_text(endpoint.to_owned(), TEXT_12)
                    .key(format!("model-profile-item-{id}-endpoint"))
                    .truncate()
                    .max_w(220.0)
                    .help(endpoint.to_owned()),
            );
        }
        meta = meta.child(k.muted_text("·", TEXT_12));
        meta = meta.child(
            k.faint_text(self.egress_summary(), TEXT_11)
                .key(format!("model-profile-item-{id}-egress")),
        );

        crate::ui::layout::split_column(format!("model-profile-item-{id}-main"))
            .gap(6.0)
            .child(title)
            .child(meta)
    }

    fn display_name(&self) -> String {
        if !self.profile.name.is_empty() {
            self.profile.name.clone()
        } else if !self.profile.model.is_empty() {
            self.profile.model.clone()
        } else {
            "Unnamed Model".to_owned()
        }
    }

    fn default_badge(&self, k: &Kit, dark: bool) -> El {
        let ink = ai_shield_enterprise_balanced(dark);
        crate::ui::layout::control_group(
            format!("model-profile-item-{}-default", self.profile.id),
            2.0,
        )
        .px(6.0)
        .py(2.0)
        .radius(k.radius.sm)
        .fill(k.alpha(ai_preset_amber_border(dark), 0.20))
        .child(rune::icon(&ICON_STAR_FILLED, 10.0).color(ink))
        .child(styled_text(
            t("settings.ai.defaultBadge"),
            TEXT_11_SEMIBOLD,
            ink,
        ))
    }

    fn active_badge(&self, k: &Kit) -> El {
        crate::ui::layout::control_group(
            format!("model-profile-item-{}-active", self.profile.id),
            2.0,
        )
        .px(6.0)
        .py(2.0)
        .radius(k.radius.sm)
        .fill(k.alpha(k.c.bg_accent, 0.20))
        .child(rune::icon(&ICON_CIRCLE_CHECK, 10.0).color(k.c.text_accent))
        .child(k.accent_text("Active", TEXT_11_MEDIUM))
    }

    fn preset_badge(&self, k: &Kit, dark: bool) -> El {
        let (label, fill, ink) = match detect_safety_preset(&self.profile.safety_gate) {
            AiSafetyPreset::CloudStrict => (
                t("settings.ai.presetCloudStrict"),
                k.alpha(ai_preset_blue_border(dark), 0.10),
                ai_shield_cloud_strict(dark),
            ),
            AiSafetyPreset::EnterpriseBalanced => (
                t("settings.ai.presetEnterpriseBalanced"),
                k.alpha(ai_preset_amber_border(dark), 0.10),
                ai_shield_enterprise_balanced(dark),
            ),
            AiSafetyPreset::LocalTrust => (
                t("settings.ai.presetLocalTrust"),
                k.alpha(ai_preset_emerald_border(dark), 0.10),
                ai_shield_local_trust(dark),
            ),
            AiSafetyPreset::Custom => (
                t("settings.ai.presetCustom"),
                k.alpha(ai_preset_purple_border(dark), 0.10),
                ai_shield_custom(dark),
            ),
        };
        crate::ui::layout::control_group(
            format!("model-profile-item-{}-preset", self.profile.id),
            4.0,
        )
        .px(8.0)
        .py(2.0)
        .radius(k.radius.sm)
        .fill(fill)
        .child(rune::icon(&ICON_SHIELD, 12.0).color(ink))
        .child(styled_text(label, TEXT_12_MEDIUM, ink))
    }

    fn provider_chip(&self, k: &Kit) -> El {
        row()
            .key(format!("model-profile-item-{}-provider", self.profile.id))
            .px(6.0)
            .py(2.0)
            .radius(k.radius.sm)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_base)
            .child(
                k.faint_text(
                    provider_preset(self.profile.provider_type).display_name,
                    MONO_11,
                ),
            )
    }

    fn egress_summary(&self) -> String {
        match self.profile.safety_gate.data_egress_level {
            AiDataEgressLevel::Strict => "Strict Egress".to_owned(),
            AiDataEgressLevel::SampleMasked => {
                format!(
                    "Sample Masked (≤ {} rows)",
                    self.profile.safety_gate.max_sample_rows
                )
            }
            AiDataEgressLevel::Unrestricted => "Unrestricted Egress".to_owned(),
        }
    }


    fn actions(&self, k: &Kit) -> El {
        let id = &self.profile.id;
        let mut actions =
            crate::ui::layout::control_group(format!("model-profile-item-{id}-actions"), 4.0);

        if !self.is_default {
            let mut set_default = Button::new(t("settings.ai.setDefault"))
                .variant(ButtonVariant::GhostMuted)
                .control_size(ControlSize::Large)
                .icon(&ICON_STAR)
                .help(t("settings.ai.setDefault"));
            set_default = set_default.on_optional_press(&self.callbacks.on_set_default);
            actions = actions
                .child(set_default.build_keyed(k, format!("model-profile-item-{id}-set-default")));
        }

        actions = actions.child(self.icon_button(
            k,
            &ICON_COPY,
            t("settings.ai.duplicate"),
            &self.callbacks.on_duplicate,
            format!("model-profile-item-{id}-duplicate"),
        ));
        actions = actions.child(self.icon_button(
            k,
            &ICON_PENCIL,
            t("settings.ai.editModel"),
            &self.callbacks.on_edit,
            format!("model-profile-item-{id}-edit"),
        ));
        actions.child(self.icon_button(
            k,
            &ICON_TRASH,
            t("common.delete"),
            &self.callbacks.on_delete,
            format!("model-profile-item-{id}-delete"),
        ))
    }

    fn icon_button(
        &self,
        k: &Kit,
        icon: &'static rune::Icon,
        name: &str,
        act: &Option<Act<S>>,
        key: String,
    ) -> El {
        let mut button = IconButton::new(icon)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Large)
            .label(name)
            .help(name);
        button = button.on_optional_press(act);
        button.build_keyed(k, key)
    }
}
