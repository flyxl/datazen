
use std::rc::Rc;

use crate::ui::prelude::*;
use datazen_ui_api::DiagnosisResult;
use rune::ScrollSpec;
use rune_kit::{IconButton, IconButtonVariant};

use crate::icons::{ICON_ARROW_DOWN_TO_LINE, ICON_SETTINGS, ICON_STETHOSCOPE, ICON_X};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

pub const BODY_MAX_HEIGHT: f32 = 200.0;

pub struct DiagnosisPanelState {
    pub diagnosis: Option<DiagnosisResult>,
    pub is_diagnosing: bool,
    pub diagnosis_error: Option<String>,
    pub is_configured: bool,
}

impl DiagnosisPanelState {
    pub fn new() -> Self {
        Self {
            diagnosis: None,
            is_diagnosing: false,
            diagnosis_error: None,
            is_configured: true,
        }
    }

    pub fn should_auto_diagnose(&self) -> bool {
        self.diagnosis.is_none() && !self.is_diagnosing && self.diagnosis_error.is_none()
    }
}

impl Default for DiagnosisPanelState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct DiagnosisPanel<'a, S: 'static> {
    state: &'a DiagnosisPanelState,
    can_diagnose: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for DiagnosisPanel<'_, S> {
        on_diagnose(&mut S);
        on_apply_sql(&mut S, &str);
        clear_diagnosis(&mut S);
        on_close(&mut S);
        on_open_settings(&mut S);
    }
}

