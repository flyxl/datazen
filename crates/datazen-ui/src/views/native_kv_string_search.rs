//! Native workbench’s typed, owned String Value and Search All. Key SCAN
//! and the connection-wide text tool retain their existing presentation.
use std::{
    collections::BTreeSet,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

use datazen_ui_api::{
    NativeKvAllMatchOrigin as Origin, NativeKvAllSearchAction as AllAction,
    NativeKvAllSearchDelivery as AllDelivery, NativeKvAllSearchReply as AllReply,
    NativeKvAllSearchRequest as AllRequest, NativeKvAllSearchTarget as AllTarget,
    NativeKvSearchDelivery, NativeKvSearchRequest, NativeKvStringSearchAction as Action,
    NativeKvStringSearchBatch as Batch, NativeKvStringSearchDelivery as Delivery,
    NativeKvStringSearchError as Error, NativeKvStringSearchOutcome as Outcome,
    NativeKvStringSearchOwner as Owner, NativeKvStringSearchReply as Reply,
    NativeKvStringSearchRequest as Request,
};
use rune::{
    col, row, text,
    tok::{self, type_},
    El, Key, Mods, TextEdit, Tx,
};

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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Mode {
    #[default]
    Key,
    Value,
    All,
}

struct Hit {
    key: String,
    origin: Origin,
    // All receives a bounded preview in the same typed batch as this key.
    // String Value keeps its previous key-only presentation.
    preview: Option<String>,
}

enum Pending {
    Value(Request, Receiver<Delivery>),
    All(AllRequest, Receiver<AllDelivery>),
}

enum Receipt {
    Value(Delivery),
    All(AllDelivery),
}

#[derive(Default)]
pub(super) struct Search {
    owner: Option<Owner>,
    attached: bool,
    all_supported: bool,
    pending: Option<Pending>,
    mode: Mode,
    waiting_mode: Option<(Mode, bool)>,
    mark_mode_epoch: u64,
    draft: TextEdit,
    all_draft: TextEdit,
    run: u64,
    lease: Option<u64>,
    phase: Phase,
    hits: Vec<Hit>,
    seen: BTreeSet<(Origin, String)>,
    error: Option<Error>,
    local_limit: bool,
    all_scanned: Option<u64>,
    reconnect: bool,
}

impl Search {
    fn clear_results(&mut self) {
        self.hits.clear();
        self.seen.clear();
        self.error = None;
        self.local_limit = false;
        self.all_scanned = None;
    }

    fn draft(&self) -> &TextEdit {
        if self.mode == Mode::All {
            &self.all_draft
        } else {
            &self.draft
        }
    }

    fn draft_mut(&mut self) -> &mut TextEdit {
        if self.mode == Mode::All {
            &mut self.all_draft
        } else {
            &mut self.draft
        }
    }

    pub(super) fn mark_mode_epoch(&self) -> Option<u64> {
        (self.mode == Mode::Key && self.waiting_mode.is_none()).then_some(self.mark_mode_epoch)
    }

    pub(super) fn review_mode_epoch(&self) -> Option<u64> {
        self.waiting_mode.is_none().then_some(self.mark_mode_epoch)
    }

    fn apply_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mark_mode_epoch = self.mark_mode_epoch.wrapping_add(1);
        }
        self.mode = mode;
        if !self.reconnect {
            self.clear_results();
            self.phase = Phase::Unopened;
        }
    }

    fn clear_completed_all_from_query(
        &mut self,
        owner: &Owner,
        mode: Mode,
        run: u64,
        key: &Key,
    ) -> bool {
        if mode != Mode::All
            || self.mode != mode
            || self.run != run
            || self.owner.as_ref() != Some(owner)
            || !self.attached
            || !self.all_supported
            || self.phase != Phase::Complete
            || self.pending.is_some()
            || self.lease.is_some()
            || self.waiting_mode.is_some()
            || self.reconnect
            || self.all_draft.is_composing()
        {
            return false;
        }
        match key {
            Key::Escape => self.all_draft.clear(),
            Key::Enter if self.all_draft.text.trim().is_empty() => {}
            _ => return false,
        }
        // Same-mode presentation reset: no new host request and no focus change.
        self.apply_mode(Mode::All);
        true
    }

    fn settle_mode(&mut self) -> Option<(Mode, bool)> {
        if self.pending.is_some()
            || self.lease.is_some()
            || matches!(self.phase, Phase::Loading | Phase::Stopping)
        {
            return None;
        }
        let (mode, keyboard) = self.waiting_mode.take()?;
        self.apply_mode(mode);
        Some((mode, keyboard))
    }

    fn stop_available(&self) -> bool {
        self.attached
            && !self.reconnect
            && (self.phase == Phase::Loading || self.lease.is_some())
            && self.phase != Phase::Stopping
    }

    fn can_start(&self) -> bool {
        self.attached
            && !self.reconnect
            && self.lease.is_none()
            && self.pending.is_none()
            && !matches!(self.phase, Phase::Loading | Phase::Stopping)
            && self.waiting_mode.is_none()
            && !self.draft().text.trim().is_empty()
            && self.draft().text.trim().len() <= 256
    }

    fn require_reconnect(&mut self, error: Error) {
        self.clear_results();
        self.reconnect = true;
        self.lease = None;
        self.phase = Phase::Failed;
        self.error = Some(error);
    }

    fn accept_hits(
        &mut self,
        requested_lease: Option<u64>,
        lease: u64,
        outcome: Outcome,
        all_scanned: Option<u64>,
        hits: impl Iterator<Item = Hit>,
    ) {
        if requested_lease.is_some_and(|expected| expected != lease) {
            self.require_reconnect(Error::Invalid);
            return;
        }
        // The host validates this cumulative count. Do not sum batches or
        // substitute a local cap for the server’s scanned-key count.
        if let Some(scanned) = all_scanned {
            self.all_scanned = Some(scanned);
        }
        for hit in hits {
            let identity = (hit.origin, hit.key.clone());
            if self.seen.contains(&identity) {
                continue;
            }
            if self.hits.len() == MAX_HITS {
                self.local_limit = true;
                break;
            }
            self.seen.insert(identity);
            self.hits.push(hit);
        }
        self.phase = match outcome {
            Outcome::More => Phase::Partial,
            Outcome::Complete => {
                if self.local_limit {
                    Phase::Limited
                } else {
                    Phase::Complete
                }
            }
            Outcome::Limit => Phase::Limited,
            Outcome::Cancelled => Phase::Stopped,
        };
        self.lease = (self.phase == Phase::Partial).then_some(lease);
    }

    fn accept_batch(&mut self, requested_lease: Option<u64>, batch: Batch) {
        self.accept_hits(
            requested_lease,
            batch.lease,
            batch.outcome,
            None,
            batch.hits.into_iter().map(|hit| Hit {
                key: hit.key,
                origin: Origin::StringValue,
                preview: None,
            }),
        );
    }

    fn completed_cancel(&mut self) {
        self.lease = None;
        self.phase = Phase::Stopped;
        self.error = None;
    }

    fn failed_operation(&mut self, starting: bool, error: Error) {
        match error {
            Error::Stale => {
                // Only an exact echoed operation calls this reducer. An
                // already terminal/busy-retired lease cannot be reused.
                self.clear_results();
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(Error::Stale);
            }
            error @ (Error::Busy | Error::Invalid) if starting => {
                // Rejected before admission; we acquired no lease to cancel.
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(error);
            }
            error @ (Error::Failed(_) | Error::PermissionDenied) => {
                self.clear_results();
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(error);
            }
            error => self.require_reconnect(error),
        }
    }

    fn complete(&mut self, action: Action, result: Result<Reply, Error>) {
        match (action, result) {
            (Action::Attach, Ok(Reply::Attached)) => {
                self.attached = true;
                if self.reconnect {
                    self.require_reconnect(Error::Unavailable);
                }
            }
            (Action::Cancel { .. }, Ok(Reply::Cancelled)) => self.completed_cancel(),
            (Action::Start { .. }, Ok(Reply::Batch(batch))) => self.accept_batch(None, batch),
            (Action::Next { lease }, Ok(Reply::Batch(batch))) => {
                self.accept_batch(Some(lease), batch)
            }
            (Action::Attach, Err(_)) => self.attached = false,
            (action, Err(error)) => {
                self.failed_operation(matches!(action, Action::Start { .. }), error)
            }
            _ => self.require_reconnect(Error::Invalid),
        }
    }

    fn complete_all(&mut self, action: AllAction, result: Result<AllReply, Error>) {
        match (action, result) {
            (AllAction::Cancel { .. }, Ok(AllReply::Cancelled)) => self.completed_cancel(),
            (
                action @ (AllAction::Start { .. } | AllAction::Next { .. }),
                Ok(AllReply::Batch(batch)),
            ) => {
                let expected = match action {
                    AllAction::Next { lease } => Some(lease),
                    _ => None,
                };
                self.accept_hits(
                    expected,
                    batch.lease,
                    batch.outcome,
                    Some(batch.scanned_keys),
                    batch.hits.into_iter().map(|hit| Hit {
                        key: hit.key,
                        origin: hit.origin,
                        preview: Some(hit.preview),
                    }),
                );
            }
            (action, Err(error)) => {
                self.failed_operation(matches!(action, AllAction::Start { .. }), error)
            }
            _ => self.require_reconnect(Error::Invalid),
        }
    }

    fn accept_delivery(&mut self, delivery: Receipt) -> bool {
        let exact = match (&self.pending, &delivery) {
            (Some(Pending::Value(expected, _)), Receipt::Value(receipt)) => {
                expected == &receipt.request
            }
            (Some(Pending::All(expected, _)), Receipt::All(receipt)) => {
                expected == &receipt.request
            }
            _ => false,
        };
        if !exact {
            return false;
        }
        self.pending = None;
        match delivery {
            Receipt::Value(receipt) => self.complete(receipt.request.action, receipt.result),
            Receipt::All(receipt) => self.complete_all(receipt.request.action, receipt.result),
        }
        true
    }

    fn all_cancel_target(&self) -> Option<AllTarget> {
        if let Some(lease) = self.lease {
            return Some(AllTarget::Lease(lease));
        }
        let Some(Pending::All(request, _)) = &self.pending else {
            return None;
        };
        matches!(request.action, AllAction::Start { .. }).then_some(AllTarget::PendingStart {
            request_id: request.request_id,
        })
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

fn request<A>(vm: &mut KvWorkbench, owner: Owner, action: A) -> Option<NativeKvSearchRequest<A>> {
    vm.sequence = vm.sequence.checked_add(1)?;
    Some(NativeKvSearchRequest {
        owner,
        request_id: vm.sequence,
        action,
    })
}

// Poll the two independently typed mailboxes identically. A closed channel
// still reports the exact operation, so it cannot settle a newer scan.
fn receive<A: Clone, R>(
    expected: &NativeKvSearchRequest<A>,
    receiver: &Receiver<NativeKvSearchDelivery<A, R>>,
) -> Result<NativeKvSearchDelivery<A, R>, TryRecvError> {
    match receiver.try_recv() {
        Err(TryRecvError::Disconnected) => Ok(NativeKvSearchDelivery {
            request: expected.clone(),
            result: Err(Error::Unavailable),
        }),
        value => value,
    }
}

fn send(state: &mut AppState, message: Request) {
    let receiver = state.desktop.begin_native_kv_string_search(message.clone());
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    vm.string_search.pending = match receiver {
        Some(rx) => Some(Pending::Value(message, rx)),
        None => {
            vm.string_search
                .complete(message.action, Err(Error::Unavailable));
            vm.string_search_reconnect |= vm.string_search.reconnect;
            None
        }
    };
}

fn send_all(state: &mut AppState, message: AllRequest) {
    let receiver = state.desktop.begin_native_kv_all_search(message.clone());
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    vm.string_search.pending = match receiver {
        Some(rx) => Some(Pending::All(message, rx)),
        None => {
            vm.string_search
                .complete_all(message.action, Err(Error::Unavailable));
            vm.string_search_reconnect |= vm.string_search.reconnect;
            None
        }
    };
}

pub(super) fn retire(state: &mut AppState) {
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    vm.tools.retire_delete_review();
    let previous = std::mem::take(&mut vm.string_search);
    let Some(owner) = previous.owner else {
        return;
    };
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
    let rebound = state
        .native_kv
        .as_ref()
        .is_some_and(|vm| vm.string_search.owner != owner);
    if rebound {
        retire(state);
        if owner.is_some() {
            let Some(vm) = state.native_kv.as_mut() else {
                return true;
            };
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
    let Some(vm) = state.native_kv.as_mut() else {
        return rebound;
    };
    let search = &mut vm.string_search;
    let Some(pending) = search.pending.as_ref() else {
        if let Some((mode, keyboard)) = search.settle_mode() {
            tx.focus(mode_focus(mode), keyboard);
            return true;
        }
        return rebound;
    };
    let received = match pending {
        Pending::Value(expected, rx) => receive(expected, rx).map(Receipt::Value),
        Pending::All(expected, rx) => receive(expected, rx).map(Receipt::All),
    };
    let Ok(receipt) = received else {
        tx.wake_after(Duration::from_millis(30));
        return rebound;
    };
    let attached_owner = match &receipt {
        Receipt::Value(delivery) if delivery.request.action == Action::Attach => {
            Some(delivery.request.owner.clone())
        }
        _ => None,
    };
    if !search.accept_delivery(receipt) {
        // An unexpected echo cannot authorize UI or consume a newer operation.
        tx.wake_after(Duration::from_millis(30));
        return rebound;
    }
    if let Some(owner) = attached_owner.filter(|_| search.attached) {
        search.all_supported = state.desktop.native_kv_all_search_supported(&owner);
    }
    if let Some((mode, keyboard)) = search.settle_mode() {
        tx.focus(mode_focus(mode), keyboard);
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

fn mode_focus(mode: Mode) -> &'static str {
    if mode == Mode::Key {
        "native-kv-pattern"
    } else {
        QUERY
    }
}

fn show_mode(state: &mut AppState, tx: &mut Tx, owner: &Owner, mode: Mode) {
    if !current(state, owner) {
        return;
    }
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    let search = &mut vm.string_search;
    if mode == Mode::All && !search.all_supported {
        return;
    }
    if search.mode == mode && search.waiting_mode.is_none() {
        tx.focus(mode_focus(mode), tx.by_keys());
        return;
    }
    vm.tools.retire_delete_review();
    if search.stop_available() {
        search.waiting_mode = Some((mode, tx.by_keys()));
        let run = search.run;
        stop(state, owner, run);
        return;
    }
    if search.phase == Phase::Stopping {
        search.waiting_mode = Some((mode, tx.by_keys()));
        return;
    }
    search.apply_mode(mode);
    tx.focus(mode_focus(mode), tx.by_keys());
}

fn start(state: &mut AppState, owner: &Owner, mode: Mode, run: u64) {
    if !current(state, owner) {
        return;
    }
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    let search = &vm.string_search;
    let query = search.draft().text.trim().to_owned();
    if search.mode != mode
        || search.run != run
        || mode == Mode::Key
        || (mode == Mode::All && !search.all_supported)
        || !search.can_start()
        || search.draft().is_composing()
        || !vm.can_change_view()
    {
        return;
    }
    let search = &mut vm.string_search;
    search.run = search.run.wrapping_add(1);
    search.clear_results();
    search.phase = Phase::Loading;
    if search.mode == Mode::All {
        if let Some(message) = request(vm, owner.clone(), AllAction::Start { query }) {
            send_all(state, message);
        }
    } else if let Some(message) = request(vm, owner.clone(), Action::Start { query }) {
        send(state, message);
    }
}

fn next(state: &mut AppState, owner: &Owner, run: u64) {
    if !current(state, owner) {
        return;
    }
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    let search = &mut vm.string_search;
    if search.mode == Mode::Key
        || search.run != run
        || search.phase != Phase::Partial
        || search.pending.is_some()
        || search.local_limit
        || search.waiting_mode.is_some()
    {
        return;
    }
    let Some(lease) = search.lease else {
        return;
    };
    search.phase = Phase::Loading;
    search.error = None;
    if search.mode == Mode::All {
        if let Some(message) = request(vm, owner.clone(), AllAction::Next { lease }) {
            send_all(state, message);
        }
    } else if let Some(message) = request(vm, owner.clone(), Action::Next { lease }) {
        send(state, message);
    }
}

fn stop(state: &mut AppState, owner: &Owner, run: u64) {
    if !current(state, owner) {
        return;
    }
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    let search = &mut vm.string_search;
    if search.mode == Mode::Key || search.run != run || !search.stop_available() {
        return;
    }
    let lease = search.lease;
    let all_target = if search.mode == Mode::All {
        let Some(target) = search.all_cancel_target() else {
            search.require_reconnect(Error::Invalid);
            vm.string_search_reconnect = true;
            return;
        };
        Some(target)
    } else {
        None
    };
    search.phase = Phase::Stopping;
    search.error = None;
    // Replace the active scan receiver so a late batch cannot paint after
    // Stop. All's pending Start is cancelled with its original request ID.
    if let Some(target) = all_target {
        if let Some(message) = request(vm, owner.clone(), AllAction::Cancel { target }) {
            send_all(state, message);
        }
    } else if let Some(message) = request(vm, owner.clone(), Action::Cancel { lease }) {
        send(state, message);
    }
}

fn open_hit(state: &mut AppState, owner: &Owner, mode: Mode, run: u64, key: &str, origin: Origin) {
    if !current(state, owner)
        || !state.native_kv.as_ref().is_some_and(|vm| {
            let search = &vm.string_search;
            search.mode == mode
                && search.run == run
                && search.waiting_mode.is_none()
                && search.seen.contains(&(origin, key.to_owned()))
        })
    {
        return;
    }
    state.kv_select(key.to_owned());
}

fn status(search: &Search) -> &'static str {
    if search.reconnect {
        return if matches!(
            search.error,
            Some(Error::Quarantined {
                permission_denied: true
            })
        ) {
            "This connection is not allowed to search String values. Reconnect before trying again."
        } else {
            "The search lease could not be verified. Reconnect before trying again."
        };
    }
    let all = search.mode == Mode::All;
    match search.phase {
        Phase::Unopened if all => "Search key names and String values by a literal substring.",
        Phase::Unopened => "Search String values by a literal substring.",
        Phase::Loading if all => "Searching key names and String values…",
        Phase::Loading => "Searching String values…",
        Phase::Partial if search.local_limit => {
            "Display limit reached. Stop this search before starting another."
        }
        Phase::Partial if search.hits.is_empty() => {
            "No matches in the batches read yet. Continue to scan more keys."
        }
        Phase::Partial => "More batches are available.",
        Phase::Complete if search.hits.is_empty() && all => {
            "No matches within the scanned key names and String values."
        }
        Phase::Complete if search.hits.is_empty() => "No matches within the scanned String values.",
        Phase::Complete if all => "Search All completed.",
        Phase::Complete => "String value search completed.",
        Phase::Limited => "Search limit reached. These results are partial.",
        Phase::Stopping => "Stopping this value search…",
        Phase::Stopped => "Value search stopped. Any shown results are partial.",
        Phase::Failed => match search.error.as_ref() {
            Some(Error::Busy) => "Another Redis value search is active.",
            Some(Error::PermissionDenied) => {
                "This connection is not allowed to search String values."
            }
            Some(Error::Stale) => "This value search is no longer active.",
            Some(Error::Unavailable) => "String value search is unavailable.",
            Some(Error::Invalid) => "Redis did not accept the value search.",
            _ => "Redis could not finish the value search.",
        },
    }
}

/// Preserve printable characters from the bounded receipt without letting
/// line breaks or control characters escape the single preview line.
fn preview_line(preview: &str) -> String {
    let mut label = String::with_capacity(preview.len());
    for ch in preview.chars() {
        if ch.is_control() {
            label.extend(ch.escape_default());
        } else {
            label.push(ch);
        }
    }
    label
}

const ALL_SCOPE: &str =
    "Search key names and String values. The scan and each value preview are bounded.";
const ALL_QUERY_TOO_LONG: &str = "Enter at most 256 bytes.";

#[derive(Debug, PartialEq, Eq)]
struct AllHeading {
    status: &'static str,
    facts: Option<(u64, usize)>,
    query_too_long: bool,
}

fn all_heading(search: &Search) -> Option<AllHeading> {
    if search.mode != Mode::All {
        return None;
    }
    Some(AllHeading {
        status: if search.phase == Phase::Unopened {
            ALL_SCOPE
        } else {
            status(search)
        },
        facts: search
            .all_scanned
            .map(|scanned| (scanned, search.hits.len())),
        query_too_long: search.draft().text.trim().len() > 256,
    })
}

#[path = "native_kv_string_search/presentation.rs"]
mod presentation;
pub(super) use presentation::left_view;
#[cfg(test)]
#[path = "native_kv_string_search/tests.rs"]
mod tests;
