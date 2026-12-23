//! Confirmed, Query-only cleanup. Neither an absent host nor a failed
//! admission may fall through to Workflow or the legacy HistoryScope::All.
use chrono::{DateTime, Utc};
use datazen_ui_api::native_query_retention::{
    Choice, Error, Nonce, Outcome, Owner, Request, Surface,
};
use rune::{col, row, text, El, Key, KeyEvent, Mods, TextEdit};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{control, setting_row, AppState, Dialog, Section, CAPTION, LABEL, PRESETS};
use crate::{
    i18n::t,
    ui::{field::TextField, kit::kit},
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Days(u16),
    Custom,
    ClearAll,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Review { finite: bool },
    Confirm { count: u64 },
    Cancel,
}

#[derive(Clone, PartialEq)]
struct InFlight {
    owner: Owner,
    phase: Phase,
}

#[derive(Clone, PartialEq)]
struct Preview {
    owner: Owner,
    nonce: Nonce,
    cutoff: Option<String>,
    count: u64,
}

#[derive(Clone, PartialEq)]
struct DeferredCancel {
    owner: Owner,
    nonce: Nonce,
    one_retry: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Feedback {
    NoneFound,
    Removed(u64),
    InvalidDays,
    Busy,
    Stale,
    Unavailable,
}

#[derive(Clone, PartialEq)]
pub(crate) struct QueryRetention {
    selected: bool,
    mode: Mode,
    custom: TextEdit,
    epoch: u64,
    serial: u64,
    in_flight: Option<InFlight>,
    preview: Option<Preview>,
    deferred_cancel: Option<DeferredCancel>,
    feedback: Option<Feedback>,
}

impl Default for QueryRetention {
    fn default() -> Self {
        Self {
            selected: false,
            mode: Mode::Days(30),
            custom: TextEdit::new("30"),
            epoch: 0,
            serial: 0,
            in_flight: None,
            preview: None,
            deferred_cancel: None,
            feedback: None,
        }
    }
}

impl QueryRetention {
    fn scope_locked(&self) -> bool {
        self.in_flight.is_some() || self.preview.is_some()
    }
    fn locked(&self) -> bool {
        self.scope_locked() || self.deferred_cancel.is_some()
    }
    fn choice(&self) -> Option<Choice> {
        match self.mode {
            Mode::Days(days @ (7 | 30 | 90)) => Some(Choice::Days(days)),
            Mode::Custom => self.custom_value().map(Choice::Days),
            Mode::ClearAll => Some(Choice::ClearAll),
            Mode::Days(_) => None,
        }
    }
    fn custom_value(&self) -> Option<u16> {
        let text = self.custom.text.trim();
        if !text.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        text.parse::<u16>()
            .ok()
            .filter(|days| (1..=365).contains(days))
    }
}

fn is_current(state: &AppState) -> bool {
    state.active == Section::Settings && state.settings_section() == "behavior" && selected(state)
}

fn error_feedback(error: Error) -> Feedback {
    match error {
        Error::Busy => Feedback::Busy,
        Error::Stale => Feedback::Stale,
        _ => Feedback::Unavailable,
    }
}

impl AppState {
    fn dispatch_query_retention(
        &mut self,
        owner: Owner,
        phase: Phase,
        request: Request,
        visible: bool,
    ) {
        let form = &mut self.settings_content.query_retention;
        if form.in_flight.is_some() {
            return;
        }
        match self.desktop.begin_native_query_retention(owner, request) {
            Ok(()) => form.in_flight = Some(InFlight { owner, phase }),
            Err(error) if visible => form.feedback = Some(error_feedback(error)),
            Err(_) => {}
        }
    }

    fn cancel_review(&mut self, owner: Owner, nonce: Nonce) {
        let form = &mut self.settings_content.query_retention;
        if form.deferred_cancel.is_some() {
            return;
        }
        form.deferred_cancel = Some(DeferredCancel {
            owner,
            nonce,
            one_retry: false,
        });
        self.send_cancel(true);
    }

