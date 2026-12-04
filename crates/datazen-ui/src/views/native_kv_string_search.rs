//! Native workbench's typed, owned String value search. Key SCAN and the
//! connection-wide text tool have no dependency on this pane controller.
use std::{
    collections::BTreeSet,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

use datazen_ui_api::{
    NativeKvStringSearchAction as Action, NativeKvStringSearchBatch as Batch,
    NativeKvStringSearchDelivery as Delivery, NativeKvStringSearchError as Error,
    NativeKvStringSearchHit as Hit, NativeKvStringSearchOutcome as Outcome,
    NativeKvStringSearchOwner as Owner, NativeKvStringSearchReply as Reply,
    NativeKvStringSearchRequest as Request,
};
use rune::{col, row, text, tok::{self, type_}, El, Key, Mods, TextEdit, Tx};

use super::{control, AppState, KvWorkbench, TextField};

const QUERY: &str = "native-kv-value-query";
const MAX_HITS: usize = 2048;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Unopened,
    Loading,
    Partial,
    Complete,
    Limited,
    Stopping,
    Stopped,
    Failed,
}

#[derive(Default)]
pub(super) struct Search {
    owner: Option<Owner>,
    attached: bool,
    pending: Option<(Request, Receiver<Delivery>)>,
    value_mode: bool,
    draft: TextEdit,
    run: u64,
    lease: Option<u64>,
    phase: Phase,
    hits: Vec<Hit>,
    seen: BTreeSet<String>,
    error: Option<Error>,
    local_limit: bool,
    reconnect: bool,
}

impl Search {
    fn clear_results(&mut self) {
        self.hits.clear();
        self.seen.clear();
        self.error = None;
        self.local_limit = false;
    }

    fn stop_available(&self) -> bool {
        self.attached && !self.reconnect && (self.phase == Phase::Loading || self.lease.is_some())
            && self.phase != Phase::Stopping
    }

    fn can_start(&self) -> bool {
        self.attached && !self.reconnect && self.lease.is_none() && self.pending.is_none()
            && !matches!(self.phase, Phase::Loading | Phase::Stopping)
            && !self.draft.text.trim().is_empty() && self.draft.text.trim().len() <= 256
    }

    fn require_reconnect(&mut self, error: Error) {
        self.clear_results();
        self.reconnect = true;
        self.lease = None;
        self.phase = Phase::Failed;
        self.error = Some(error);
    }

    fn accept_batch(&mut self, requested_lease: Option<u64>, batch: Batch) {
        if requested_lease.is_some_and(|lease| lease != batch.lease) {
            self.require_reconnect(Error::Invalid);
            return;
        }
        for hit in batch.hits {
            if self.hits.len() == MAX_HITS {
                self.local_limit = true;
                break;
            }
            if self.seen.insert(hit.key.clone()) {
                self.hits.push(hit);
            }
        }
        self.phase = match batch.outcome {
            Outcome::More => Phase::Partial,
            Outcome::Complete => if self.local_limit { Phase::Limited } else { Phase::Complete },
            Outcome::Limit => Phase::Limited,
            Outcome::Cancelled => Phase::Stopped,
        };
        self.lease = (self.phase == Phase::Partial).then_some(batch.lease);
    }

    fn complete(&mut self, action: Action, result: Result<Reply, Error>) {
        match (action, result) {
            (Action::Attach, Ok(Reply::Attached)) => {
                self.attached = true;
                if self.reconnect {
                    self.require_reconnect(Error::Unavailable);
                }
            }
            (Action::Attach, _) => self.attached = false,
            (Action::Cancel { .. }, Ok(Reply::Cancelled)) => {
                self.lease = None;
                self.phase = Phase::Stopped;
                self.error = None;
            }
            (Action::Start { .. }, Ok(Reply::Batch(batch))) => self.accept_batch(None, batch),
            (Action::Next { lease }, Ok(Reply::Batch(batch))) => self.accept_batch(Some(lease), batch),
            (_, Err(Error::Stale)) => {
                // A terminal batch can win the race before Stop is admitted.
                // No live lease remains for this exact receipt; never offer
                // another Stop or keep unverifiable hit data.
                self.clear_results();
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(Error::Stale);
            }
            (Action::Start { .. }, Err(error @ (Error::Busy | Error::Invalid))) => {
                // The host rejected admission without assigning us a lease.
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(error);
            }
            (_, Err(error @ (Error::Failed(_) | Error::PermissionDenied))) => {
                // These typed replies certify that no task lease remains.
                self.clear_results();
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(error);
            }
            // Quarantined/transport failures are not retryable in this physical
            // session. Busy on Next/Cancel gives no new lease certification.
            (_, Err(error)) => self.require_reconnect(error),
            _ => self.require_reconnect(Error::Invalid),
        }
    }

