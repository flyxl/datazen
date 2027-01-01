//! One physical search slot shared with the legacy tools lane. A painted pane
//! has no authority: only the active, monotonically attached controller route
//! can admit a left request. Driver task IDs never cross the UI boundary.
use datazen_driver_bundle::key_value::{inspection, requests as kv, NAME as ENGINE};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_driver_bundle::key_value::replies::{aborted, search_page, SearchField, SearchPage};
use datazen_ui_api::native_kv::{KvRead, KvTool};
use datazen_ui_api::{
    NativeKvAllMatchOrigin as Origin, NativeKvAllSearchAction as AllAction,
    NativeKvAllSearchBatch as AllBatch, NativeKvAllSearchHit as AllHit,
    NativeKvAllSearchReply as AllReply, NativeKvAllSearchRequest as AllRequest,
    NativeKvAllSearchTarget as AllTarget, NativeKvStringSearchAction as Action,
    NativeKvStringSearchBatch as Batch, NativeKvStringSearchError as Error,
    NativeKvStringSearchHit as Hit, NativeKvStringSearchOutcome as Outcome,
    NativeKvStringSearchOwner as Owner, NativeKvStringSearchReply as Reply,
    NativeKvStringSearchRequest as Request,
};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

use super::LiveSession;

const MAX_KEYS: u64 = 2048;
const BYTE_BUDGET: u64 = 524288;
const PEEK: u64 = 4096;
const COUNT: u64 = 64;
const SCAN_BUDGET: kv::ScanBudget = kv::ScanBudget {
    max_keys: MAX_KEYS,
    bytes: BYTE_BUDGET,
    peek: PEEK,
    count: COUNT,
};
type Result<T> = std::result::Result<T, Error>;

#[derive(Default)]
pub(super) struct Gate {
    owner: Option<Owner>,
    last_epoch: Option<u64>,
    last_request: u64,
    sequence: u64,
    active: Option<Slot>,
    legacy_inflight: bool,
    quarantined: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    StringValue,
    All,
}

struct Slot {
    owner: Owner,
    mode: Mode,
    start_request_id: u64,
    lease: u64,
    query: String,
    continued: bool,
    pending: Option<u64>,
    retired: bool,
    task: Option<String>,
    cursor: u64,
    scanned: u64,
}

pub(super) enum Work {
    Scan { lease: u64 },
    Retire { lease: u64, reply: Reply },
}
pub(super) enum Admission {
    Ready(Reply),
    Work(Work),
}

impl Gate {
    pub(super) fn begin_legacy(&mut self) -> Result<()> {
        if let Some(permission_denied) = self.quarantined {
            return Err(Error::Quarantined { permission_denied });
        }
        if self.active.is_some() || self.legacy_inflight {
            return Err(Error::Busy);
        }
        self.legacy_inflight = true;
        Ok(())
    }

