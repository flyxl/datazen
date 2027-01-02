
use crate::ui::prelude::*;

use crate::icons::ICON_INFO;
use crate::views::settings::ai::model_profile_form::{
    FormVariant, ModelProfileForm, ModelProfileFormSlots,
};

use super::step_tag::step_tag;

pub const STEP_MAX_W: f32 = 680.0;

const SUBTITLE_MAX_W: f32 = 420.0;

pub struct AiProviderStep<S: 'static> {
    slots: ModelProfileFormSlots<S>,
    catalog_edit: Option<fn(&mut S)>,
    show_disabled_catalog_actions: bool,
}

impl<S: 'static> AiProviderStep<S> {
    pub fn new(slots: ModelProfileFormSlots<S>) -> Self {
        Self {
            slots,
            catalog_edit: None,
            show_disabled_catalog_actions: false,
        }
    }

    pub(crate) fn catalog_connection_test(
        mut self,
        retire: fn(&mut S),
        show_disabled: bool,
    ) -> Self {
        self.catalog_edit = Some(retire);
        self.show_disabled_catalog_actions = show_disabled;
        self
    }

    pub fn build(&self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let mut form = ModelProfileForm::new(self.slots).variant(FormVariant::Inline);
        form.catalog_connection_labels = self.catalog_edit.is_some();
        form.on_catalog_draft_edit = self.catalog_edit;
        form.show_disabled_catalog_actions = self.show_disabled_catalog_actions;
        let form = form.build(s, dark, layer);

        col()
            .key("onboarding-step-s2-ai")
            .w_full()
            .max_w(STEP_MAX_W)
            .child(step_tag(&k, t("onboarding.s2.stepLabel")))
            .child(
                text(t("onboarding.s2.title").to_owned())
                    .key("onboarding-step-s2-ai-title")
                    .font(TextStyle::new(25.0, 700.0).tracking(-0.625).lh(31.25))
                    .mb(10.0)
                    .color(k.c.text_base),
            )
            .child(
                text(t("onboarding.s2.subtitle").to_owned())
                    .key("onboarding-step-s2-ai-subtitle")
                    .font(TextStyle::new(13.5, 400.0).lh(22.275))
                    .min_w(0.0)
                    .max_w(SUBTITLE_MAX_W)
                    .wrap()
                    .mb(24.0)
                    .color(k.c.text_muted),
            )
            .child(
                crate::ui::layout::full_column("onboarding-step-s2-ai-card")
                    .framed(k, k.radius.lg, k.c.surface_base)
                    .px(21.0)
                    .py(21.0)
                    .child(form),
            )
            .child(
                crate::ui::layout::full_row("onboarding-step-s2-ai-security-note")
                    .mt(20.0)
                    .gap(10.0)
                    .radius(7.5)
                    .border(1.0, k.c.bg_accent.alpha(0.16))
                    .fill(k.c.bg_accent.alpha(0.05))
                    .px(14.0)
                    .py(14.0)
                    .child(
                        icon(&ICON_INFO, 15.0)
                            .key("onboarding-step-s2-ai-security-note-icon")
                            .w(15.0)
                            .mt(1.5)
                            .color(k.c.text_accent),
                    )
                    .child(
                        text(t("onboarding.s2.securityNote").to_owned())
                            .key("onboarding-step-s2-ai-security-note-text")
                            .flex_width()
                            .wrap()
                            .font(TextStyle::new(12.5, 400.0).lh(20.0))
                            .color(k.c.text_muted),
                    ),
            )
            .child(
                text(t("onboarding.s2.optionalHint").to_owned())
                    .key("onboarding-step-s2-ai-optional-hint")
                    .font(TextStyle::new(12.5, 400.0))
                    .mt(12.0)
                    .wrap()
                    .color(k.c.text_muted),
            )
    }
}