    fn accept_delivery(&mut self, delivery: Delivery) -> bool {
        if self.pending.as_ref().is_none_or(|(expected, _)| *expected != delivery.request) {
            return false;
        }
        let action = self.pending.take().expect("exact pending receipt").0.action;
        self.complete(action, delivery.result);
        true
    }
}

fn pane_owner(vm: &KvWorkbench) -> Option<Owner> {
    let (db_index, pane_id, _) = vm.database_tabs().find(|(_, _, active)| *active)?;
    let (connection_id, session_generation) = vm.tab_owner();
    Some(Owner {
        connection_id: connection_id.to_owned(),
        session_generation,
        db_index,
        pane_id: pane_id.to_owned(),
        view_epoch: vm.string_view_epoch,
    })
}

fn mounted_owner(state: &AppState) -> Option<Owner> {
    if state.active != crate::types::Section::Workspace || state.connect_loading.is_some() {
        return None;
    }
    let owner = pane_owner(state.native_kv.as_ref()?)?;
    (state.desktop_connection.as_deref() == Some(owner.connection_id.as_str())
        && state.navigator_value_search_session_generation == Some(owner.session_generation))
        .then_some(owner)
}

fn request(vm: &mut KvWorkbench, owner: Owner, action: Action) -> Option<Request> {
    vm.sequence = vm.sequence.checked_add(1)?;
    Some(Request { owner, request_id: vm.sequence, action })
}

fn send(state: &mut AppState, message: Request) {
    let receiver = state.desktop.begin_native_kv_string_search(message.clone());
    let Some(vm) = state.native_kv.as_mut() else { return; };
    vm.string_search.pending = receiver.map(|receiver| (message.clone(), receiver));
    if vm.string_search.pending.is_none() {
        vm.string_search.complete(message.action, Err(Error::Unavailable));
        vm.string_search_reconnect |= vm.string_search.reconnect;
    }
}

pub(super) fn retire(state: &mut AppState) {
    let Some(vm) = state.native_kv.as_mut() else { return; };
    let previous = std::mem::take(&mut vm.string_search);
    let Some(owner) = previous.owner else { return; };
    // Retire only an owner which was accepted or still has an Attach in
    // flight. Default/unsupported adapters never acquired anything.
    if !previous.attached && previous.pending.is_none() {
        return;
    }
    if let Some(message) = request(vm, owner, Action::Retire) {
        // The adapter owns the cleanup; no off-pane result is renderable.
        let _ = state.desktop.begin_native_kv_string_search(message);
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let owner = mounted_owner(state);
    let rebound = state.native_kv.as_ref()
        .is_some_and(|vm| vm.string_search.owner != owner);
    if rebound {
        retire(state);
        if owner.is_some() {
            let Some(vm) = state.native_kv.as_mut() else { return true; };
            // Even a remount after a failed connection handoff needs a new
            // host-authorized epoch; the same pane descriptor is not enough.
            vm.string_view_epoch = vm.string_view_epoch.wrapping_add(1);
            if let Some(owner) = pane_owner(vm) {
                vm.string_search.owner = Some(owner.clone());
                vm.string_search.reconnect = vm.string_search_reconnect;
                if let Some(message) = request(vm, owner, Action::Attach) {
                    send(state, message);
                }
            }
        }
    }
    let Some(vm) = state.native_kv.as_mut() else { return rebound; };
    let search = &mut vm.string_search;
    let Some((expected, receiver)) = search.pending.as_ref() else { return rebound; };
    let delivery = match receiver.try_recv() {
        Ok(delivery) => delivery,
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(30));
            return rebound;
        }
        Err(TryRecvError::Disconnected) => Delivery {
            request: expected.clone(),
            result: Err(Error::Unavailable),
        },
    };
    if !search.accept_delivery(delivery) {
        // An unexpected echo cannot authorize UI or consume a newer operation.
        tx.wake_after(Duration::from_millis(30));
        return rebound;
    }
    vm.string_search_reconnect |= search.reconnect;
    true
}

fn current(state: &AppState, owner: &Owner) -> bool {
    mounted_owner(state).as_ref() == Some(owner)
        && state.native_kv.as_ref().is_some_and(|vm| {
            vm.string_search.owner.as_ref() == Some(owner) && vm.string_search.attached
        })
}

