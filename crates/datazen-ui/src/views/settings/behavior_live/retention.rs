//! Settings history cleanup. Each scope keeps its own request, cancellation
//! and form epoch even when another scope is visible.
use super::{AppState, Section};
use chrono::DateTime;
use datazen_ui_api::{
    native_combined_retention::{Outcome as CombinedOutcome, ScopeResult},
    native_query_retention::{
        Choice, Error, Nonce, Outcome as QueryOutcome, Owner, Request, Surface,
    },
};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

mod controls;
mod picker;
pub(super) use picker::{
    combined_switch, has_combined_scope_picker, query_switch, workflow_scope_requested,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scope {
    Query,
    Combined,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Cleanup {
    query: Form,
    both: Form,
    selection: Selection,
    dismissed_focus: Option<(Owner, bool)>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Selection {
    #[default]
    None,
    Query,
    Workflow,
    Both,
}

enum Reply {
    Reviewed {
        nonce: Option<Nonce>,
        cutoff_utc: Option<String>,
        query_count: u64,
        workflow_count: u64,
    },
    Removed(u64),
    Completed(ScopeResult, ScopeResult),
    Canceled,
}

impl From<QueryOutcome> for Reply {
    fn from(value: QueryOutcome) -> Self {
        match value {
            QueryOutcome::Reviewed {
                nonce,
                cutoff_utc,
                count,
            } => Self::Reviewed {
                nonce,
                cutoff_utc,
                query_count: count,
                workflow_count: 0,
            },
            QueryOutcome::Committed { count } => Self::Removed(count),
            QueryOutcome::Canceled => Self::Canceled,
        }
    }
}

impl From<CombinedOutcome> for Reply {
    fn from(value: CombinedOutcome) -> Self {
        match value {
            CombinedOutcome::Reviewed {
                nonce,
                cutoff_utc,
                query_count,
                workflow_count,
            } => Self::Reviewed {
                nonce,
                cutoff_utc,
                query_count,
                workflow_count,
            },
            CombinedOutcome::Completed { query, workflow } => Self::Completed(query, workflow),
            CombinedOutcome::Canceled => Self::Canceled,
        }
    }
}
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
    Confirm { query_count: u64 },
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
    Removed(u64),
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

crate::defaults::state_with_defaults! {
    #[derive(Clone, PartialEq)]
    struct Form {
        mode: Mode = Mode::Days(30),
        custom: TextEdit = TextEdit::new("30"),
        epoch: u64,
        serial: u64,
        in_flight: Option<InFlight>,
        preview: Option<Preview>,
        deferred_cancel: Option<DeferredCancel>,
        feedback: Option<Feedback>,
    }
}

impl Form {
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

fn error_feedback(error: Error) -> Feedback {
    match error {
        Error::Busy => Feedback::Busy,
        Error::Stale => Feedback::Stale,
        _ => Feedback::Unavailable,
    }
}

impl AppState {
    pub(crate) fn retire_settings_cleanup(&mut self) {
        Scope::Query.retire(self);
        Scope::Combined.retire(self);
    }
    pub(crate) fn poll_settings_cleanup(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        for scope in [Scope::Query, Scope::Combined] {
            changed |= scope.tick_focus(self);
            changed |= scope.poll(self);
        }
        changed | self.restore_combined_retention_focus(tx)
    }
    fn restore_combined_retention_focus(&mut self, tx: &mut Tx) -> bool {
        let visible = Scope::Combined.current(self);
        let cleanup = &mut self.settings_content.cleanup;
        let form = &cleanup.both;
        let Some((owner, ring)) = cleanup.dismissed_focus else {
            return false;
        };
        if !visible
            || owner.epoch != form.epoch
            || owner.operation_serial != form.serial
            || !matches!(tx.focused(), None | Some(CANCEL | CLOSE | REVIEW))
        {
            cleanup.dismissed_focus = None;
            return false;
        }
        // Review is disabled until the exact cancellation is drained. Asking
        // during dismissal alone would focus a disabled/old presentation.
        if form.locked() {
            return false;
        }
        cleanup.dismissed_focus = None;
        tx.focus(REVIEW, ring);
        true
    }
}

impl Scope {
    fn form(self, state: &AppState) -> &Form {
        let cleanup = &state.settings_content.cleanup;
        match self {
            Self::Query => &cleanup.query,
            Self::Combined => &cleanup.both,
        }
    }
    fn form_mut(self, state: &mut AppState) -> &mut Form {
        let cleanup = &mut state.settings_content.cleanup;
        match self {
            Self::Query => &mut cleanup.query,
            Self::Combined => &mut cleanup.both,
        }
    }
    fn current(self, state: &AppState) -> bool {
        state.active == Section::Settings
            && state.settings_section() == "behavior"
            && Self::active(state) == Some(self)
    }

    fn begin(self, state: &mut AppState, owner: Owner, request: Request) -> Result<(), Error> {
        match self {
            Self::Query => state.desktop.begin_native_query_retention(owner, request),
            Self::Combined => state
                .desktop
                .begin_native_combined_retention(owner, request),
        }
    }

    fn dispatch(self, state: &mut AppState, owner: Owner, phase: Phase, request: Request) {
        if self.form(state).in_flight.is_some() {
            return;
        }
        match self.begin(state, owner, request) {
            Ok(()) => self.form_mut(state).in_flight = Some(InFlight { owner, phase }),
            Err(error) => self.form_mut(state).feedback = Some(error_feedback(error)),
        }
    }

    fn cancel_review(self, state: &mut AppState, owner: Owner, nonce: Nonce) {
        let form = self.form_mut(state);
        if form.deferred_cancel.is_some() {
            return;
        }
        form.deferred_cancel = Some(DeferredCancel {
            owner,
            nonce,
            one_retry: false,
        });
        self.send_cancel(state, true);
    }

    fn send_cancel(self, state: &mut AppState, allow_one_busy_retry: bool) -> bool {
        let available = match self {
            Self::Query => state.desktop.supports_native_query_retention(),
            Self::Combined => state.desktop.supports_native_combined_retention(),
        };
        if !available || self.form(state).in_flight.is_some() {
            return false;
        }
        let Some(cancel) = self.form_mut(state).deferred_cancel.as_mut() else {
            return false;
        };
        cancel.one_retry = false;
        let owner = cancel.owner;
        let request = Request::Cancel {
            nonce: Some(cancel.nonce.clone()),
        };
        match self.begin(state, owner, request) {
            Ok(()) => {
                self.form_mut(state).in_flight = Some(InFlight {
                    owner,
                    phase: Phase::Cancel,
                })
            }
            // Retry a rejected Cancel at most once. Confirm is never retried.
            Err(Error::Busy) if allow_one_busy_retry => {
                if let Some(intent) = self.form_mut(state).deferred_cancel.as_mut() {
                    intent.one_retry = true;
                }
            }
            Err(_) => {}
        }
        true
    }

    fn retire(self, state: &mut AppState) {
        state.settings_content.cleanup.selection = Selection::None;
        if self == Self::Combined {
            state.settings_content.cleanup.dismissed_focus = None;
        }
        let form = self.form_mut(state);
        let preview = form.preview.take();
        // Keep the exact in-flight owner and deferred cancellation across route changes.
        *form = Form {
            epoch: form.epoch.saturating_add(1),
            serial: form.serial,
            in_flight: form.in_flight.take(),
            deferred_cancel: form.deferred_cancel.take(),
            ..Form::default()
        };
        if let Some(p) = preview {
            self.cancel_review(state, p.owner, p.nonce);
        }
    }

    fn tick_focus(self, state: &mut AppState) -> bool {
        if !self.current(state) {
            return false;
        }
        let form = self.form_mut(state);
        if !form.custom.focused || form.mode == Mode::Custom || form.locked() {
            return false;
        }
        form.mode = Mode::Custom;
        form.feedback = None;
        true
    }

    fn receive(self, state: &mut AppState) -> Option<(Owner, Result<Reply, Error>)> {
        match self {
            Self::Query => state
                .desktop
                .poll_native_query_retention(Surface::Settings)
                .map(|d| (d.owner, d.result.map(Reply::from))),
            Self::Combined => state
                .desktop
                .poll_native_combined_retention()
                .map(|d| (d.owner, d.result.map(Reply::from))),
        }
    }

    fn poll(self, state: &mut AppState) -> bool {
        let retry = self.current(state)
            && self
                .form(state)
                .deferred_cancel
                .as_ref()
                .is_some_and(|c| c.one_retry);
        let changed = retry && self.send_cancel(state, false);
        let Some((owner, result)) = self.receive(state) else {
            return changed;
        };
        let Some(flight) = self.form_mut(state).in_flight.take_if(|f| f.owner == owner) else {
            return changed;
        };
        let visible = self.current(state)
            && owner.surface == Surface::Settings
            && owner.epoch == self.form(state).epoch;
        let form = self.form_mut(state);
        match (flight.phase, result) {
            (
                Phase::Review { finite },
                Ok(Reply::Reviewed {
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
                        self.cancel_review(state, flight.owner, nonce);
                    }
                } else if visible {
                    form.feedback = Some(if valid_cut && query_count == 0 && workflow_count == 0 {
                        Feedback::NoneFound
                    } else {
                        Feedback::Unavailable
                    });
                }
            }
            (Phase::Confirm { query_count }, Ok(Reply::Removed(removed))) if visible => {
                form.feedback = Some(if query_count == removed {
                    Feedback::Removed(removed)
                } else {
                    Feedback::Unavailable
                });
            }
            (Phase::Confirm { .. }, Ok(Reply::Completed(query, workflow))) if visible => {
                form.feedback = Some(Feedback::Completed(query.into(), workflow.into()));
            }
            (Phase::Cancel, Ok(Reply::Canceled) | Err(Error::Stale)) => {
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
    fn ask(self, state: &mut AppState, epoch: u64) {
        if !self.current(state) {
            return;
        }
        let form = self.form_mut(state);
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
        self.dispatch(
            state,
            owner,
            Phase::Review { finite },
            Request::Review { choice },
        );
    }

    fn answer(self, state: &mut AppState, owner: Owner, yes: bool, tx: Option<&mut Tx>) {
        if !self.current(state) {
            return;
        }
        let form = self.form_mut(state);
        if owner.surface != Surface::Settings
            || form.epoch != owner.epoch
            || form.in_flight.is_some()
        {
            return;
        }
        let Some(preview) = form.preview.take_if(|p| p.owner == owner) else {
            return;
        };
        if yes {
            self.dispatch(
                state,
                owner,
                Phase::Confirm {
                    query_count: preview.query_count,
                },
                Request::Confirm {
                    nonce: preview.nonce.clone(),
                },
            );
            if self.form(state).in_flight.is_none() {
                // Definite non-admission only: release the old nonce; no automatic
                // retry of Confirm, and any next deletion needs a new review.
                self.cancel_review(state, owner, preview.nonce);
            }
        } else {
            if let Some(tx) = tx {
                state.settings_content.cleanup.dismissed_focus =
                    Some((owner, tx.by_keys() || tx.focus_visible()));
            }
            self.cancel_review(state, owner, preview.nonce);
        }
    }

    fn change(self, state: &mut AppState, epoch: u64, mode: Mode) {
        if !self.current(state) {
            return;
        }
        let form = self.form_mut(state);
        if form.epoch == epoch && !form.locked() {
            form.mode = mode;
            form.feedback = None;
        }
    }

    fn step_custom_on_key(self, state: &mut AppState, epoch: u64, event: &KeyEvent) -> bool {
        if event.mods != Mods::default() || !self.current(state) {
            return false;
        }
        let increment = match event.key {
            Key::Up => true,
            Key::Down => false,
            _ => return false,
        };
        let form = self.form_mut(state);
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
}
