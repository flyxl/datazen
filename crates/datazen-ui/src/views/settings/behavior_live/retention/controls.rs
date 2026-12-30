use super::super::{control, setting_row, Dialog, CAPTION, CLEANUP_CONFIRM_WIDTH, LABEL, PRESETS};
use super::{AppState, Feedback, Mode, Phase, Scope, StoreResult, Surface, CANCEL, REVIEW};
use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;
use crate::{
    i18n::t,
    ui::{dialog::focused_enter, field::TextField, kit::kit},
};
use rune::{col, row, El};
use rune_kit::ButtonVariant;

// Both sets of existing localization keys are static, including the fallback text.
macro_rules! label {
    ($scope:expr,$name:literal) => {
        match $scope {
            Scope::Query => t(concat!("settings.nativeQueryRetention.", $name)),
            Scope::Combined => t(concat!("settings.nativeCombinedRetention.", $name)),
        }
    };
}

impl Scope {
    pub(in super::super) fn view(self, state: &AppState, dark: bool, scope_row: Option<El>) -> El {
        let k = kit(dark);
        let mut hints = Vec::new();
        let form = self.form(state);
        let prefix = match self {
            Self::Query => "data-cleanup-query",
            Self::Combined => "data-cleanup-both",
        };
        let review_key = match self {
            Self::Query => "data-cleanup-query-review",
            Self::Combined => REVIEW,
        };
        let epoch = form.epoch;
        let busy = form.locked();
        let mut presets = row().gap(8.0).w_full().flex_wrap();
        for (days, label) in PRESETS {
            let days = days as u16;
            presets = presets.child(
                button::regular(
                    t(label),
                    if form.mode == Mode::Days(days) {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Neutral
                    },
                )
                .disabled(busy)
                .on_press(move |s: &mut AppState| self.change(s, epoch, Mode::Days(days)))
                .build_keyed(k, format!("{prefix}-preset-{days}")),
            );
        }
        let custom_label = t("settings.dataCleanup.customDays");
        let input = TextField::new(format!("{prefix}-custom-days"), &form.custom)
            .height(36.0)
            .width(96.0)
            .label(custom_label)
            .disabled(busy)
            .on_edit(move |s: &mut AppState| &mut self.form_mut(s).custom)
            .on_change(move |s: &mut AppState, _| self.change(s, epoch, Mode::Custom))
            .on_key(move |s: &mut AppState, event, _| self.step_custom_on_key(s, epoch, event))
            .build(dark);
        let custom = setting_row(
            k,
            &mut hints,
            format!("{prefix}-custom-row"),
            custom_label,
            Some(label!(self, "days")),
            input,
        );
        let clear = rune_kit::RadioItem::new(
            t("settings.dataCleanup.clearAll"),
            form.mode == Mode::ClearAll,
        )
        .disabled(busy)
        .on_select(move |s: &mut AppState| self.change(s, epoch, Mode::ClearAll))
        .build(k)
        .key(format!("{prefix}-clear-all"));
        let review = button::regular(label!(self, "review"), ButtonVariant::Submit)
            .disabled(busy)
            .on_press(move |s: &mut AppState| self.ask(s, epoch))
            .build_keyed(k, review_key);
        let review = if busy || self == Self::Query {
            review
        } else {
            focused_enter(review, REVIEW.to_owned(), move |s, _| self.ask(s, epoch))
        };
        let mut result = row().w_full().gap(12.0).center_y().child(review);
        if let Some(cancel) = form
            .deferred_cancel
            .as_ref()
            .filter(|_| form.in_flight.is_none())
        {
            let owner = cancel.owner;
            result = result.child(
                button::regular(label!(self, "retryCancel"), ButtonVariant::Neutral)
                    .on_press(move |s: &mut AppState| {
                        let form = self.form(s);
                        if self.current(s)
                            && form.epoch == epoch
                            && form
                                .deferred_cancel
                                .as_ref()
                                .is_some_and(|cancel| cancel.owner == owner)
                        {
                            self.send_cancel(s, false);
                        }
                    })
                    .build_keyed(k, format!("{prefix}-retry-cancel")),
            );
        }
        let feedback = if let Some(flight) = form
            .in_flight
            .as_ref()
            .filter(|f| f.owner.surface == Surface::Settings && f.owner.epoch == epoch)
        {
            let message = match flight.phase {
                Phase::Review { .. } => label!(self, "reviewing"),
                Phase::Confirm { .. } => label!(self, "removing"),
                Phase::Cancel => label!(self, "canceling"),
            };
            Some((message.to_owned(), k.c.text_muted))
        } else if form.deferred_cancel.is_some() && form.in_flight.is_none() {
            Some((
                label!(self, "cancelAdmissionFailed").to_owned(),
                k.c.danger.fg,
            ))
        } else {
            form.feedback.and_then(|feedback| {
                let failure = match feedback {
                    Feedback::Completed(..) => return None,
                    Feedback::NoneFound => {
                        return Some((label!(self, "none").to_owned(), k.c.text_muted))
                    }
                    Feedback::Removed(count) => {
                        return Some((
                            t("settings.dataCleanup.success")
                                .replace("{count}", &count.to_string()),
                            k.c.success.fg,
                        ))
                    }
                    Feedback::InvalidDays => label!(self, "days"),
                    Feedback::Busy => label!(self, "busy"),
                    Feedback::Stale => label!(self, "stale"),
                    Feedback::Unavailable => label!(self, "unavailable"),
                };
                Some((failure.to_owned(), k.c.danger.fg))
            })
        };
        if let Some((message, ink)) = feedback {
            result = result.child(
                styled_text(message, CAPTION, ink)
                    .key(format!("{prefix}-status"))
                    .role("status")
                    .min_w(0.0)
                    .shrink()
                    .wrap(),
            );
        }
        let results = match form.feedback {
            Some(Feedback::Completed(query, workflow)) => {
                let outcome = |scope: &str, result, key| {
                    let (copy, ink) = match result {
                        StoreResult::Committed(count) => (
                            t("settings.nativeCombinedRetention.committed")
                                .replace("{count}", &count.to_string()),
                            k.c.success.fg,
                        ),
                        StoreResult::Failed => (
                            t("settings.nativeCombinedRetention.failed").to_owned(),
                            k.c.danger.fg,
                        ),
                        StoreResult::NotAttempted => (
                            t("settings.nativeCombinedRetention.notAttempted").to_owned(),
                            k.c.text_muted,
                        ),
                    };
                    styled_text(format!("{scope}: {copy}"), CAPTION, ink)
                        .key(key)
                        .role("status")
                        .w_full()
                        .wrap()
                };
                Some(
                    col()
                        .gap(6.0)
                        .w_full()
                        .child(outcome(
                            t("settings.dataCleanup.scopeQuery"),
                            query,
                            "data-cleanup-both-query-result",
                        ))
                        .child(outcome(
                            t("settings.dataCleanup.scopeWorkflow"),
                            workflow,
                            "data-cleanup-both-workflow-result",
                        )),
                )
            }
            _ => None,
        };
        crate::ui::layout::stack(format!("{prefix}-section"), 16.0)
            .padding(17.0)
            .framed(k, k.radius.md, k.c.surface_weak)
            .child(k.base_text(label!(self, "scope"), LABEL))
            .children(scope_row)
            .child(presets)
            .child(custom)
            .child(clear)
            .child(result)
            .children(results)
            .children(hints)
    }