fn show_value(state: &mut AppState, tx: &mut Tx, owner: &Owner, value: bool) {
    if !current(state, owner) {
        return;
    }
    if !value {
        let run = state.native_kv.as_ref().expect("owned workbench").string_search.run;
        stop(state, owner, run);
    }
    let search = &mut state.native_kv.as_mut().expect("owned workbench").string_search;
    search.value_mode = value;
    if !value && !search.reconnect {
        search.clear_results();
        if search.pending.is_none() && search.lease.is_none() {
            search.phase = Phase::Unopened;
        }
    }
    tx.focus(if value { QUERY } else { "native-kv-pattern" }, tx.by_keys());
}

fn start(state: &mut AppState, owner: &Owner) {
    if !current(state, owner) {
        return;
    }
    let vm = state.native_kv.as_mut().expect("owned workbench");
    let search = &vm.string_search;
    let query = search.draft.text.trim().to_owned();
    if !search.value_mode || !search.can_start() || search.draft.is_composing()
        || !vm.can_change_view()
    {
        return;
    }
    let search = &mut vm.string_search;
    search.run = search.run.wrapping_add(1);
    search.clear_results();
    search.phase = Phase::Loading;
    if let Some(message) = request(vm, owner.clone(), Action::Start { query }) {
        send(state, message);
    }
}

fn next(state: &mut AppState, owner: &Owner, run: u64) {
    if !current(state, owner) {
        return;
    }
    let vm = state.native_kv.as_mut().expect("owned workbench");
    let search = &mut vm.string_search;
    if !search.value_mode || search.run != run || search.phase != Phase::Partial
        || search.pending.is_some() || search.local_limit
    {
        return;
    }
    let Some(lease) = search.lease else { return; };
    search.phase = Phase::Loading;
    search.error = None;
    if let Some(message) = request(vm, owner.clone(), Action::Next { lease }) {
        send(state, message);
    }
}

fn stop(state: &mut AppState, owner: &Owner, run: u64) {
    if !current(state, owner) {
        return;
    }
    let vm = state.native_kv.as_mut().expect("owned workbench");
    let search = &mut vm.string_search;
    if !search.value_mode || search.run != run || !search.stop_available() {
        return;
    }
    let lease = search.lease;
    search.phase = Phase::Stopping;
    search.error = None;
    if let Some(message) = request(vm, owner.clone(), Action::Cancel { lease }) {
        // Replace the Start/Next receiver so late hits never paint after Stop.
        send(state, message);
    }
}

fn open_hit(state: &mut AppState, owner: &Owner, run: u64, key: &str) {
    if !current(state, owner) || !state.native_kv.as_ref().is_some_and(|vm| {
        let search = &vm.string_search;
        search.value_mode && search.run == run && search.seen.contains(key)
    }) {
        return;
    }
    state.kv_select(key.to_owned());
}

fn status(search: &Search) -> &'static str {
    if search.reconnect {
        return if matches!(search.error, Some(Error::Quarantined { permission_denied: true })) {
            "This connection is not allowed to search String values. Reconnect before trying again."
        } else {
            "The search lease could not be verified. Reconnect before trying again."
        };
    }
    match search.phase {
        Phase::Unopened => "Search String values by a literal substring.",
        Phase::Loading => "Searching String values…",
        Phase::Partial if search.local_limit => "Display limit reached. Stop this search before starting another.",
        Phase::Partial if search.hits.is_empty() => "No matches in the batches read yet. Continue to scan more keys.",
        Phase::Partial => "More batches are available.",
        Phase::Complete if search.hits.is_empty() => "No matches within the scanned String values.",
        Phase::Complete => "String value search completed.",
        Phase::Limited => "Search limit reached. These results are partial.",
        Phase::Stopping => "Stopping this value search…",
        Phase::Stopped => "Value search stopped. Any shown results are partial.",
        Phase::Failed => match search.error.as_ref() {
            Some(Error::Busy) => "Another Redis value search is active.",
            Some(Error::PermissionDenied) => "This connection is not allowed to search String values.",
            Some(Error::Stale) => "This value search is no longer active.",
            Some(Error::Unavailable) => "String value search is unavailable.",
            Some(Error::Invalid) => "Redis did not accept the value search.",
            _ => "Redis could not finish the value search.",
        },
    }
}