    fn admit(
        &mut self,
        request: &Request,
        legacy_active: bool,
        mode: Mode,
        exact_start: Option<u64>,
    ) -> Result<Admission> {
        if request.request_id == 0 {
            return Err(Error::Invalid);
        }
        if matches!(&request.action, Action::Attach) {
            if self
                .last_epoch
                .is_some_and(|epoch| request.owner.view_epoch <= epoch)
                || self.owner.is_some()
            {
                return Err(Error::Stale);
            }
            self.owner = Some(request.owner.clone());
            self.last_epoch = Some(request.owner.view_epoch);
            self.last_request = request.request_id;
            return Ok(Admission::Ready(Reply::Attached));
        }
        if self.owner.as_ref() != Some(&request.owner) || request.request_id <= self.last_request {
            return Err(Error::Stale);
        }
        self.last_request = request.request_id;
        match &request.action {
            Action::Attach => unreachable!(),
            Action::Retire => {
                self.owner = None;
                let Some(slot) = self.active.as_mut().filter(|s| s.owner == request.owner) else {
                    return Ok(Admission::Ready(Reply::Retired));
                };
                slot.retired = true;
                Ok(Admission::Work(Work::Retire {
                    lease: slot.lease,
                    reply: Reply::Retired,
                }))
            }
            Action::Cancel { lease } => {
                let Some(slot) = self
                    .active
                    .as_mut()
                    .filter(|s| s.owner == request.owner && s.mode == mode && !s.retired)
                else {
                    return Err(Error::Stale);
                };
                let matches = match lease {
                    Some(lease) => *lease == slot.lease,
                    None => {
                        !slot.continued
                            && match mode {
                                Mode::StringValue => true,
                                Mode::All => exact_start == Some(slot.start_request_id),
                            }
                    }
                };
                if !matches {
                    return Err(Error::Stale);
                }
                slot.retired = true;
                Ok(Admission::Work(Work::Retire {
                    lease: slot.lease,
                    reply: Reply::Cancelled,
                }))
            }
            Action::Start { query } => {
                let query = query.trim();
                if query.is_empty() || query.len() > 256 {
                    return Err(Error::Invalid);
                }
                if let Some(permission_denied) = self.quarantined {
                    return Err(Error::Quarantined { permission_denied });
                }
                if legacy_active || self.legacy_inflight || self.active.is_some() {
                    return Err(Error::Busy);
                }
                self.sequence = self.sequence.checked_add(1).ok_or(Error::Unavailable)?;
                self.active = Some(Slot {
                    owner: request.owner.clone(),
                    mode,
                    start_request_id: request.request_id,
                    lease: self.sequence,
                    query: query.to_owned(),
                    continued: false,
                    pending: Some(request.request_id),
                    retired: false,
                    task: None,
                    cursor: 0,
                    scanned: 0,
                });
                Ok(Admission::Work(Work::Scan {
                    lease: self.sequence,
                }))
            }
            Action::Next { lease } => {
                if let Some(permission_denied) = self.quarantined {
                    return Err(Error::Quarantined { permission_denied });
                }
                let Some(slot) = self.active.as_mut().filter(|s| {
                    s.lease == *lease && s.owner == request.owner && s.mode == mode && !s.retired
                }) else {
                    return Err(Error::Stale);
                };
                if slot.pending.is_some() {
                    return Err(Error::Busy);
                }
                if slot.task.is_none() || slot.cursor == 0 {
                    return Err(Error::Stale);
                }
                slot.continued = true;
                slot.pending = Some(request.request_id);
                Ok(Admission::Work(Work::Scan { lease: *lease }))
            }
        }
    }
}

/// Resolve against the true live key-value session, not the claimed DB string.
fn session_owner(session: &LiveSession, owner: &Owner) -> bool {
    session.has_kv_database(
        &owner.connection_id,
        owner.session_generation,
        owner.db_index,
    )
}

fn valid_pane(owner: &Owner) -> bool {
    !owner.pane_id.is_empty()
        && owner.pane_id.len() <= 128
        && !owner.pane_id.chars().any(char::is_control)
}

pub(super) fn all_supported(live: &Mutex<LiveSession>, owner: &Owner) -> bool {
    live.lock().is_ok_and(|session| {
        session_owner(&session, owner)
            && session.kv_state.string_search_standalone
            && valid_pane(owner)
    })
}

#[cfg(test)]
pub(super) fn admit(live: &Mutex<LiveSession>, request: &Request) -> Result<Admission> {
    admit_current(live, request).map(|(_, admission)| admission)
}

pub(super) fn admit_current(
    live: &Mutex<LiveSession>,
    request: &Request,
) -> Result<(u32, Admission)> {
    admit_mode(live, request, Mode::StringValue, None)
}

fn normalize_all(request: &AllRequest) -> (Request, Option<u64>) {
    let (action, exact_start) = match &request.action {
        AllAction::Start { query } => (
            Action::Start {
                query: query.clone(),
            },
            None,
        ),
        AllAction::Next { lease } => (Action::Next { lease: *lease }, None),
        AllAction::Cancel {
            target: AllTarget::Lease(lease),
        } => (
            Action::Cancel {
                lease: Some(*lease),
            },
            None,
        ),
        AllAction::Cancel {
            target: AllTarget::PendingStart { request_id },
        } => (Action::Cancel { lease: None }, Some(*request_id)),
    };
    (
        Request {
            owner: request.owner.clone(),
            request_id: request.request_id,
            action,
        },
        exact_start,
    )
}

#[cfg(test)]
pub(super) fn admit_all(live: &Mutex<LiveSession>, request: &AllRequest) -> Result<Work> {
    admit_all_current(live, request).map(|(_, work)| work)
}

pub(super) fn admit_all_current(
    live: &Mutex<LiveSession>,
    request: &AllRequest,
) -> Result<(u32, Work)> {
    let (request, exact_start) = normalize_all(request);
    match admit_mode(live, &request, Mode::All, exact_start)? {
        (activation, Admission::Work(work)) => Ok((activation, work)),
        (_, Admission::Ready(_)) => Err(Error::Unavailable),
    }
}