    pub(in super::super) fn mount(self, state: &AppState, dark: bool, layer: &mut Vec<El>) {
        if !self.current(state) {
            return;
        }
        let Some(preview) = &self.form(state).preview else {
            return;
        };
        let owner = preview.owner;
        let k = kit(dark);
        let message = match &preview.cutoff {
            Some(cutoff) => label!(self, "confirmBefore").replace("{cutoff}", cutoff),
            None => label!(self, "confirmAll").to_owned(),
        };
        match self {
            Self::Query => {
                let message = message.replace("{count}", &preview.query_count.to_string());
                Dialog::new(
                    "data-cleanup-query-confirm",
                    t("settings.dataCleanup.confirmTitle"),
                )
                .open(true)
                .open_epoch(owner.operation_serial)
                .width(CLEANUP_CONFIRM_WIDTH)
                .fit()
                .body_max_height(180.0)
                .on_close(move |s: &mut AppState| self.answer(s, owner, false, None))
                .child(
                    k.muted_text(message, LABEL)
                        .key("data-cleanup-query-confirm-message")
                        .w_full()
                        .wrap(),
                )
                .footer(control(
                    k,
                    "data-cleanup-query-cancel",
                    t("common.cancel"),
                    ButtonVariant::Ghost,
                    move |s: &mut AppState| self.answer(s, owner, false, None),
                ))
                .footer(control(
                    k,
                    "data-cleanup-query-accept",
                    t("settings.nativeQueryRetention.delete"),
                    ButtonVariant::Danger,
                    move |s: &mut AppState| self.answer(s, owner, true, None),
                ))
                .build(k, layer);
            }
            Self::Combined => {
                let message = message
                    .replace("{query}", &preview.query_count.to_string())
                    .replace("{workflow}", &preview.workflow_count.to_string());
                let cancel = button::small(t("common.cancel"), ButtonVariant::Ghost)
                    .on_press_tx(move |s: &mut AppState, tx| self.answer(s, owner, false, Some(tx)))
                    .build_keyed(k, CANCEL)
                    .h(32.0);
                Dialog::new(
                    "data-cleanup-both-confirm",
                    t("settings.dataCleanup.confirmTitle"),
                )
                .open(true)
                .open_epoch(owner.operation_serial)
                .width(CLEANUP_CONFIRM_WIDTH)
                .fit()
                .body_max_height(180.0)
                .on_close_tx(move |s: &mut AppState, tx| self.answer(s, owner, false, Some(tx)))
                .child(
                    k.muted_text(message, LABEL)
                        .key("data-cleanup-both-confirm-message")
                        .w_full()
                        .wrap(),
                )
                .footer(cancel)
                .footer(control(
                    k,
                    "data-cleanup-both-accept",
                    t("settings.nativeCombinedRetention.delete"),
                    ButtonVariant::Danger,
                    move |s: &mut AppState| self.answer(s, owner, true, None),
                ))
                .build(k, layer);
            }
        }
    }
}