pub(super) fn left_view(
    vm: &KvWorkbench, theme: tok::Theme, dark: bool, console: bool, key_view: El,
) -> El {
    let search = &vm.string_search;
    let Some(owner) = pane_owner(vm).filter(|owner| {
        search.attached && search.owner.as_ref() == Some(owner)
    }) else { return key_view; };
    let key_owner = owner.clone();
    let value_owner = owner.clone();
    let controls = row().key("native-kv-search-modes").gap(4.0)
        .child(control("native-kv-search-mode-key", "Key", theme)
            .focus_selected(!search.value_mode)
            .on_press_tx(move |s: &mut AppState, tx| show_value(s, tx, &key_owner, false)))
        .child(control("native-kv-search-mode-value", "String Value", theme)
            .focus_selected(search.value_mode)
            .on_press_tx(move |s: &mut AppState, tx| show_value(s, tx, &value_owner, true)));
    let base = col().key("native-kv-search-pane")
        .w(if console { 248.0 } else { 310.0 }).h_full().min_h(0.0).gap(4.0);
    if !search.value_mode {
        return base.child(controls).child(key_view.min_h(0.0).shrink().grow(1.0));
    }
    let keydown_owner = owner.clone();
    let edit_owner = owner.clone();
    let run = search.run;
    let field = TextField::new(QUERY, &search.draft)
        .height(28.0).label("Search String values").placeholder("Value substring")
        .on_edit(move |s: &mut AppState| {
            if current(s, &edit_owner) && s.native_kv.as_ref()
                .is_some_and(|vm| vm.string_search.value_mode)
            {
                &mut s.native_kv.as_mut().expect("owned workbench").string_search.draft
            } else {
                &mut s.native_kv_unused_input
            }
        })
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.mods != Mods::default() || !matches!(ev.key, Key::Enter | Key::Escape)
                || !current(s, &keydown_owner)
                || !s.native_kv.as_ref().is_some_and(|vm| {
                    vm.string_search.value_mode && !vm.string_search.draft.is_composing()
                })
            {
                return false;
            }
            if tx.key_repeat() {
                return true;
            }
            if ev.key == Key::Enter {
                start(s, &keydown_owner);
            } else if s.native_kv.as_ref().is_some_and(|vm| vm.string_search.stop_available()) {
                stop(s, &keydown_owner, run);
            } else if let Some(vm) = s.native_kv.as_mut() {
                if vm.string_search.pending.is_none() {
                    vm.string_search.draft.clear();
                }
            }
            true
        })
        .build(dark).grow(1.0).min_w(0.0);
    let start_owner = owner.clone();
    let can_start = search.can_start();
    let start_button = control("native-kv-value-start", "Search", theme);
    let start_button = if can_start {
        start_button.on_press(move |s: &mut AppState| start(s, &start_owner))
    } else {
        start_button.disabled(true).focusable(false)
    };
    let search_row = row().key("native-kv-value-search-row")
        .w_full().min_w(0.0).center_y().gap(4.0).child(field).child(start_button);
    let mut actions = row().gap(4.0).flex_wrap();
    if search.phase == Phase::Partial && !search.local_limit {
        let owner = owner.clone();
        actions = actions.child(control("native-kv-value-next", "Continue", theme)
            .on_press(move |s: &mut AppState| next(s, &owner, run)));
    }
    if search.stop_available() {
        let owner = owner.clone();
        actions = actions.child(control("native-kv-value-stop", "Stop", theme)
            .on_press(move |s: &mut AppState| stop(s, &owner, run)));
    }
    let mut results = col().gap(4.0).w_full();
    for (idx, hit) in search.hits.iter().enumerate() {
        let owner = owner.clone();
        let key = hit.key.clone();
        let mut label = String::new();
        if key.is_empty() {
            label.push_str(r#""""#);
        } else {
            for ch in key.chars().take(128) {
                if ch.is_control() {
                    label.extend(ch.escape_default());
                } else {
                    label.push(ch);
                }
            }
        }
        let key_id = format!("native-kv-value-hit-{idx}");
        results = results.child(
            row().key(&key_id).w_full().min_w(0.0).h(28.0).px(8.0).center_y()
                .fill(theme.control_off).radius(6.0).role("button").focusable(true)
                .label(label.clone())
                .child(text(label).color(theme.text).min_w(0.0).truncate())
                .on_press(move |s: &mut AppState| open_hit(s, &owner, run, &key)),
        );
    }
    base.key("native-kv-list").child(controls).child(search_row)
        .child(text(if search.draft.text.trim().len() > 256 {
            "Enter at most 256 bytes."
        } else {
            "String values only. The scan and per-value sample are bounded."
        }).font(type_::LABEL).color(theme.text_secondary).wrap())
        .child(text(status(search)).key("native-kv-value-status").color(theme.text).wrap())
        .child(actions)
        .child(col().key("native-kv-value-results").grow(1.0).min_h(0.0).w_full()
            .scroll(rune::ScrollSpec { stick_bottom: false }).child(results))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(lease: u64, outcome: Outcome, keys: &[&str]) -> Batch {
        Batch {
            lease,
            scanned_keys: keys.len() as u64,
            outcome,
            hits: keys.iter().map(|key| Hit { key: (*key).into(), preview: String::new() }).collect(),
        }
    }

    #[test]
    fn typed_batch_deduplicates_and_empty_partial_is_not_complete() {
        let mut search = Search::default();
        search.accept_batch(None, batch(4, Outcome::More, &[]));
        assert_eq!(search.lease, Some(4));
        assert!(status(&search).contains("Continue"));
        search.accept_batch(Some(4), batch(4, Outcome::More, &["one", "one"]));
        search.accept_batch(Some(4), batch(4, Outcome::Limit, &["one", "two"]));
        assert_eq!(search.hits.iter().map(|hit| hit.key.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        assert!(search.lease.is_none());
        assert!(status(&search).contains("partial"));
    }

    #[test]
    fn terminal_next_or_cancel_stale_releases_exact_lease_but_not_unverified_receipt() {
        for action in [Action::Next { lease: 4 }, Action::Cancel { lease: Some(4) }] {
            let mut search = Search { attached: true, draft: TextEdit::new("sample"), ..Search::default() };
            search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
            assert!(search.stop_available());
            search.complete(action, Err(Error::Stale));
            assert!(search.hits.is_empty());
            assert!(search.lease.is_none() && !search.stop_available());
            assert!(search.pending.is_none() && search.can_start());
        }
        let mut search = Search { attached: true, draft: TextEdit::new("sample"), ..Search::default() };
        search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
        search.accept_batch(Some(4), batch(5, Outcome::Complete, &["other"]));
        assert!(search.hits.is_empty() && !search.seen.contains("other"));
        assert!(search.reconnect && !search.can_start() && !search.stop_available());
    }

    #[test]
    fn confirmed_next_failure_can_retry_but_busy_or_quarantine_never_stops_an_unverified_lease() {
        let mut search = Search { attached: true, draft: TextEdit::new("sample"), ..Search::default() };
        search.complete(Action::Start { query: "sample".into() }, Err(Error::Busy));
        assert!(status(&search).starts_with("Another"));
        assert!(!search.stop_available() && search.can_start());
        search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
        search.complete(Action::Next { lease: 4 }, Err(Error::Failed("confirmed cleanup".into())));
        assert!(search.lease.is_none() && search.pending.is_none());
        assert!(!search.stop_available() && search.can_start());
        search.complete(Action::Start { query: "x".into() }, Err(Error::PermissionDenied));
        assert!(status(&search).contains("not allowed") && search.can_start());
        search.complete(Action::Start { query: "x".into() },
            Err(Error::Quarantined { permission_denied: true }));
        assert!(status(&search).contains("not allowed") && status(&search).contains("Reconnect"));
        assert!(!search.stop_available() && !search.can_start());
    }

    #[test]
    fn cancel_replaces_pending_operation_and_old_echo_cannot_unlock_the_field() {
        use std::sync::mpsc;
        let owner = Owner {
            connection_id: "synthetic".into(), session_generation: 1, db_index: 0,
            pane_id: "pane".into(), view_epoch: 2,
        };
        let old = Request { owner: owner.clone(), request_id: 3, action: Action::Next { lease: 4 } };
        let stop = Request { owner, request_id: 4, action: Action::Cancel { lease: Some(4) } };
        let (_tx, receiver) = mpsc::channel();
        let mut search = Search {
            attached: true, draft: TextEdit::new("sample"), lease: Some(4),
            pending: Some((stop.clone(), receiver)), phase: Phase::Stopping, ..Search::default()
        };
        assert!(!search.accept_delivery(Delivery {
            request: old, result: Ok(Reply::Batch(batch(4, Outcome::Complete, &["late"]))),
        }));
        assert!(search.pending.is_some() && !search.can_start() && !search.stop_available());
        assert!(search.hits.is_empty());
        assert!(search.accept_delivery(Delivery { request: stop.clone(), result: Err(Error::Stale) }));
        assert!(search.pending.is_none() && search.can_start() && !search.stop_available());
        assert!(!search.accept_delivery(Delivery { request: stop, result: Ok(Reply::Cancelled) }));
    }
}