impl<'a, S: 'static> DiagnosisPanel<'a, S> {
    pub fn new(state: &'a DiagnosisPanelState, can_diagnose: bool) -> Self {
        Self {
            state,
            can_diagnose,
            callbacks: Default::default(),
        }
    }

    pub fn build(self, dark: bool) -> El {
        if !self.state.is_configured {
            return self.unconfigured(dark);
        }
        self.configured(dark)
    }

    fn unconfigured(self, dark: bool) -> El {
        let k = kit(dark);

        let settings = button::small(
            t("settings.ai.goToConfigure").to_string(),
            ButtonVariant::Contrast,
        )
        .icon(&ICON_SETTINGS)
        .help(t("settings.ai.goToConfigure"))
        .build_keyed(&k, "diagnosis-panel-unconfigured-settings")
        .on_optional_press(&self.callbacks.on_open_settings);

        let notice = layout::control_group("diagnosis-panel-unconfigured-row", 8.0)
            .child(
                rune::icon(&ICON_STETHOSCOPE, 14.0)
                    .key("diagnosis-panel-unconfigured-icon")
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .child(
                typography::caption(k, t("common.aiNotConfigured"))
                    .key("diagnosis-panel-unconfigured-text"),
            )
            .child(settings);

        layout::full_column("diagnosis-panel-unconfigured")
            .items_stretch()
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .px(16.0)
            .py(12.0)
            .child(
                layout::full_row("diagnosis-panel-unconfigured-bar")
                    .items_center()
                    .justify_between()
                    .child(notice)
                    .child(self.close_control(&k, "diagnosis-panel-unconfigured-close")),
            )
    }

    fn configured(self, dark: bool) -> El {
        let k = kit(dark);

        let title = layout::control_group("diagnosis-panel-title", 8.0)
            .child(
                rune::icon(&ICON_STETHOSCOPE, 14.0)
                    .key("diagnosis-panel-title-icon")
                    .color(k.c.text_accent)
                    .a11y_hidden(),
            )
            .child(
                typography::strong_caption(k, t("diagnosis.title"))
                    .key("diagnosis-panel-title-text"),
            );

        let mut actions = layout::control_group("diagnosis-panel-header-actions", 6.0);
        if self.state.diagnosis.is_none() && !self.state.is_diagnosing {
            actions = actions.child(self.diagnose_button(&k));
        }
        actions = actions.child(self.close_control(&k, "diagnosis-panel-close"));

        let header = layout::full_row("diagnosis-panel-header")
            .items_center()
            .justify_between()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .px(12.0)
            .py(6.0)
            .child(title)
            .child(actions);

        layout::full_column("diagnosis-panel")
            .items_stretch()
            .border_sides([1.0, 0.0, 0.0, 0.0], k.alpha(k.c.bg_accent, 0.2))
            .fill(k.alpha(k.c.bg_accent, 0.05))
            .child(header)
            .child(self.body(&k))
    }

    fn diagnose_button(&self, k: &rune_kit::Kit) -> El {
        let mut button =
            button::small(t("diagnosis.diagnose").to_string(), ButtonVariant::Contrast)
                .icon(&ICON_STETHOSCOPE)
                .help(t("diagnosis.diagnose"))
                .build_keyed(k, "diagnosis-panel-diagnose");
        if self.can_diagnose {
            if let Some(on_diagnose) = &self.callbacks.on_diagnose {
                let on_diagnose = Rc::clone(on_diagnose);
                button = button.on_press(move |s: &mut S| on_diagnose(s));
            }
        }
        button
    }

    fn close_control(&self, k: &rune_kit::Kit, key: &'static str) -> El {
        let mut button = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(t("common.close"))
            .build_keyed(k, key);
        let clear = self.callbacks.clear_diagnosis.clone();
        let close = self.callbacks.on_close.clone();
        button = button.on_press(move |s: &mut S| {
            if let Some(clear) = &clear {
                clear(s);
            }
            if let Some(close) = &close {
                close(s);
            }
        });
        button
    }

    fn body(&self, k: &rune_kit::Kit) -> El {
        let mut body = layout::full_column("diagnosis-panel-body")
            .max_h(BODY_MAX_HEIGHT)
            .scroll(ScrollSpec::default())
            .px(12.0)
            .py(8.0)
            .items_stretch();

        if self.state.is_diagnosing {
            body = body.child(
                layout::control_group("diagnosis-panel-diagnosing", 8.0)
                    .py(12.0)
                    .child(
                        Spinner::new("diagnosis-panel-diagnosing-spinner")
                            .size(SpinnerSize::Lg)
                            .tone(SpinnerTone::Muted)
                            .label(t("diagnosis.diagnosing"))
                            .build(k.dark),
                    )
                    .child(
                        typography::caption(k, t("diagnosis.diagnosing"))
                            .key("diagnosis-panel-diagnosing-text"),
                    ),
            );
        }

        if let Some(error) = &self.state.diagnosis_error {
            body = body.child(
                k.error_text(error.clone(), k.ty.text_xsmall)
                    .key("diagnosis-panel-error")
                    .w_full()
                    .wrap()
                    .px(12.0)
                    .py(8.0)
                    .radius(k.radius.sm)
                    .border(1.0, k.alpha(k.c.danger.fg, 0.2))
                    .fill(k.alpha(k.c.danger.fg, 0.1)),
            );
        }

        body.push_some(self.state.diagnosis.as_ref(), |diagnosis| {
            self.result(k, diagnosis)
        });

        if self.state.diagnosis.is_none()
            && !self.state.is_diagnosing
            && self.state.diagnosis_error.is_none()
        {
            body = body.child(
                k.muted_text(t("diagnosis.diagnose"), k.ty.text_xsmall)
                    .key("diagnosis-panel-idle")
                    .py(8.0),
            );
        }
        body
    }

    fn result(&self, k: &rune_kit::Kit, diagnosis: &DiagnosisResult) -> El {
        let mut sections = layout::full_column("diagnosis-panel-result")
            .items_stretch()
            .gap(8.0);

        sections = sections
            .child(section_label(
                k,
                "diagnosis-panel-explanation-label",
                t("diagnosis.explanation"),
            ))
            .child(
                k.muted_text(diagnosis.explanation.clone(), k.ty.text_xsmall)
                    .key("diagnosis-panel-explanation-text")
                    .w_full()
                    .wrap(),
            );

        if !diagnosis.changes.is_empty() {
            let mut list = layout::full_column("diagnosis-panel-changes-list")
                .items_stretch()
                .pl(12.0);
            for (index, change) in diagnosis.changes.iter().enumerate() {
                list = list.child(
                    k.muted_text(change.clone(), k.ty.text_xsmall)
                        .key(format!("diagnosis-panel-change-{index}"))
                        .w_full()
                        .wrap(),
                );
            }
            sections = sections
                .child(section_label(
                    k,
                    "diagnosis-panel-changes-label",
                    t("diagnosis.changes"),
                ))
                .child(list);
        }

        if let Some(sql) = &diagnosis.suggested_sql {
            sections = sections
                .child(section_label(
                    k,
                    "diagnosis-panel-suggested-label",
                    t("diagnosis.suggestedSql"),
                ))
                .child(
                    text(sql.clone())
                        .key("diagnosis-panel-suggested-sql")
                        .w_full()
                        .px(8.0)
                        .py(8.0)
                        .radius(k.radius.sm)
                        .font(k.ty.mono)
                        .color(k.c.success.fg)
                        .border(1.0, k.c.border_base)
                        .fill(k.c.bg_base)
                        .wrap(),
                )
                .child(
                    row()
                        .key("diagnosis-panel-apply-row")
                        .mt(6.0)
                        .child(self.apply_button(k, sql)),
                );
        }
        sections
    }

    fn apply_button(&self, k: &rune_kit::Kit, sql: &str) -> El {
        let sql = sql.to_string();
        let mut button = button::small(
            t("diagnosis.applySuggested").to_string(),
            ButtonVariant::Contrast,
        )
        .icon(&ICON_ARROW_DOWN_TO_LINE)
        .help(t("diagnosis.applySuggested"))
        .build_keyed(k, "diagnosis-panel-apply");
        let apply = self.callbacks.on_apply_sql.clone();
        let clear = self.callbacks.clear_diagnosis.clone();
        let close = self.callbacks.on_close.clone();
        button = button.on_press(move |s: &mut S| {
            if let Some(apply) = &apply {
                apply(s, &sql);
            }
            if let Some(clear) = &clear {
                clear(s);
            }
            if let Some(close) = &close {
                close(s);
            }
        });
        button
    }
}

fn section_label(k: &rune_kit::Kit, key: &'static str, label: &str) -> El {
    k.muted_text(label.to_uppercase(), k.ty.small_medium)
        .key(key)
        .w_full()
        .mb(4.0)
}