    fn send_cancel(&mut self, allow_one_busy_retry: bool) -> bool {
        if !self.desktop.supports_native_query_retention() {
            return false;
        }
        let form = &mut self.settings_content.query_retention;
        if form.in_flight.is_some() {
            return false;
        }
        let Some(cancel) = form.deferred_cancel.as_mut() else {
            return false;
        };
        cancel.one_retry = false;
        let owner = cancel.owner;
        match self.desktop.begin_native_query_retention(
            owner,
            Request::Cancel {
                nonce: Some(cancel.nonce.clone()),
            },
        ) {
            Ok(()) => {
                form.in_flight = Some(InFlight {
                    owner,
                    phase: Phase::Cancel,
                })
            }
            // Only a known non-admission Busy may receive one background
            // retry, and only when the real query cleanup route is mounted.
            Err(Error::Busy) => cancel.one_retry = allow_one_busy_retry,
            Err(_) => {}
        }
        true
    }

    pub(crate) fn retire_query_retention(&mut self) {
        let form = &mut self.settings_content.query_retention;
        let preview = form.preview.take();
        let in_flight = form.in_flight.take();
        let deferred_cancel = form.deferred_cancel.take();
        *form = QueryRetention {
            epoch: form.epoch.saturating_add(1),
            serial: form.serial,
            in_flight,
            deferred_cancel,
            ..QueryRetention::default()
        };
        if let Some(preview) = preview {
            self.cancel_review(preview.owner, preview.nonce);
        }
        // An in-flight Review is drained first, then its exact nonce is
        // canceled. An admitted Confirm is never interpreted as retractable.
    }

    pub(crate) fn tick_query_retention_focus(&mut self) -> bool {
        if !is_current(self) {
            return false;
        }
        let form = &mut self.settings_content.query_retention;
        if !form.custom.focused || form.mode == Mode::Custom || form.locked() {
            return false;
        }
        form.mode = Mode::Custom;
        form.feedback = None;
        true
    }