fn admit_mode(
    live: &Mutex<LiveSession>,
    request: &Request,
    mode: Mode,
    exact_start: Option<u64>,
) -> Result<(u32, Admission)> {
    let mut session = live.lock().map_err(|_| Error::Unavailable)?;
    if !session_owner(&session, &request.owner) {
        return Err(Error::Stale);
    }
    if !session.kv_state.string_search_standalone {
        return Err(Error::Unavailable);
    }
    if !valid_pane(&request.owner) {
        return Err(Error::Invalid);
    }
    let legacy_active = session.kv_state.legacy_search_active();
    let activation = session.generation;
    session
        .kv_state
        .string_search
        .admit(request, legacy_active, mode, exact_start)
        .map(|admission| (activation, admission))
}

fn decode_page(
    data: &Value,
    mode: Mode,
    scanned: u64,
    task: Option<&str>,
) -> Result<(SearchPage, Outcome)> {
    let page = search_page(data, mode == Mode::All, scanned, task)
        .map_err(|msg| Error::Failed(msg.into()))?;
    let outcome = if page.cancelled {
        Outcome::Cancelled
    } else if page.limit_hit {
        Outcome::Limit
    } else if page.done {
        Outcome::Complete
    } else {
        Outcome::More
    };
    Ok((page, outcome))
}

async fn command(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    request: kv::Request,
) -> Result<Value> {
    tokio::time::timeout(Duration::from_secs(8), request.execute(driver, handle))
        .await
        .map_err(|_| Error::Failed(format!("{ENGINE} search request timed out.")))?
        .map(|result| result.data)
        .map_err(|err| {
            if inspection::search_denied(&err) {
                Error::PermissionDenied
            } else {
                Error::Failed(format!("{ENGINE} value search failed."))
            }
        })
}

