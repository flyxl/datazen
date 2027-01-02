

use rune::LoopSpec;

use crate::icons::{ICON_CIRCLE_CHECK, ICON_CONNECTIONS, ICON_FLASK_CONICAL};
use crate::ui::prelude::*;

use super::step_tag::step_tag;

pub const SAMPLE_CONNECTION_NAME: &str = "Sample Playground";

pub const SAMPLE_CONNECTION_GROUP: &str = "Sample";

pub const STEP_MAX_W: f32 = 640.0;

const SUBTITLE_MAX_W: f32 = 420.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SampleStatus {
    #[default]
    Preparing,
    Ready,
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct SampleStepVm {
    pub status: SampleStatus,
    pub sample_path: String,
    pub error: Option<String>,
    seeding_started: bool,
}

impl SampleStepVm {
    pub fn begin_seeding(&mut self) -> bool {
        if self.seeding_started {
            return false;
        }
        self.seeding_started = true;
        true
    }

    pub fn seed_succeeded(&mut self, path: impl Into<String>) {
        self.sample_path = path.into();
        self.status = SampleStatus::Ready;
    }

    pub fn seed_failed(&mut self, message: impl Into<String>) {
        self.status = SampleStatus::Failed;
        self.error = Some(message.into());
    }
}

pub struct SampleStep {
    vm: SampleStepVm,
    ready_connection_name: Option<String>,
}

impl SampleStep {
    pub fn new(vm: SampleStepVm) -> Self {
        SampleStep {
            vm,
            ready_connection_name: None,
        }
    }

    crate::ui::setters! {
        pub ready_connection_name: Option<String>;
    }

    pub fn build(&self, dark: bool) -> El {
        let k = kit(dark);

        let ready = self.vm.status == SampleStatus::Ready || self.ready_connection_name.is_some();

        let (well_border, well_fill, well_ink) = if ready {
            (
                k.c.success.fg.alpha(0.25),
                k.c.success.fg.alpha(0.12),
                k.c.success.fg,
            )
        } else {
            (
                k.c.bg_accent.alpha(0.18),
                k.c.bg_accent.alpha(0.12),
                k.c.text_accent,
            )
        };

        let glyph = if ready {
            &ICON_CIRCLE_CHECK
        } else if self.vm.status == SampleStatus::Failed {
            &ICON_CONNECTIONS
        } else {
            &ICON_FLASK_CONICAL
        };
        let glyph_key = format!(
            "onboarding-sample-status-glyph-{}",
            if ready {
                "ready"
            } else if self.vm.status == SampleStatus::Failed {
                "failed"
            } else {
                "preparing"
            }
        );
        let mut glyph_el = icon(glyph, 18.0)
            .key(glyph_key)
            .color(well_ink);
        if !ready && self.vm.status != SampleStatus::Failed {
            glyph_el = glyph_el.looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0));
        }

        let mut text_col = col()
            .key("onboarding-sample-status-text")
            .grow(1.0)
            .min_w(0.0)
            .child(
                k.base_text(
                    match self.vm.status {
                        SampleStatus::Preparing => t("onboarding.s1.samplePreparing"),
                        SampleStatus::Failed => t("onboarding.s1.sampleFailed"),
                        SampleStatus::Ready => t("onboarding.s1.sampleReady"),
                    }
                    .to_owned(),
                    TextStyle::new(13.5, 600.0).tracking(-0.3375).lh(20.25),
                )
                .key("onboarding-sample-status-label"),
            )
            .child(
                text(t("onboarding.s1.sampleReadyDesc").to_owned())
                    .key("onboarding-sample-status-desc")
                    .fit_width()
                    .wrap()
                    .font(TextStyle::new(12.5, 400.0).lh(20.3125))
                    .mt(2.0)
                    .color(k.c.text_muted),
            );
        if !self.vm.sample_path.is_empty() {
            text_col = text_col.child(
                text(self.vm.sample_path.clone())
                    .key("onboarding-sample-path")
                    .font(TextStyle::new(11.5, 400.0).lh(17.25).mono())
                    .mt(4.0)
                    .truncate()
                    .color(k.c.text_muted)
                    .help(self.vm.sample_path.clone()),
            );
        }
        text_col = text_col.child(
            text(t("onboarding.s1.sampleConnection").replace("{name}", SAMPLE_CONNECTION_NAME))
                .key("onboarding-sample-connection")
                .font(TextStyle::new(11.5, 400.0).lh(17.25).mono())
                .mt(4.0)
                .color(k.c.text_muted),
        );
        if let Some(error) = &self.vm.error {
            text_col = text_col.child(
                text(error.clone())
                    .key("onboarding-sample-error")
                    .font(TextStyle::new(9.0, 400.0))
                    .mt(4.0)
                    .color(k.c.danger.fg),
            );
        }

        let card = row()
            .key("onboarding-sample-status")
            .w_full()
            .gap(12.0)
            .radius(k.radius.lg)
            .px(17.0)
            .py(17.0)
            .border(
                1.0,
                if ready {
                    k.c.success.fg.alpha(0.25)
                } else {
                    k.c.border_base
                },
            )
            .fill(if ready {
                k.c.success.fg.alpha(0.08)
            } else {
                k.c.surface_base
            })
            .child(
                rune::el()
                    .key("onboarding-sample-status-icon")
                    .size(36.0, 36.0)
                    .shrink()
                    .center()
                    .radius(8.0)
                    .border(1.0, well_border)
                    .fill(well_fill)
                    .child(glyph_el),
            )
            .child(text_col);

        col()
            .key("onboarding-step-s1-sample")
            .w_full()
            .max_w(STEP_MAX_W)
            .child(step_tag(&k, t("onboarding.s1.stepLabel")))
            .child(
                text(t("onboarding.s1.sampleTitle").to_owned())
                    .key("onboarding-step-s1-sample-title")
                    .font(TextStyle::new(25.0, 700.0).tracking(-0.625).lh(31.25))
                    .mb(10.0)
                    .color(k.c.text_base),
            )
            .child(
                text(t("onboarding.s1.sampleSubtitle").to_owned())
                    .key("onboarding-step-s1-sample-subtitle")
                    .font(TextStyle::new(13.5, 400.0).lh(22.275))
                    .min_w(0.0)
                    .max_w(SUBTITLE_MAX_W)
                    .wrap()
                    .mb(28.0)
                    .color(k.c.text_muted),
            )
            .child(card)
    }
}