    pub(crate) fn poll_query_retention(&mut self) -> bool {
        let retry_cancel = is_current(self)
            && self
                .settings_content
                .query_retention
                .deferred_cancel
                .as_ref()
                .is_some_and(|cancel| cancel.one_retry);
        let changed = retry_cancel && self.send_cancel(false);
        let Some(delivery) = self.desktop.poll_native_query_retention(Surface::Settings) else {
            return changed;
        };
        let form = &mut self.settings_content.query_retention;
        if !form
            .in_flight
            .as_ref()
            .is_some_and(|flight| flight.owner == delivery.owner)
        {
            return changed;
        }
        let flight = form.in_flight.take().expect("matched exact receipt");
        let visible =
            is_current(self) && flight.owner.epoch == self.settings_content.query_retention.epoch;
        let form = &mut self.settings_content.query_retention;
        match (flight.phase, delivery.result) {
            (
                Phase::Review { finite },
                Ok(Outcome::Reviewed {
                    nonce,
                    cutoff_utc,
                    count,
                }),
            ) => {
                let valid_cut = if finite {
                    cutoff_utc
                        .as_deref()
                        .and_then(|cut| DateTime::parse_from_rfc3339(cut).ok())
                        .is_some_and(|cut| cut.offset().local_minus_utc() == 0)
                } else {
                    cutoff_utc.is_none()
                };
                if let Some(nonce) = nonce {
                    if visible && valid_cut && count > 0 {
                        form.preview = Some(Preview {
                            owner: flight.owner,
                            nonce,
                            cutoff: cutoff_utc,
                            count,
                        });
                    } else {
                        if visible {
                            form.feedback = Some(Feedback::Unavailable);
                        }
                        self.cancel_review(flight.owner, nonce);
                    }
                } else if visible {
                    form.feedback = Some(if valid_cut && count == 0 {
                        Feedback::NoneFound
                    } else {
                        Feedback::Unavailable
                    });
                }
            }
            (Phase::Confirm { count }, Ok(Outcome::Committed { count: exact })) if visible => {
                form.feedback = Some(if count == exact {
                    Feedback::Removed(exact)
                } else {
                    Feedback::Unavailable
                });
            }
            (Phase::Cancel, Ok(Outcome::Canceled) | Err(Error::Stale)) => {
                if form
                    .deferred_cancel
                    .as_ref()
                    .is_some_and(|cancel| cancel.owner == flight.owner)
                {
                    form.deferred_cancel = None;
                }
            }
            (Phase::Cancel, _) => {} // Keep exact intent for explicit retry; never reopen consent.
            (_, Err(error)) if visible => form.feedback = Some(error_feedback(error)),
            (_, Ok(_)) if visible => form.feedback = Some(Feedback::Unavailable),
            _ => {}
        }
        // Global Query History is not mounted here. Its next real Workspace
        // open re-reads the host; no cache edits, navigating away, or focus Tx.
        true
    }
}

fn ask(state: &mut AppState, epoch: u64) {
    if !is_current(state) {
        return;
    }
    let form = &mut state.settings_content.query_retention;
    if form.epoch != epoch || form.locked() {
        return;
    }
    let Some(choice) = form.choice() else {
        form.feedback = Some(Feedback::InvalidDays);
        return;
    };
    let Some(serial) = form.serial.checked_add(1).filter(|_| epoch != u64::MAX) else {
        form.feedback = Some(Feedback::Unavailable);
        return;
    };
    form.serial = serial;
    form.feedback = None;
    let owner = Owner {
        surface: Surface::Settings,
        epoch,
        operation_serial: serial,
    };
    let finite = matches!(&choice, Choice::Days(_));
    state.dispatch_query_retention(
        owner,
        Phase::Review { finite },
        Request::Review { choice },
        true,
    );
}

fn answer(state: &mut AppState, owner: Owner, yes: bool) {
    if !is_current(state) {
        return;
    }
    let form = &mut state.settings_content.query_retention;
    if form.epoch != owner.epoch
        || form.in_flight.is_some()
        || !form
            .preview
            .as_ref()
            .is_some_and(|preview| preview.owner == owner)
    {
        return;
    }
    let preview = form.preview.take().expect("matched exact review");
    if yes {
        state.dispatch_query_retention(
            owner,
            Phase::Confirm {
                count: preview.count,
            },
            Request::Confirm {
                nonce: preview.nonce.clone(),
            },
            true,
        );
        if state.settings_content.query_retention.in_flight.is_none() {
            // Definite non-admission only: release the old nonce; no automatic
            // retry of Confirm, and any next deletion needs a new review.
            state.cancel_review(owner, preview.nonce);
        }
    } else {
        state.cancel_review(owner, preview.nonce);
    }
}

fn change(state: &mut AppState, epoch: u64, mode: Mode) {
    if !is_current(state) {
        return;
    }
    let form = &mut state.settings_content.query_retention;
    if form.epoch == epoch && !form.locked() {
        form.mode = mode;
        form.feedback = None;
    }
}

fn step_custom_on_key(state: &mut AppState, epoch: u64, event: &KeyEvent) -> bool {
    if event.mods != Mods::default() || !is_current(state) {
        return false;
    }
    let increment = match event.key {
        Key::Up => true,
        Key::Down => false,
        _ => return false,
    };
    let form = &mut state.settings_content.query_retention;
    if form.epoch != epoch || form.locked() || form.custom.is_composing() {
        return false;
    }
    let Some(days) = form.custom_value() else {
        return false;
    };
    let stepped = if increment {
        (days + 1).min(365)
    } else {
        (days - 1).max(1)
    };
    let value = stepped.to_string();
    if form.custom.text != value {
        let len = form.custom.text.len();
        form.custom.set_selection(0, len);
        form.custom.insert(&value);
    }
    form.mode = Mode::Custom;
    form.feedback = None;
    true
}

pub(super) fn selected(state: &AppState) -> bool {
    state.desktop.supports_native_query_retention()
        && !super::combined_live::selected(state)
        && (state.settings_content.query_retention.selected
            || !state.desktop.supports_native_workflow_retention())
}

pub(super) fn scope_locked(state: &AppState) -> bool {
    state.settings_content.query_retention.scope_locked()
}

pub(super) fn select_scope(state: &mut AppState, query: bool) {
    state.settings_content.query_retention.selected = query;
}

pub(super) fn scope_switch(state: &AppState, k: &Kit, workflow_confirmation: bool) -> El {
    let form = &state.settings_content.query_retention;
    let epoch = form.epoch;
    let locked = form.scope_locked() || workflow_confirmation;
    let choice = |query, label, key| {
        rune_kit::RadioItem::new(label, form.selected == query)
            .disabled(locked)
            .on_select(move |s: &mut AppState| {
                if s.active != Section::Settings
                    || s.settings_section() != "behavior"
                    || !s.desktop.supports_native_query_retention()
                    || s.settings_content.query_retention.epoch != epoch
                    || s.settings_content.query_retention.scope_locked()
                    || s.settings_content.workflow_retention.pending.is_some()
                    || s.settings_content.query_retention.selected == query
                {
                    return;
                }
                s.retire_query_retention();
                s.settings_content.workflow_retention.retire();
                s.settings_content.query_retention.selected = query;
            })
            .build(k)
            .key(key)
    };
    row()
        .key("data-cleanup-scope-picker")
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .child(choice(
            false,
            t("settings.dataCleanup.scopeWorkflow"),
            "data-cleanup-choose-workflow",
        ))
        .child(choice(
            true,
            t("settings.dataCleanup.scopeQuery"),
            "data-cleanup-choose-query",
        ))
}

pub(super) fn view(state: &AppState, dark: bool, scope_row: Option<El>) -> El {
    let k = kit(dark);
    let mut hints = Vec::new();
    let form = &state.settings_content.query_retention;
    let epoch = form.epoch;
    let busy = form.locked();
    let mut presets = row().gap(8.0).w_full().flex_wrap();
    for (days, label) in PRESETS {
        let days = days as u16;
        presets = presets.child(
            Button::new(t(label))
                .variant(if form.mode == Mode::Days(days) {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Neutral
                })
                .disabled(busy)
                .on_press(move |s: &mut AppState| change(s, epoch, Mode::Days(days)))
                .build(k)
                .key(format!("data-cleanup-query-preset-{days}")),
        );
    }
    let custom_label = t("settings.dataCleanup.customDays");
    let input = TextField::new("data-cleanup-query-custom-days", &form.custom)
        .height(36.0)
        .width(96.0)
        .label(custom_label)
        .disabled(busy)
        .on_edit(|s: &mut AppState| &mut s.settings_content.query_retention.custom)
        .on_change(move |s: &mut AppState, _| change(s, epoch, Mode::Custom))
        .on_key(move |s: &mut AppState, event, _| step_custom_on_key(s, epoch, event))
        .build(dark);
    let custom = setting_row(
        k,
        &mut hints,
        "data-cleanup-query-custom-row".into(),
        custom_label,
        Some(t("settings.nativeQueryRetention.days")),
        input,
    );
    let clear = rune_kit::RadioItem::new(
        t("settings.dataCleanup.clearAll"),
        form.mode == Mode::ClearAll,
    )
    .disabled(busy)
    .on_select(move |s: &mut AppState| change(s, epoch, Mode::ClearAll))
    .build(k)
    .key("data-cleanup-query-clear-all");
    let review = Button::new(t("settings.nativeQueryRetention.review"))
        .variant(ButtonVariant::Submit)
        .disabled(busy)
        .on_press(move |s: &mut AppState| ask(s, epoch))
        .build(k)
        .key("data-cleanup-query-review");
    let mut result = row().w_full().gap(12.0).center_y().child(review);
    if let Some(cancel) = form
        .deferred_cancel
        .as_ref()
        .filter(|_| form.in_flight.is_none())
    {
        let owner = cancel.owner;
        result = result.child(
            Button::new(t("settings.nativeQueryRetention.retryCancel"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut AppState| {
                    if is_current(s)
                        && s.settings_content.query_retention.epoch == epoch
                        && s.settings_content
                            .query_retention
                            .deferred_cancel
                            .as_ref()
                            .is_some_and(|cancel| cancel.owner == owner)
                    {
                        s.send_cancel(false);
                    }
                })
                .build(k)
                .key("data-cleanup-query-retry-cancel"),
        );
    }
    let feedback = if let Some(flight) = form.in_flight.as_ref().filter(|f| f.owner.epoch == epoch)
    {
        let key = match flight.phase {
            Phase::Review { .. } => "settings.nativeQueryRetention.reviewing",
            Phase::Confirm { .. } => "settings.nativeQueryRetention.removing",
            Phase::Cancel => "settings.nativeQueryRetention.canceling",
        };
        Some((t(key).to_owned(), k.c.text_muted))
    } else if form.deferred_cancel.is_some() && form.in_flight.is_none() {
        Some((
            t("settings.nativeQueryRetention.cancelAdmissionFailed").to_owned(),
            k.c.danger.fg,
        ))
    } else {
        form.feedback.map(|feedback| match feedback {
            Feedback::NoneFound => (
                t("settings.nativeQueryRetention.none").to_owned(),
                k.c.text_muted,
            ),
            Feedback::Removed(count) => (
                t("settings.dataCleanup.success").replace("{count}", &count.to_string()),
                k.c.success.fg,
            ),
            failure => (
                t(match failure {
                    Feedback::InvalidDays => "settings.nativeQueryRetention.days",
                    Feedback::Busy => "settings.nativeQueryRetention.busy",
                    Feedback::Stale => "settings.nativeQueryRetention.stale",
                    _ => "settings.nativeQueryRetention.unavailable",
                })
                .to_owned(),
                k.c.danger.fg,
            ),
        })
    };
    if let Some((message, ink)) = feedback {
        result = result.child(
            text(message)
                .key("data-cleanup-query-status")
                .role("status")
                .font(CAPTION)
                .color(ink)
                .min_w(0.0)
                .shrink()
                .wrap(),
        );
    }
    col()
        .key("data-cleanup-query-section")
        .w_full()
        .gap(16.0)
        .padding(17.0)
        .radius(k.radius.md)
        .border(1.0, k.c.border_base)
        .fill(k.c.surface_weak)
        .child(
            text(t("settings.nativeQueryRetention.scope"))
                .font(LABEL)
                .color(k.c.text_base),
        )
        .children(scope_row)
        .child(presets)
        .child(custom)
        .child(clear)
        .child(result)
        .children(hints)
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !is_current(state) {
        return;
    }
    let Some(preview) = &state.settings_content.query_retention.preview else {
        return;
    };
    let owner = preview.owner;
    let k = kit(dark);
    let message = match &preview.cutoff {
        Some(cutoff) => {
            t("settings.nativeQueryRetention.confirmBefore").replace("{cutoff}", cutoff)
        }
        None => t("settings.nativeQueryRetention.confirmAll").to_owned(),
    }
    .replace("{count}", &preview.count.to_string());
    Dialog::new(
        "data-cleanup-query-confirm",
        t("settings.dataCleanup.confirmTitle"),
    )
    .open(true)
    .open_epoch(owner.operation_serial)
    .width(super::CLEANUP_CONFIRM_WIDTH)
    .fit()
    .body_max_height(180.0)
    .on_close(move |s: &mut AppState| answer(s, owner, false))
    .child(
        text(message)
            .key("data-cleanup-query-confirm-message")
            .font(LABEL)
            .color(k.c.text_muted)
            .w_full()
            .wrap(),
    )
    .footer(control(
        k,
        "data-cleanup-query-cancel",
        t("common.cancel"),
        ButtonVariant::Ghost,
        move |s: &mut AppState| answer(s, owner, false),
    ))
    .footer(control(
        k,
        "data-cleanup-query-accept",
        t("settings.nativeQueryRetention.delete"),
        ButtonVariant::Danger,
        move |s: &mut AppState| answer(s, owner, true),
    ))
    .build(k, layer);
}