struct Route {
    port: Port,
    handle: ConnectionHandle,
}
enum Port {
    Driver(Arc<dyn DatabaseDriver>),
    #[cfg(test)]
    Recorder(Box<dyn Fn(&'static str, Value) -> Result<Value> + Send + Sync>),
}
impl Route {
    fn current(&self, session: &LiveSession, who: &Owner) -> bool {
        session_owner(session, who)
            && session
                .handle
                .as_ref()
                .is_some_and(|h| h.id == self.handle.id && h.pool_id == self.handle.pool_id)
    }
    async fn submit(&self, request: kv::Request) -> Result<Value> {
        match &self.port {
            Port::Driver(driver) => command(driver.as_ref(), &self.handle, request).await,
            #[cfg(test)]
            Port::Recorder(record) => {
                let (name, args) = request.into_parts();
                record(name, args)
            }
        }
    }
    async fn abort(&self, task: &str) -> Result<()> {
        let value = self.submit(kv::abort_scan(task)).await?;
        if aborted(&value) {
            Ok(())
        } else {
            Err(Error::Unavailable)
        }
    }
}

fn live_route(live: &Mutex<LiveSession>, owner: &Owner) -> Result<Route> {
    let route = {
        let session = live.lock().map_err(|_| Error::Unavailable)?;
        if !session_owner(&session, owner) {
            return Err(Error::Stale);
        }
        Route {
            port: Port::Driver(session.driver.clone().ok_or(Error::Unavailable)?),
            handle: session.handle.clone().ok_or(Error::Unavailable)?,
        }
    };
    Ok(route)
}

pub(super) async fn run(live: &Mutex<LiveSession>, request: &Request, work: Work) -> Result<Reply> {
    run_route(live, request, work, &live_route(live, &request.owner)?).await
}

pub(super) async fn run_all(
    live: &Mutex<LiveSession>,
    request: &AllRequest,
    work: Work,
) -> Result<AllReply> {
    let (request, _) = normalize_all(request);
    run_all_route(live, &request, work, &live_route(live, &request.owner)?).await
}

enum Execution {
    Control(Reply),
    Batch {
        lease: u64,
        batch: SearchPage,
        outcome: Outcome,
    },
}

async fn run_route(
    live: &Mutex<LiveSession>,
    request: &Request,
    work: Work,
    route: &Route,
) -> Result<Reply> {
    match run_route_mode(live, request, work, route, Mode::StringValue).await? {
        Execution::Control(reply) => Ok(reply),
        Execution::Batch {
            lease,
            batch,
            outcome,
        } => Ok(Reply::Batch(Batch {
            lease,
            scanned_keys: batch.scanned_keys,
            outcome,
            hits: batch
                .matched
                .into_iter()
                .map(|h| Hit {
                    key: h.key,
                    preview: h.preview,
                })
                .collect(),
        })),
    }
}

async fn run_all_route(
    live: &Mutex<LiveSession>,
    request: &Request,
    work: Work,
    route: &Route,
) -> Result<AllReply> {
    match run_route_mode(live, request, work, route, Mode::All).await? {
        Execution::Control(Reply::Cancelled) => Ok(AllReply::Cancelled),
        Execution::Control(_) => Err(Error::Unavailable),
        Execution::Batch {
            lease,
            batch,
            outcome,
        } => Ok(AllReply::Batch(AllBatch {
            lease,
            scanned_keys: batch.scanned_keys,
            outcome,
            hits: batch
                .matched
                .into_iter()
                .map(|h| AllHit {
                    key: h.key,
                    origin: match h.matched_in {
                        SearchField::Key => Origin::Key,
                        SearchField::Value => Origin::StringValue,
                    },
                    preview: h.preview,
                })
                .collect(),
        })),
    }
}

async fn run_route_mode(
    live: &Mutex<LiveSession>,
    request: &Request,
    work: Work,
    route: &Route,
    mode: Mode,
) -> Result<Execution> {
    let lease = match work {
        Work::Retire { lease, reply } => {
            retire(live, route, &request.owner, lease).await?;
            return Ok(Execution::Control(reply));
        }
        Work::Scan { lease } => lease,
    };
    let payload = {
        let mut session = live.lock().map_err(|_| Error::Unavailable)?;
        if !route.current(&session, &request.owner) {
            return Err(Error::Stale);
        }
        let gate = &mut session.kv_state.string_search;
        let current = gate.owner.as_ref() == Some(&request.owner);
        let slot = gate
            .active
            .as_mut()
            .filter(|s| {
                s.lease == lease
                    && s.owner == request.owner
                    && s.mode == mode
                    && s.pending == Some(request.request_id)
            })
            .ok_or(Error::Stale)?;
        if current && !slot.retired {
            Some((
                slot.task.clone(),
                slot.scanned,
                kv::scan_values(
                    slot.owner.db_index,
                    &slot.query,
                    "*",
                    mode == Mode::All,
                    slot.task.as_deref(),
                    slot.cursor,
                    SCAN_BUDGET,
                ),
            ))
        } else {
            // This reserved dispatch never started. A previous known task
            // still has to be aborted; no task implies no command ever ran.
            slot.pending = None;
            None
        }
    };
    let Some((expected_task, old_scanned, request_body)) = payload else {
        retire(live, route, &request.owner, lease).await?;
        return Err(Error::Stale);
    };
    let result = route
        .submit(request_body)
        .await
        .and_then(|value| decode_page(&value, mode, old_scanned, expected_task.as_deref()));
    let needs_retire = {
        let mut session = live.lock().map_err(|_| Error::Unavailable)?;
        if !route.current(&session, &request.owner) {
            return Err(Error::Stale);
        }
        let gate = &mut session.kv_state.string_search;
        let still_attached = gate.owner.as_ref() == Some(&request.owner);
        let slot = gate
            .active
            .as_mut()
            .filter(|s| {
                s.lease == lease
                    && s.owner == request.owner
                    && s.mode == mode
                    && s.pending == Some(request.request_id)
            })
            .ok_or(Error::Stale)?;
        slot.pending = None;
        match result {
            Ok((batch, outcome)) => {
                slot.task = Some(batch.task_id.clone());
                slot.cursor = batch.cursor;
                slot.scanned = batch.scanned_keys;
                let display = still_attached && !slot.retired;
                if outcome == Outcome::More && !display {
                    slot.retired = true;
                } else if outcome != Outcome::More {
                    gate.active = None;
                }
                if display {
                    return Ok(Execution::Batch {
                        lease,
                        batch,
                        outcome,
                    });
                }
                if outcome != Outcome::More {
                    return Err(Error::Stale);
                }
                Ok(())
            }
            Err(err) => {
                // Failed first reply may have registered a task before IO. No
                // token is available, so prohibit either owner until reconnect.
                if slot.task.is_none() {
                    let permission_denied = err == Error::PermissionDenied;
                    gate.quarantined = Some(permission_denied);
                    gate.active = None;
                    return Err(Error::Quarantined { permission_denied });
                }
                slot.retired = true;
                Err(err)
            }
        }
    };
    let cleanup = retire(live, route, &request.owner, lease).await;
    match needs_retire {
        Err(err) => {
            if cleanup.is_err() {
                let mut session = live.lock().map_err(|_| Error::Unavailable)?;
                if !route.current(&session, &request.owner) {
                    return Err(Error::Stale);
                }
                let gate = &mut session.kv_state.string_search;
                if let Some(denied) = &mut gate.quarantined {
                    *denied |= err == Error::PermissionDenied;
                    return Err(Error::Quarantined {
                        permission_denied: *denied,
                    });
                }
                cleanup?;
            }
            Err(err)
        }
        Ok(()) => {
            cleanup?;
            Err(Error::Stale)
        }
    }
}

async fn retire(live: &Mutex<LiveSession>, route: &Route, who: &Owner, lease: u64) -> Result<()> {
    let task = {
        let mut session = live.lock().map_err(|_| Error::Unavailable)?;
        if !route.current(&session, who) {
            return Err(Error::Stale);
        }
        let gate = &mut session.kv_state.string_search;
        if let Some(permission_denied) = gate.quarantined {
            return Err(Error::Quarantined { permission_denied });
        }
        let Some(slot) = gate
            .active
            .as_ref()
            .filter(|s| s.lease == lease && &s.owner == who)
        else {
            return Ok(());
        };
        if !slot.retired || slot.pending.is_some() {
            return Err(Error::Busy);
        }
        match slot.task.clone() {
            Some(task) => task,
            None => {
                gate.active = None;
                return Ok(());
            }
        }
    };
    let done = route.abort(&task).await;
    let mut session = live.lock().map_err(|_| Error::Unavailable)?;
    if !route.current(&session, who) {
        return Err(Error::Stale);
    }
    let gate = &mut session.kv_state.string_search;
    if !gate.active.as_ref().is_some_and(|s| {
        s.lease == lease && &s.owner == who && s.retired && s.task.as_deref() == Some(task.as_str())
    }) {
        return Err(Error::Stale);
    }
    match done {
        Ok(()) => {
            gate.active = None;
            Ok(())
        }
        Err(error) => {
            let permission_denied = error == Error::PermissionDenied;
            gate.quarantined = Some(permission_denied);
            Err(Error::Quarantined { permission_denied })
        }
    }
}

/// The right panel retains one displayed batch at a time. Never keep a
/// failed cursor eligible for a second SCAN; only a validated More reply
/// reconstructs this private continuation.
pub(super) struct LegacySearch {
    db: u32,
    query: String,
    pattern: String,
    task: String,
    cursor: u64,
    scanned: u64,
}
impl LegacySearch {
    pub(super) fn into_task(self) -> String {
        self.task
    }
}

fn legacy_current(session: &LiveSession, request: &KvRead, db: u32, route: &Route) -> bool {
    session.owns_kv_handle(request, db, &route.handle)
}

fn legacy_error(error: Error) -> String {
    match error {
        Error::Busy => format!("Another {ENGINE} value search owns this session."),
        Error::Stale => format!("This {ENGINE} search no longer owns the active session."),
        Error::PermissionDenied => format!("{ENGINE} denied permission to read values."),
        Error::Unavailable
        | Error::Quarantined {
            permission_denied: false,
        } => format!("{ENGINE} search is unavailable. Reconnect before retrying."),
        Error::Quarantined {
            permission_denied: true,
        } => format!("{ENGINE} denied permission to read values. Reconnect before retrying."),
        Error::Invalid => "Enter a value substring of at most 256 bytes.".into(),
        Error::Failed(message) => message,
    }
}

pub(super) async fn run_legacy(
    live: &Mutex<LiveSession>,
    request: &KvRead,
    db: u32,
    op: &KvTool,
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
) -> std::result::Result<Option<(bool, Value)>, String> {
    let route = Route {
        port: Port::Driver(driver),
        handle,
    };
    run_legacy_route(live, request, db, op, &route)
        .await
        .map_err(legacy_error)
}

async fn run_legacy_route(
    live: &Mutex<LiveSession>,
    request: &KvRead,
    db: u32,
    op: &KvTool,
    route: &Route,
) -> Result<Option<(bool, Value)>> {
    if let KvTool::SearchStart { query, pattern } = op {
        if query.trim().is_empty() || query.len() > 256 || pattern.len() > 512 {
            return Err(Error::Invalid);
        }
    }
    if !matches!(
        op,
        KvTool::SearchStart { .. } | KvTool::SearchNext | KvTool::SearchStop
    ) {
        return Err(Error::Invalid);
    }
    let prior = {
        let mut session = live.lock().map_err(|_| Error::Unavailable)?;
        if !legacy_current(&session, request, db, route) {
            return Err(Error::Stale);
        }
        let state = &mut session.kv_state;
        if state.search.as_ref().is_some_and(|search| search.db != db) {
            return Err(Error::Failed(
                "Switch back to the search's logical database first.".into(),
            ));
        }
        state.string_search.begin_legacy()?;
        state.search.take()
    };

    // In flight is held through the actual command and any exact cleanup.
    // Error tuples carry whether cleanup was absent/ambiguous, requiring a
    // quarantined handle even though the old cursor has already been dropped.
    let outcome: std::result::Result<_, (Error, bool)> = async {
        let (query, pattern, token, cursor, scanned) = match op {
            KvTool::SearchStop => {
                if let Some(old) = prior {
                    route.abort(&old.task).await.map_err(|err| (err, true))?;
                }
                return Ok((None, None));
            }
            KvTool::SearchStart { query, pattern } => {
                if let Some(old) = prior {
                    route.abort(&old.task).await.map_err(|err| (err, true))?;
                }
                (query.clone(), pattern.clone(), None, 0, 0)
            }
            KvTool::SearchNext => {
                let old = prior.ok_or((
                    Error::Failed("No further value-search results.".into()),
                    false,
                ))?;
                (
                    old.query,
                    old.pattern,
                    Some(old.task),
                    old.cursor,
                    old.scanned,
                )
            }
            _ => unreachable!(),
        };
        let raw = route
            .submit(kv::scan_values(
                db,
                &query,
                &pattern,
                false,
                token.as_deref(),
                cursor,
                SCAN_BUDGET,
            ))
            .await;
        let decoded = raw.and_then(|raw| {
            let (batch, outcome) = decode_page(&raw, Mode::StringValue, scanned, token.as_deref())?;
            Ok((raw, batch, outcome))
        });
        match decoded {
            Ok((raw, batch, outcome)) => {
                let more = outcome == Outcome::More;
                let next = more.then_some(LegacySearch {
                    db,
                    query,
                    pattern,
                    task: batch.task_id,
                    cursor: batch.cursor,
                    scanned: batch.scanned_keys,
                });
                Ok((Some((more, raw)), next))
            }
            Err(err) => {
                // Never use a token from a failed/malformed/mismatched reply.
                // Clean up only the exact pre-existing token. No token, or no
                // boolean true abort acknowledgement, requires reconnect.
                let quarantined = match token {
                    Some(task) => route.abort(&task).await.is_err(),
                    None => true,
                };
                Err((err, quarantined))
            }
        }
    }
    .await;

    let mut session = live.lock().map_err(|_| Error::Unavailable)?;
    if !legacy_current(&session, request, db, route) {
        return Err(Error::Stale);
    }
    let state = &mut session.kv_state;
    state.string_search.legacy_inflight = false;
    match outcome {
        Ok((reply, next)) => {
            state.search = next;
            Ok(reply)
        }
        Err((err, quarantined)) => {
            if quarantined {
                let permission_denied = err == Error::PermissionDenied;
                state.string_search.quarantined = Some(permission_denied);
                Err(Error::Quarantined { permission_denied })
            } else {
                Err(err)
            }
        }
    }
}

/// Keep monotonic request and lease counters across a workspace switch.
pub(super) async fn pause_slot(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    gate: &mut Gate,
) -> bool {
    if gate.quarantined.is_some() || gate.legacy_inflight {
        return false;
    }
    gate.owner = None;
    match gate.active.take().and_then(|slot| slot.task) {
        Some(task) => command(driver, handle, kv::abort_scan(&task)).await.is_ok(),
        None => true,
    }
}

pub(super) async fn close_slot(driver: &dyn DatabaseDriver, handle: &ConnectionHandle, gate: Gate) {
    if let Some(task) = gate.active.and_then(|s| s.task) {
        let _ = command(driver, handle, kv::abort_scan(&task)).await;
    }
}

#[cfg(test)]
#[path = "native_kv_string_search/tests.rs"]
mod tests;
