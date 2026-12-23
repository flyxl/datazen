//! Dedicated combined history cleanup. One reviewed consent authorizes two
//! scoped outcomes; receipt can be partial, and nothing retries Confirm.
use chrono::{DateTime, Utc};
use datazen_ui_api::native_combined_retention::{
    Choice, Error, Nonce, Outcome, Owner, Request, ScopeResult,
};
use datazen_ui_api::native_query_retention::Surface;
use rune::{col, row, text, El, Key, KeyEvent, Mods, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::{control, setting_row, AppState, Dialog, Section, CAPTION, LABEL, PRESETS};
use crate::{
    i18n::t,
    ui::{dialog::focused_enter, field::TextField, kit::kit, toggle::Checkbox},
};

const REVIEW: &str = "data-cleanup-both-review";
const CANCEL: &str = "data-cleanup-both-cancel";
const CLOSE: &str = "data-cleanup-both-confirm-close";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Days(u16),
    Custom,
    ClearAll,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Review { finite: bool },
    Confirm,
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
    query_count: u64,
    workflow_count: u64,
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
    Completed(StoreResult, StoreResult),
    InvalidDays,
    Busy,
    Stale,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq)]
enum StoreResult {
    Committed(u64),
    Failed,
    NotAttempted,
}

impl From<ScopeResult> for StoreResult {
    fn from(value: ScopeResult) -> Self {
        match value {
            ScopeResult::Committed(count) => Self::Committed(count),
            ScopeResult::Failed(_) => Self::Failed,
            ScopeResult::NotAttempted => Self::NotAttempted,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct CombinedRetention {
    explicit_workflow_scope: bool,
    selected: bool,
    mode: Mode,
    custom: TextEdit,
    epoch: u64,
    serial: u64,
    in_flight: Option<InFlight>,
    preview: Option<Preview>,
    deferred_cancel: Option<DeferredCancel>,
    dismissed_focus: Option<(Owner, bool)>,
    feedback: Option<Feedback>,
}

impl Default for CombinedRetention {
    fn default() -> Self {
        Self {
            explicit_workflow_scope: false,
            selected: false,
            mode: Mode::Days(30),
            custom: TextEdit::new("30"),
            epoch: 0,
            serial: 0,
            in_flight: None,
            preview: None,
            deferred_cancel: None,
            dismissed_focus: None,
            feedback: None,
        }
    }
}

impl CombinedRetention {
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
    fn dispatch_combined_retention(
        &mut self,
        owner: Owner,
        phase: Phase,
        request: Request,
        visible: bool,
    ) {
        let form = &mut self.settings_content.combined_retention;
        if form.in_flight.is_some() {
            return;
        }
        match self.desktop.begin_native_combined_retention(owner, request) {
            Ok(()) => form.in_flight = Some(InFlight { owner, phase }),
            Err(error) if visible => form.feedback = Some(error_feedback(error)),
            Err(_) => {}
        }
    }

    fn cancel_combined_review(&mut self, owner: Owner, nonce: Nonce) {
        let form = &mut self.settings_content.combined_retention;
        if form.deferred_cancel.is_some() {
            return;
        }
        form.deferred_cancel = Some(DeferredCancel {
            owner,
            nonce,
            one_retry: false,
        });
        self.send_combined_cancel(true);
    }

    fn send_combined_cancel(&mut self, allow_one_busy_retry: bool) -> bool {
        if !self.desktop.supports_native_combined_retention() {
            return false;
        }
        let form = &mut self.settings_content.combined_retention;
        if form.in_flight.is_some() {
            return false;
        }
        let Some(cancel) = form.deferred_cancel.as_mut() else {
            return false;
        };
        cancel.one_retry = false;
        let owner = cancel.owner;
        match self.desktop.begin_native_combined_retention(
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
            // retry, and only when the real combined cleanup route is mounted.
            Err(Error::Busy) => cancel.one_retry = allow_one_busy_retry,
            Err(_) => {}
        }
        true
    }

    pub(crate) fn retire_combined_retention(&mut self) {
        let form = &mut self.settings_content.combined_retention;
        let preview = form.preview.take();
        let in_flight = form.in_flight.take();
        let deferred_cancel = form.deferred_cancel.take();
        *form = CombinedRetention {
            epoch: form.epoch.saturating_add(1),
            serial: form.serial,
            in_flight,
            deferred_cancel,
            ..CombinedRetention::default()
        };
        if let Some(preview) = preview {
            self.cancel_combined_review(preview.owner, preview.nonce);
        }
        // An in-flight Review is drained first, then its exact nonce is
        // canceled. An admitted Confirm is never interpreted as retractable.
    }

    pub(crate) fn tick_combined_retention_focus(&mut self) -> bool {
        if !is_current(self) {
            return false;
        }
        let form = &mut self.settings_content.combined_retention;
        if !form.custom.focused || form.mode == Mode::Custom || form.locked() {
            return false;
        }
        form.mode = Mode::Custom;
        form.feedback = None;
        true
    }

    pub(crate) fn restore_combined_retention_focus(&mut self, tx: &mut Tx) -> bool {
        let visible = is_current(self);
        let form = &mut self.settings_content.combined_retention;
        let Some((owner, ring)) = form.dismissed_focus else {
            return false;
        };
        if !visible
            || owner.epoch != form.epoch
            || owner.operation_serial != form.serial
            || !matches!(tx.focused(), None | Some(CANCEL | CLOSE | REVIEW))
        {
            form.dismissed_focus = None;
            return false;
        }
        // Review is disabled until the exact cancellation is drained. Asking
        // during dismissal alone would focus a disabled/old presentation.
        if form.locked() {
            return false;
        }
        form.dismissed_focus = None;
        tx.focus(REVIEW, ring);
        true
    }

    pub(crate) fn poll_combined_retention(&mut self) -> bool {
        let retry_cancel = is_current(self)
            && self
                .settings_content
                .combined_retention
                .deferred_cancel
                .as_ref()
                .is_some_and(|cancel| cancel.one_retry);
        let changed = retry_cancel && self.send_combined_cancel(false);
        let Some(delivery) = self.desktop.poll_native_combined_retention() else {
            return changed;
        };
        let form = &mut self.settings_content.combined_retention;
        if !form
            .in_flight
            .as_ref()
            .is_some_and(|flight| flight.owner == delivery.owner)
        {
            return changed;
        }
        let flight = form.in_flight.take().expect("matched exact receipt");
        let visible = is_current(self)
            && flight.owner.surface == Surface::Settings
            && flight.owner.epoch == self.settings_content.combined_retention.epoch;
        let form = &mut self.settings_content.combined_retention;
        match (flight.phase, delivery.result) {
            (
                Phase::Review { finite },
                Ok(Outcome::Reviewed {
                    nonce,
                    cutoff_utc,
                    query_count,
                    workflow_count,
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
                    if visible && valid_cut && (query_count > 0 || workflow_count > 0) {
                        form.preview = Some(Preview {
                            owner: flight.owner,
                            nonce,
                            cutoff: cutoff_utc,
                            query_count,
                            workflow_count,
                        });
                    } else {
                        if visible {
                            form.feedback = Some(Feedback::Unavailable);
                        }
                        self.cancel_combined_review(flight.owner, nonce);
                    }
                } else if visible {
                    form.feedback = Some(if valid_cut && query_count == 0 && workflow_count == 0 {
                        Feedback::NoneFound
                    } else {
                        Feedback::Unavailable
                    });
                }
            }
            (Phase::Confirm, Ok(Outcome::Completed { query, workflow })) if visible => {
                form.feedback = Some(Feedback::Completed(query.into(), workflow.into()));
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
        // Neither history view is on this route. Their ordinary loads
        // read the corresponding real committed store.
        true
    }
}

fn ask(state: &mut AppState, epoch: u64) {
    if !is_current(state) {
        return;
    }
    let form = &mut state.settings_content.combined_retention;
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
    state.dispatch_combined_retention(
        owner,
        Phase::Review { finite },
        Request::Review { choice },
        true,
    );
}

fn answer(state: &mut AppState, owner: Owner, yes: bool, tx: Option<&mut Tx>) {
    if !is_current(state) {
        return;
    }
    let form = &mut state.settings_content.combined_retention;
    if owner.surface != Surface::Settings
        || form.epoch != owner.epoch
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
        state.dispatch_combined_retention(
            owner,
            Phase::Confirm,
            Request::Confirm {
                nonce: preview.nonce.clone(),
            },
            true,
        );
        if state
            .settings_content
            .combined_retention
            .in_flight
            .is_none()
        {
            // Definite non-admission only: release the old nonce; no automatic
            // retry of Confirm, and any next deletion needs a new review.
            state.cancel_combined_review(owner, preview.nonce);
        }
    } else {
        if let Some(tx) = tx {
            form.dismissed_focus = Some((owner, tx.by_keys() || tx.focus_visible()));
        }
        state.cancel_combined_review(owner, preview.nonce);
    }
}

fn change(state: &mut AppState, epoch: u64, mode: Mode) {
    if !is_current(state) {
        return;
    }
    let form = &mut state.settings_content.combined_retention;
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
    let form = &mut state.settings_content.combined_retention;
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
    state.desktop.supports_native_combined_retention()
        && (state.settings_content.combined_retention.selected
            || (!state.desktop.supports_native_query_retention()
                && !state.desktop.supports_native_workflow_retention()))
}

pub(super) fn has_combined_scope_picker(state: &AppState) -> bool {
    state.desktop.supports_native_combined_retention()
        && (state.desktop.supports_native_query_retention()
            || state.desktop.supports_native_workflow_retention())
}

pub(super) fn workflow_scope_requested(state: &AppState) -> bool {
    !has_combined_scope_picker(state)
        || state
            .settings_content
            .combined_retention
            .explicit_workflow_scope
}

pub(super) fn scope_switch(state: &AppState, k: &Kit, workflow_confirmation: bool) -> El {
    let form = &state.settings_content.combined_retention;
    let epoch = form.epoch;
    let query = selected(state) || super::query_live::selected(state);
    let workflow = selected(state) || form.explicit_workflow_scope;
    let locked = form.locked() || workflow_confirmation || super::query_live::scope_locked(state);
    let checkbox = |is_query, label, key, checked| {
        let checkbox = Checkbox::new(key, checked).label(label);
        if locked {
            return checkbox.build(k);
        }
        checkbox
            .on_toggle(move |s: &mut AppState| {
                if s.active != Section::Settings
                    || s.settings_section() != "behavior"
                    || !has_combined_scope_picker(s)
                    || s.settings_content.combined_retention.epoch != epoch
                    || s.settings_content.combined_retention.locked()
                    || super::query_live::scope_locked(s)
                    || s.settings_content.workflow_retention.pending.is_some()
                {
                    return;
                }
                let (query, workflow) = if is_query {
                    (!query, workflow)
                } else {
                    (query, !workflow)
                };
                if (query && !s.desktop.supports_native_query_retention())
                    || (workflow && !s.desktop.supports_native_workflow_retention())
                {
                    return;
                }
                s.retire_combined_retention();
                s.retire_query_retention();
                s.settings_content.workflow_retention.retire();
                s.settings_content.combined_retention.selected = query && workflow;
                s.settings_content
                    .combined_retention
                    .explicit_workflow_scope = workflow && !query;
                super::query_live::select_scope(s, query && !workflow);
            })
            .build(k)
    };
    let mut choices = col().key("data-cleanup-scope-picker").w_full().gap(8.0);
    if state.desktop.supports_native_query_retention() {
        choices = choices.child(checkbox(
            true,
            t("settings.dataCleanup.scopeQuery"),
            "data-cleanup-scope-query",
            query,
        ));
    }
    if state.desktop.supports_native_workflow_retention() {
        choices = choices.child(checkbox(
            false,
            t("settings.dataCleanup.scopeWorkflow"),
            "data-cleanup-scope-workflow",
            workflow,
        ));
    }
    choices
}

pub(super) fn view(state: &AppState, dark: bool, scope_row: Option<El>) -> El {
    let k = kit(dark);
    let mut hints = Vec::new();
    let form = &state.settings_content.combined_retention;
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
                .key(format!("data-cleanup-both-preset-{days}")),
        );
    }
    let custom_label = t("settings.dataCleanup.customDays");
    let input = TextField::new("data-cleanup-both-custom-days", &form.custom)
        .height(36.0)
        .width(96.0)
        .label(custom_label)
        .disabled(busy)
        .on_edit(|s: &mut AppState| &mut s.settings_content.combined_retention.custom)
        .on_change(move |s: &mut AppState, _| change(s, epoch, Mode::Custom))
        .on_key(move |s: &mut AppState, event, _| step_custom_on_key(s, epoch, event))
        .build(dark);
    let custom = setting_row(
        k,
        &mut hints,
        "data-cleanup-both-custom-row".into(),
        custom_label,
        Some(t("settings.nativeCombinedRetention.days")),
        input,
    );
    let clear = rune_kit::RadioItem::new(
        t("settings.dataCleanup.clearAll"),
        form.mode == Mode::ClearAll,
    )
    .disabled(busy)
    .on_select(move |s: &mut AppState| change(s, epoch, Mode::ClearAll))
    .build(k)
    .key("data-cleanup-both-clear-all");
    let review = Button::new(t("settings.nativeCombinedRetention.review"))
        .variant(ButtonVariant::Submit)
        .disabled(busy)
        .on_press(move |s: &mut AppState| ask(s, epoch))
        .build(k)
        .key(REVIEW);
    let review = if busy {
        review
    } else {
        focused_enter(review, REVIEW.to_owned(), move |s, _| ask(s, epoch))
    };
    let mut result = row().w_full().gap(12.0).center_y().child(review);
    if let Some(cancel) = form
        .deferred_cancel
        .as_ref()
        .filter(|_| form.in_flight.is_none())
    {
        let owner = cancel.owner;
        result = result.child(
            Button::new(t("settings.nativeCombinedRetention.retryCancel"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut AppState| {
                    if is_current(s)
                        && s.settings_content.combined_retention.epoch == epoch
                        && s.settings_content
                            .combined_retention
                            .deferred_cancel
                            .as_ref()
                            .is_some_and(|cancel| cancel.owner == owner)
                    {
                        s.send_combined_cancel(false);
                    }
                })
                .build(k)
                .key("data-cleanup-both-retry-cancel"),
        );
    }
    let feedback = if let Some(flight) = form
        .in_flight
        .as_ref()
        .filter(|f| f.owner.surface == Surface::Settings && f.owner.epoch == epoch)
    {
        let key = match flight.phase {
            Phase::Review { .. } => "settings.nativeCombinedRetention.reviewing",
            Phase::Confirm => "settings.nativeCombinedRetention.removing",
            Phase::Cancel => "settings.nativeCombinedRetention.canceling",
        };
        Some((t(key).to_owned(), k.c.text_muted))
    } else if form.deferred_cancel.is_some() && form.in_flight.is_none() {
        Some((
            t("settings.nativeCombinedRetention.cancelAdmissionFailed").to_owned(),
            k.c.danger.fg,
        ))
    } else {
        form.feedback
            .filter(|f| !matches!(f, Feedback::Completed(..)))
            .map(|feedback| match feedback {
                Feedback::NoneFound => (
                    t("settings.nativeCombinedRetention.none").to_owned(),
                    k.c.text_muted,
                ),
                Feedback::Completed(..) => unreachable!("scope results render independently"),
                failure => (
                    t(match failure {
                        Feedback::InvalidDays => "settings.nativeCombinedRetention.days",
                        Feedback::Busy => "settings.nativeCombinedRetention.busy",
                        Feedback::Stale => "settings.nativeCombinedRetention.stale",
                        _ => "settings.nativeCombinedRetention.unavailable",
                    })
                    .to_owned(),
                    k.c.danger.fg,
                ),
            })
    };
    if let Some((message, ink)) = feedback {
        result = result.child(
            text(message)
                .key("data-cleanup-both-status")
                .role("status")
                .font(CAPTION)
                .color(ink)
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
                text(format!("{scope}: {copy}"))
                    .key(key)
                    .role("status")
                    .font(CAPTION)
                    .color(ink)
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
    col()
        .key("data-cleanup-both-section")
        .w_full()
        .gap(16.0)
        .padding(17.0)
        .radius(k.radius.md)
        .border(1.0, k.c.border_base)
        .fill(k.c.surface_weak)
        .child(
            text(t("settings.nativeCombinedRetention.scope"))
                .font(LABEL)
                .color(k.c.text_base),
        )
        .children(scope_row)
        .child(presets)
        .child(custom)
        .child(clear)
        .child(result)
        .children(results)
        .children(hints)
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !is_current(state) {
        return;
    }
    let Some(preview) = &state.settings_content.combined_retention.preview else {
        return;
    };
    let owner = preview.owner;
    let k = kit(dark);
    let message = match &preview.cutoff {
        Some(cutoff) => {
            t("settings.nativeCombinedRetention.confirmBefore").replace("{cutoff}", cutoff)
        }
        None => t("settings.nativeCombinedRetention.confirmAll").to_owned(),
    }
    .replace("{query}", &preview.query_count.to_string())
    .replace("{workflow}", &preview.workflow_count.to_string());
    let cancel = Button::new(t("common.cancel"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press_tx(move |s: &mut AppState, tx| answer(s, owner, false, Some(tx)))
        .build(k)
        .key(CANCEL)
        .h(32.0);
    Dialog::new(
        "data-cleanup-both-confirm",
        t("settings.dataCleanup.confirmTitle"),
    )
    .open(true)
    .open_epoch(owner.operation_serial)
    .width(super::CLEANUP_CONFIRM_WIDTH)
    .fit()
    .body_max_height(180.0)
    .on_close_tx(move |s: &mut AppState, tx| answer(s, owner, false, Some(tx)))
    .child(
        text(message)
            .key("data-cleanup-both-confirm-message")
            .font(LABEL)
            .color(k.c.text_muted)
            .w_full()
            .wrap(),
    )
    .footer(cancel)
    .footer(control(
        k,
        "data-cleanup-both-accept",
        t("settings.nativeCombinedRetention.delete"),
        ButtonVariant::Danger,
        move |s: &mut AppState| answer(s, owner, true, None),
    ))
    .build(k, layer);
}
