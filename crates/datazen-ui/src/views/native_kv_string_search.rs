//! Native workbench’s typed, owned String Value and Search All. Key SCAN
//! and the connection-wide text tool retain their existing presentation.
use std::{
    collections::BTreeSet,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

use datazen_ui_api::{
    NativeKvAllMatchOrigin as AllOrigin, NativeKvAllSearchAction as AllAction,
    NativeKvAllSearchDelivery as AllDelivery, NativeKvAllSearchReply as AllReply,
    NativeKvAllSearchRequest as AllRequest, NativeKvAllSearchTarget as AllTarget,
    NativeKvStringSearchAction as Action, NativeKvStringSearchBatch as Batch,
    NativeKvStringSearchDelivery as Delivery, NativeKvStringSearchError as Error,
    NativeKvStringSearchOutcome as Outcome, NativeKvStringSearchOwner as Owner,
    NativeKvStringSearchReply as Reply, NativeKvStringSearchRequest as Request,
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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Origin {
    Key,
    StringValue,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Attach,
    Start,
    Next,
    Cancel,
    Retire,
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

    fn failed_operation(&mut self, operation: Operation, error: Error) {
        match error {
            _ if operation == Operation::Attach => self.attached = false,
            Error::Stale => {
                // Only an exact echoed operation calls this reducer. An
                // already terminal/busy-retired lease cannot be reused.
                self.clear_results();
                self.lease = None;
                self.phase = Phase::Failed;
                self.error = Some(Error::Stale);
            }
            error @ (Error::Busy | Error::Invalid) if operation == Operation::Start => {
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
        let operation = match &action {
            Action::Attach => Operation::Attach,
            Action::Start { .. } => Operation::Start,
            Action::Next { .. } => Operation::Next,
            Action::Cancel { .. } => Operation::Cancel,
            Action::Retire => Operation::Retire,
        };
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
            (_, Err(error)) => self.failed_operation(operation, error),
            _ => self.require_reconnect(Error::Invalid),
        }
    }

    fn complete_all(&mut self, action: AllAction, result: Result<AllReply, Error>) {
        let operation = match &action {
            AllAction::Start { .. } => Operation::Start,
            AllAction::Next { .. } => Operation::Next,
            AllAction::Cancel { .. } => Operation::Cancel,
        };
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
                    batch.hits.into_iter().map(|hit| {
                        let origin = match hit.origin {
                            AllOrigin::Key => Origin::Key,
                            AllOrigin::StringValue => Origin::StringValue,
                        };
                        Hit {
                            key: hit.key,
                            origin,
                            preview: Some(hit.preview),
                        }
                    }),
                );
            }
            (_, Err(error)) => self.failed_operation(operation, error),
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

fn request(vm: &mut KvWorkbench, owner: Owner, action: Action) -> Option<Request> {
    vm.sequence = vm.sequence.checked_add(1)?;
    Some(Request {
        owner,
        request_id: vm.sequence,
        action,
    })
}

fn send(state: &mut AppState, message: Request) {
    let receiver = state.desktop.begin_native_kv_string_search(message.clone());
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    vm.string_search.pending = receiver.map(|receiver| Pending::Value(message.clone(), receiver));
    if vm.string_search.pending.is_none() {
        vm.string_search
            .complete(message.action, Err(Error::Unavailable));
        vm.string_search_reconnect |= vm.string_search.reconnect;
    }
}

fn request_all(vm: &mut KvWorkbench, owner: Owner, action: AllAction) -> Option<AllRequest> {
    vm.sequence = vm.sequence.checked_add(1)?;
    Some(AllRequest {
        owner,
        request_id: vm.sequence,
        action,
    })
}

fn send_all(state: &mut AppState, message: AllRequest) {
    let receiver = state.desktop.begin_native_kv_all_search(message.clone());
    let Some(vm) = state.native_kv.as_mut() else {
        return;
    };
    vm.string_search.pending = receiver.map(|receiver| Pending::All(message.clone(), receiver));
    if vm.string_search.pending.is_none() {
        vm.string_search
            .complete_all(message.action, Err(Error::Unavailable));
        vm.string_search_reconnect |= vm.string_search.reconnect;
    }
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
        Pending::Value(expected, receiver) => {
            receiver.try_recv().map(Receipt::Value).or_else(|error| {
                if error == TryRecvError::Disconnected {
                    Ok(Receipt::Value(Delivery {
                        request: expected.clone(),
                        result: Err(Error::Unavailable),
                    }))
                } else {
                    Err(error)
                }
            })
        }
        Pending::All(expected, receiver) => {
            receiver.try_recv().map(Receipt::All).or_else(|error| {
                if error == TryRecvError::Disconnected {
                    Ok(Receipt::All(AllDelivery {
                        request: expected.clone(),
                        result: Err(Error::Unavailable),
                    }))
                } else {
                    Err(error)
                }
            })
        }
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
    let vm = state.native_kv.as_mut().expect("owned workbench");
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
    let vm = state.native_kv.as_mut().expect("owned workbench");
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
        if let Some(message) = request_all(vm, owner.clone(), AllAction::Start { query }) {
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
    let vm = state.native_kv.as_mut().expect("owned workbench");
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
        if let Some(message) = request_all(vm, owner.clone(), AllAction::Next { lease }) {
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
    let vm = state.native_kv.as_mut().expect("owned workbench");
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
        if let Some(message) = request_all(vm, owner.clone(), AllAction::Cancel { target }) {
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

fn all_header(heading: AllHeading, dark: bool, actions: Option<El>) -> El {
    let k = crate::ui::kit::kit(dark);
    let facts = heading.facts.map(|(scanned, shown)| {
        row()
            .key("native-kv-search-all-facts")
            .gap(8.0)
            .center_y()
            .child(
                text(format!("{scanned} scanned"))
                    .key("native-kv-search-all-scanned")
                    .font(k.ty.mono)
                    .color(k.c.text_muted),
            )
            .child(
                text(format!("{shown} hits shown"))
                    .key("native-kv-search-all-shown")
                    .font(type_::LABEL)
                    .color(k.c.text_muted),
            )
    });
    let status = row()
        .role("status")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .children(facts)
        .child(
            text(heading.status)
                .key("native-kv-value-status")
                .min_w(0.0)
                .shrink()
                .font(type_::LABEL)
                .color(k.c.text_base)
                .wrap(),
        )
        .children(heading.query_too_long.then(|| {
            text(ALL_QUERY_TOO_LONG)
                .key("native-kv-search-all-query-length")
                .min_w(0.0)
                .font(type_::LABEL)
                .color(k.c.warning.fg)
                .wrap()
        }));
    col()
        .key("native-kv-search-all-header")
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(4.0)
        .gap(3.0)
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(status)
        .children(actions)
}

fn all_result(
    key_id: &str,
    idx: usize,
    hit: &Hit,
    label: String,
    origin_label: &str,
    aria: String,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    let ink = match hit.origin {
        Origin::Key => k.c.text_accent,
        Origin::StringValue => k.c.success.fg,
    };
    let preview = preview_line(hit.preview.as_deref().unwrap_or_default());
    col()
        .key(key_id)
        .w_full()
        .min_w(0.0)
        .h(54.0)
        .px(12.0)
        .py(6.0)
        .gap(2.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .hover(k.c.surface_raised)
        .role("button")
        .focusable(true)
        .label(aria)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(5.0)
                .center_y()
                .child(
                    text(label)
                        .font(k.ty.mono)
                        .color(theme.text)
                        .min_w(0.0)
                        .grow(1.0)
                        .shrink()
                        .truncate(),
                )
                .child(
                    row()
                        .key(format!("native-kv-search-origin-chip-{idx}"))
                        .px(5.0)
                        .h(17.0)
                        .center_y()
                        .radius(4.0)
                        .fill(k.alpha(ink, 0.12))
                        .child(
                            text(origin_label.to_owned())
                                .key(format!("native-kv-search-origin-{idx}"))
                                .font(k.ty.text_xsmall)
                                .color(ink),
                        ),
                ),
        )
        .child(
            text(preview)
                .key(format!("native-kv-search-preview-{idx}"))
                .w_full()
                .min_w(0.0)
                .font(k.ty.mono)
                .color(theme.text_secondary)
                .truncate(),
        )
}

pub(super) fn left_view(
    vm: &KvWorkbench,
    theme: tok::Theme,
    dark: bool,
    console: bool,
    key_view: El,
    key_toggle: El,
) -> El {
    let search = &vm.string_search;
    let Some(owner) =
        pane_owner(vm).filter(|owner| search.attached && search.owner.as_ref() == Some(owner))
    else {
        return col()
            .h_full()
            .min_h(0.0)
            .gap(4.0)
            .child(row().child(key_toggle))
            .child(key_view.min_h(0.0).grow(1.0));
    };
    let mut controls = row()
        .key("native-kv-search-modes")
        .w_full()
        .min_w(0.0)
        .min_h(if search.mode == Mode::Key { 28.0 } else { 40.0 })
        .center_y()
        .gap(4.0)
        .flex_wrap();
    for (key, label, mode) in [
        ("native-kv-search-mode-key", "Key", Mode::Key),
        ("native-kv-search-mode-value", "String Value", Mode::Value),
        ("native-kv-search-mode-all", "All", Mode::All),
    ] {
        if mode == Mode::All && !search.all_supported {
            continue;
        }
        let owner = owner.clone();
        controls = controls.child(
            control(key, label, theme)
                .focus_selected(search.mode == mode)
                .on_press_tx(move |s: &mut AppState, tx| show_mode(s, tx, &owner, mode)),
        );
    }
    let base = col()
        .key("native-kv-search-pane")
        .w(if console { 248.0 } else { 310.0 })
        .h_full()
        .min_h(0.0)
        .gap(4.0);
    if search.mode == Mode::Key {
        let refresh = row()
            .key("native-kv-key-refresh")
            .w(28.0)
            .h(28.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(theme.control_off)
            .label("Refresh keys")
            .help("Refresh keys")
            .role("button")
            .focusable(true)
            .child(rune::icon(&crate::icons::ICON_REFRESH, 14.0).color(theme.text));
        let refresh = if vm.can_refresh_keys() {
            refresh.on_press(move |state: &mut AppState| {
                if mounted_owner(state).as_ref() != Some(&owner) {
                    return;
                }
                let request = state.native_kv.as_mut().and_then(|vm| {
                    (vm.string_search.mode == Mode::Key)
                        .then(|| vm.refresh_keys())
                        .flatten()
                });
                if let Some(request) = request {
                    state.dispatch_kv(request);
                }
            })
        } else {
            refresh.disabled(true).focusable(false)
        };
        return base
            .child(controls.child(key_toggle).child(refresh))
            .child(key_view.min_h(0.0).shrink().grow(1.0))
            .children(super::loaded_marks::refresh_hint(vm, dark));
    }
    let keydown_owner = owner.clone();
    let edit_owner = owner.clone();
    let run = search.run;
    let mode = search.mode;
    let (label, placeholder) = if mode == Mode::All {
        ("Search key names and String values", "Literal substring")
    } else {
        ("Search String values", "Value substring")
    };
    let field = TextField::new(QUERY, search.draft())
        .height(28.0)
        .label(label)
        .placeholder(placeholder)
        .on_edit(move |s: &mut AppState| {
            if current(s, &edit_owner)
                && s.native_kv
                    .as_ref()
                    .is_some_and(|vm| vm.string_search.mode == mode)
            {
                s.native_kv
                    .as_mut()
                    .expect("owned workbench")
                    .string_search
                    .draft_mut()
            } else {
                &mut s.native_kv_unused_input
            }
        })
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.mods != Mods::default()
                || !matches!(ev.key, Key::Enter | Key::Escape)
                || !current(s, &keydown_owner)
                || !s.native_kv.as_ref().is_some_and(|vm| {
                    vm.string_search.mode == mode
                        && vm.string_search.run == run
                        && !vm.string_search.draft().is_composing()
                })
            {
                return false;
            }
            if tx.key_repeat() {
                return true;
            }
            if s.native_kv.as_mut().is_some_and(|vm| {
                vm.string_search
                    .clear_completed_all_from_query(&keydown_owner, mode, run, &ev.key)
            }) {
                return true;
            }
            if ev.key == Key::Enter {
                start(s, &keydown_owner, mode, run);
            } else if s
                .native_kv
                .as_ref()
                .is_some_and(|vm| vm.string_search.stop_available())
            {
                stop(s, &keydown_owner, run);
            } else if let Some(vm) = s.native_kv.as_mut() {
                if vm.string_search.pending.is_none() {
                    vm.string_search.draft_mut().clear();
                }
            }
            true
        })
        .build(dark)
        .grow(1.0)
        .min_w(0.0);
    let field = if mode == Mode::All {
        field.description(ALL_SCOPE).help(ALL_SCOPE)
    } else {
        field
    };
    let start_owner = owner.clone();
    let can_start = search.can_start();
    let start_button = control("native-kv-value-start", "Search", theme);
    let start_button = if can_start {
        start_button.on_press(move |s: &mut AppState| start(s, &start_owner, mode, run))
    } else {
        start_button.disabled(true).focusable(false)
    };
    let search_row = row()
        .key("native-kv-value-search-row")
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(4.0)
        .child(field)
        .child(start_button);
    let mut actions = row().gap(4.0).flex_wrap();
    let has_continue = search.phase == Phase::Partial && !search.local_limit;
    let has_stop = search.stop_available();
    if has_continue {
        let owner = owner.clone();
        actions = actions.child(
            control("native-kv-value-next", "Continue", theme)
                .on_press(move |s: &mut AppState| next(s, &owner, run)),
        );
    }
    if has_stop {
        let owner = owner.clone();
        actions = actions.child(
            control("native-kv-value-stop", "Stop", theme)
                .on_press(move |s: &mut AppState| stop(s, &owner, run)),
        );
    }
    let mut results = col()
        .gap(if mode == Mode::All { 0.0 } else { 4.0 })
        .w_full();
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
        let origin = hit.origin;
        let origin_label = match origin {
            Origin::Key => "Key",
            Origin::StringValue => "String value",
        };
        let aria = if mode == Mode::All {
            format!("{label} ({origin_label})")
        } else {
            label.clone()
        };
        let item = if mode == Mode::All {
            all_result(&key_id, idx, hit, label, origin_label, aria, theme, dark)
        } else {
            row()
                .key(&key_id)
                .w_full()
                .min_w(0.0)
                .h(28.0)
                .px(8.0)
                .center_y()
                .fill(theme.control_off)
                .radius(6.0)
                .role("button")
                .focusable(true)
                .label(aria)
                .child(text(label).color(theme.text).min_w(0.0).truncate())
        };
        results = results.child(
            item.on_press(move |s: &mut AppState| open_hit(s, &owner, mode, run, &key, origin)),
        );
    }
    let panel = base.key("native-kv-list").child(controls).child(search_row);
    let panel = if let Some(heading) = all_heading(search) {
        panel.child(all_header(
            heading,
            dark,
            (has_continue || has_stop).then_some(actions),
        ))
    } else {
        panel
            .child(
                text(if search.draft().text.trim().len() > 256 {
                    "Enter at most 256 bytes."
                } else {
                    "String values only. The scan and per-value sample are bounded."
                })
                .font(type_::LABEL)
                .color(theme.text_secondary)
                .wrap(),
            )
            .child(
                text(status(search))
                    .key("native-kv-value-status")
                    .color(theme.text)
                    .wrap(),
            )
            .child(actions)
    };
    panel.child(
        col()
            .key("native-kv-value-results")
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(results),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        NativeKvAllSearchBatch as AllBatch, NativeKvAllSearchHit as AllHit,
        NativeKvStringSearchHit as StringHit,
    };

    fn batch(lease: u64, outcome: Outcome, keys: &[&str]) -> Batch {
        Batch {
            lease,
            scanned_keys: keys.len() as u64,
            outcome,
            hits: keys
                .iter()
                .map(|key| StringHit {
                    key: (*key).into(),
                    preview: String::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn completed_all_query_clear_resets_presentation_only() {
        let owner = Owner {
            connection_id: "synthetic".into(),
            session_generation: 1,
            db_index: 2,
            pane_id: "pane".into(),
            view_epoch: 7,
        };
        for (key, query) in [(Key::Escape, "sample"), (Key::Enter, "  ")] {
            let mut search = Search {
                owner: Some(owner.clone()),
                attached: true,
                all_supported: true,
                mode: Mode::All,
                run: 3,
                draft: TextEdit::new("value draft"),
                all_draft: TextEdit::new(query),
                ..Search::default()
            };
            search.accept_hits(
                None,
                4,
                Outcome::Complete,
                Some(1),
                [Hit {
                    key: "sample".into(),
                    origin: Origin::Key,
                    preview: Some("sample".into()),
                }]
                .into_iter(),
            );

            assert!(!search.clear_completed_all_from_query(&owner, Mode::All, 2, &key));
            assert!(!search.clear_completed_all_from_query(
                &Owner {
                    view_epoch: 6,
                    ..owner.clone()
                },
                Mode::All,
                3,
                &key
            ));
            search.reconnect = true;
            assert!(!search.clear_completed_all_from_query(&owner, Mode::All, 3, &key));
            search.reconnect = false;
            search.phase = Phase::Partial;
            search.lease = Some(4);
            assert!(!search.clear_completed_all_from_query(&owner, Mode::All, 3, &key));
            assert!(search.stop_available());
            search.phase = Phase::Complete;
            search.lease = None;

            assert!(search.clear_completed_all_from_query(&owner, Mode::All, 3, &key));
            assert!(search.phase == Phase::Unopened);
            assert!(
                search.hits.is_empty() && search.seen.is_empty() && search.all_scanned.is_none()
            );
            assert!(search.pending.is_none() && search.lease.is_none());
            assert_eq!(search.draft.text, "value draft");
            assert!(search.all_draft.text.trim().is_empty());
            assert_eq!(search.mode, Mode::All);
            assert_eq!(search.run, 3);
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
        assert_eq!(
            search
                .hits
                .iter()
                .map(|hit| hit.key.as_str())
                .collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert!(search.lease.is_none());
        assert!(status(&search).contains("partial"));
    }

    #[test]
    fn terminal_next_or_cancel_stale_releases_exact_lease_but_not_unverified_receipt() {
        for action in [Action::Next { lease: 4 }, Action::Cancel { lease: Some(4) }] {
            let mut search = Search {
                attached: true,
                draft: TextEdit::new("sample"),
                ..Search::default()
            };
            search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
            assert!(search.stop_available());
            search.complete(action, Err(Error::Stale));
            assert!(search.hits.is_empty());
            assert!(search.lease.is_none() && !search.stop_available());
            assert!(search.pending.is_none() && search.can_start());
        }
        let mut search = Search {
            attached: true,
            draft: TextEdit::new("sample"),
            ..Search::default()
        };
        search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
        search.accept_batch(Some(4), batch(5, Outcome::Complete, &["other"]));
        assert!(
            search.hits.is_empty() && !search.seen.contains(&(Origin::StringValue, "other".into()))
        );
        assert!(search.reconnect && !search.can_start() && !search.stop_available());
    }

    #[test]
    fn confirmed_next_failure_can_retry_but_busy_or_quarantine_never_stops_an_unverified_lease() {
        let mut search = Search {
            attached: true,
            draft: TextEdit::new("sample"),
            ..Search::default()
        };
        search.complete(
            Action::Start {
                query: "sample".into(),
            },
            Err(Error::Busy),
        );
        assert!(status(&search).starts_with("Another"));
        assert!(!search.stop_available() && search.can_start());
        search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
        search.complete(
            Action::Next { lease: 4 },
            Err(Error::Failed("confirmed cleanup".into())),
        );
        assert!(search.lease.is_none() && search.pending.is_none());
        assert!(!search.stop_available() && search.can_start());
        search.complete(
            Action::Start { query: "x".into() },
            Err(Error::PermissionDenied),
        );
        assert!(status(&search).contains("not allowed") && search.can_start());
        search.complete(
            Action::Start { query: "x".into() },
            Err(Error::Quarantined {
                permission_denied: true,
            }),
        );
        assert!(status(&search).contains("not allowed") && status(&search).contains("Reconnect"));
        assert!(!search.stop_available() && !search.can_start());
    }

    #[test]
    fn cancel_replaces_pending_operation_and_old_echo_cannot_unlock_the_field() {
        use std::sync::mpsc;
        let owner = Owner {
            connection_id: "synthetic".into(),
            session_generation: 1,
            db_index: 0,
            pane_id: "pane".into(),
            view_epoch: 2,
        };
        let old = Request {
            owner: owner.clone(),
            request_id: 3,
            action: Action::Next { lease: 4 },
        };
        let stop = Request {
            owner,
            request_id: 4,
            action: Action::Cancel { lease: Some(4) },
        };
        let (_tx, receiver) = mpsc::channel();
        let mut search = Search {
            attached: true,
            draft: TextEdit::new("sample"),
            lease: Some(4),
            pending: Some(Pending::Value(stop.clone(), receiver)),
            phase: Phase::Stopping,
            ..Search::default()
        };
        assert!(!search.accept_delivery(Receipt::Value(Delivery {
            request: old,
            result: Ok(Reply::Batch(batch(4, Outcome::Complete, &["late"]))),
        })));
        assert!(search.pending.is_some() && !search.can_start() && !search.stop_available());
        assert!(search.hits.is_empty());
        assert!(search.accept_delivery(Receipt::Value(Delivery {
            request: stop.clone(),
            result: Err(Error::Stale)
        })));
        assert!(search.pending.is_none() && search.can_start() && !search.stop_available());
        assert!(!search.accept_delivery(Receipt::Value(Delivery {
            request: stop,
            result: Ok(Reply::Cancelled)
        })));
    }

    #[test]
    fn all_uses_typed_origin_and_exact_key_for_stable_dedup_under_retention_cap() {
        let hit = |key: &str, origin| AllHit {
            key: key.into(),
            origin,
            preview: String::new(),
        };
        let mut search = Search {
            mode: Mode::All,
            ..Search::default()
        };
        search.complete_all(
            AllAction::Start {
                query: "sample".into(),
            },
            Ok(AllReply::Batch(AllBatch {
                lease: 8,
                scanned_keys: 2,
                outcome: Outcome::More,
                hits: vec![
                    hit("same", AllOrigin::Key),
                    hit("same", AllOrigin::StringValue),
                ],
            })),
        );
        let mut hits = vec![
            hit("same", AllOrigin::StringValue),
            hit("same", AllOrigin::Key),
        ];
        hits.extend((0..MAX_HITS).map(|i| hit(&format!("other-{i}"), AllOrigin::Key)));
        search.complete_all(
            AllAction::Next { lease: 8 },
            Ok(AllReply::Batch(AllBatch {
                lease: 8,
                scanned_keys: MAX_HITS as u64 + 2,
                outcome: Outcome::Complete,
                hits,
            })),
        );
        assert_eq!(search.hits.len(), MAX_HITS);
        assert_eq!(search.hits[0].key, "same");
        assert_eq!(search.hits[0].origin, Origin::Key);
        assert_eq!(search.hits[1].key, "same");
        assert_eq!(search.hits[1].origin, Origin::StringValue);
        assert!(search.local_limit && status(&search).contains("partial"));
        assert!(search.lease.is_none());
    }

    #[test]
    fn mode_switch_waits_for_exact_all_pending_start_cancel() {
        use std::sync::mpsc;
        let owner = Owner {
            connection_id: "synthetic".into(),
            session_generation: 5,
            db_index: 0,
            pane_id: "db0".into(),
            view_epoch: 6,
        };
        let opening = AllRequest {
            owner: owner.clone(),
            request_id: 7,
            action: AllAction::Start {
                query: "sample".into(),
            },
        };
        let (_tx, receiver) = mpsc::channel();
        let mut search = Search {
            attached: true,
            all_supported: true,
            mode: Mode::All,
            phase: Phase::Loading,
            waiting_mode: Some((Mode::Value, true)),
            pending: Some(Pending::All(opening.clone(), receiver)),
            ..Search::default()
        };
        assert!(search.settle_mode().is_none() && !search.can_start());
        let target = search
            .all_cancel_target()
            .expect("pending request ID is our target");
        assert!(matches!(target, AllTarget::PendingStart { request_id: 7 }));
        let cancel = AllRequest {
            owner,
            request_id: 8,
            action: AllAction::Cancel { target },
        };
        let (_tx, receiver) = mpsc::channel();
        search.pending = Some(Pending::All(cancel.clone(), receiver));
        search.phase = Phase::Stopping;
        assert!(!search.accept_delivery(Receipt::All(AllDelivery {
            request: opening,
            result: Err(Error::Stale),
        })));
        assert!(search.settle_mode().is_none());
        assert!(search.accept_delivery(Receipt::All(AllDelivery {
            request: cancel,
            result: Ok(AllReply::Cancelled),
        })));
        assert_eq!(search.settle_mode(), Some((Mode::Value, true)));
        assert_eq!(search.mode, Mode::Value);
        assert!(search.hits.is_empty() && search.pending.is_none());
    }

    #[test]
    fn all_presentation_uses_only_accepted_cumulative_stats_and_exact_previews() {
        let hit = |key: &str, origin, preview: &str| AllHit {
            key: key.into(),
            origin,
            preview: preview.into(),
        };
        let mut search = Search {
            mode: Mode::All,
            ..Search::default()
        };
        assert_eq!(search.all_scanned, None);
        search.complete_all(
            AllAction::Start {
                query: "sample".into(),
            },
            Ok(AllReply::Batch(AllBatch {
                lease: 5,
                scanned_keys: 0,
                outcome: Outcome::More,
                hits: vec![],
            })),
        );
        assert_eq!(search.all_scanned, Some(0));
        search.complete_all(
            AllAction::Next { lease: 5 },
            Ok(AllReply::Batch(AllBatch {
                lease: 5,
                scanned_keys: 4,
                outcome: Outcome::More,
                hits: vec![
                    hit("same", AllOrigin::Key, "same"),
                    hit("same", AllOrigin::StringValue, "preview 界\n"),
                ],
            })),
        );
        search.complete_all(
            AllAction::Next { lease: 5 },
            Ok(AllReply::Batch(AllBatch {
                lease: 5,
                scanned_keys: 9,
                outcome: Outcome::Limit,
                hits: vec![hit(
                    "same",
                    AllOrigin::StringValue,
                    "duplicate cannot overwrite",
                )],
            })),
        );
        assert_eq!(search.all_scanned, Some(9));
        assert_eq!(search.hits.len(), 2);
        assert_eq!(search.hits[0].preview.as_deref(), Some("same"));
        assert_eq!(search.hits[1].preview.as_deref(), Some("preview 界\n"));
        assert_eq!(preview_line("preview 界\n"), r"preview 界\n");
        assert!(status(&search).contains("partial"));
        search.apply_mode(Mode::Value);
        assert_eq!(search.all_scanned, None);
        assert!(search.hits.is_empty());
        search.accept_batch(None, batch(7, Outcome::Complete, &["value-key"]));
        assert_eq!(search.all_scanned, None);
        assert!(search.hits[0].preview.is_none());
    }

    #[test]
    fn all_header_preserves_idle_scope_and_shows_only_accepted_facts_and_real_status() {
        let mut search = Search {
            mode: Mode::All,
            ..Search::default()
        };
        let heading = all_heading(&search).unwrap();
        assert_eq!(heading.status, ALL_SCOPE);
        assert_eq!(heading.facts, None);
        assert!(!heading.query_too_long);
        search.complete_all(
            AllAction::Start {
                query: "sample".into(),
            },
            Ok(AllReply::Batch(AllBatch {
                lease: 3,
                scanned_keys: 0,
                outcome: Outcome::More,
                hits: vec![],
            })),
        );
        let heading = all_heading(&search).unwrap();
        assert_eq!(heading.facts, Some((0, 0)));
        assert!(heading.status.contains("Continue"));
        search.all_draft = TextEdit::new("界".repeat(100));
        assert!(all_heading(&search).unwrap().query_too_long);
        search.complete_all(
            AllAction::Cancel {
                target: AllTarget::Lease(3),
            },
            Ok(AllReply::Cancelled),
        );
        let heading = all_heading(&search).unwrap();
        assert_eq!(heading.facts, Some((0, 0)));
        assert!(heading.status.contains("stopped"));
        search.apply_mode(Mode::Value);
        assert!(all_heading(&search).is_none());
    }
}
