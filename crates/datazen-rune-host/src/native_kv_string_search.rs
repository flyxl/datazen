//! One physical search slot shared with the legacy tools lane. A painted pane
//! has no authority: only the active, monotonically attached controller route
//! can admit a left request. Driver task IDs never cross the UI boundary.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverError};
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
use serde::Deserialize;
use serde_json::{json, Value};

use super::LiveSession;

const MAX_KEYS: u64 = 2048;
const BYTE_BUDGET: u64 = 524288;
const PEEK: u64 = 4096;
const COUNT: u64 = 64;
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

/// Resolve against the true live Redis session, not the claimed DB string.
fn session_owner(session: &LiveSession, owner: &Owner) -> bool {
    session.connection.as_deref() == Some(owner.connection_id.as_str())
        && session.kv
            == Some((
                datazen_ui_api::native_kv::NativeKvDriver::Redis,
                owner.session_generation,
            ))
        && session.kv_state.databases.contains(&owner.db_index)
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriverBatch {
    task_id: String,
    cursor: u64,
    scanned_keys: u64,
    done: bool,
    limit_hit: bool,
    cancelled: bool,
    matched: Vec<DriverHit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriverHit {
    key: String,
    preview: String,
    matched_in: String,
}

impl DriverBatch {
    fn outcome(&self) -> Result<Outcome> {
        self.outcome_for(Mode::StringValue)
    }

    fn outcome_for(&self, mode: Mode) -> Result<Outcome> {
        if self.task_id.is_empty()
            || self.task_id.len() > 128
            || self.matched.iter().any(|h| match h.matched_in.as_str() {
                "value" => h.preview.len() > 512,
                "key" if mode == Mode::All => h.preview != h.key,
                _ => true,
            })
            || self.matched.len() as u64
                > self
                    .scanned_keys
                    .saturating_mul(if mode == Mode::All { 2 } else { 1 })
            || (self.cancelled && (self.cursor != 0 || self.limit_hit))
            || (!self.cancelled && self.done != (self.cursor == 0))
        {
            return Err(Error::Failed(
                "Redis returned an invalid search batch.".into(),
            ));
        }
        Ok(if self.cancelled {
            Outcome::Cancelled
        } else if self.limit_hit {
            Outcome::Limit
        } else if self.done {
            Outcome::Complete
        } else {
            Outcome::More
        })
    }
}

async fn command(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    name: &'static str,
    args: Value,
) -> Result<Value> {
    tokio::time::timeout(
        Duration::from_secs(8),
        driver.execute_command(handle, name, args),
    )
    .await
    .map_err(|_| Error::Failed("Redis search request timed out.".into()))?
    .map(|result| result.data)
    .map_err(|err| match err {
        DriverError::AuthenticationFailed(_) => Error::PermissionDenied,
        DriverError::QueryFailed(message)
            if message
                .split(|c: char| !c.is_ascii_alphabetic())
                .any(|word| {
                    matches!(
                        word,
                        "NOPERM" | "NOAUTH" | "NoPermission" | "AuthenticationRequired"
                    )
                }) =>
        {
            Error::PermissionDenied
        }
        _ => Error::Failed("Redis value search failed.".into()),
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
    async fn submit(&self, name: &'static str, args: Value) -> Result<Value> {
        match &self.port {
            Port::Driver(driver) => command(driver.as_ref(), &self.handle, name, args).await,
            #[cfg(test)]
            Port::Recorder(record) => record(name, args),
        }
    }
    async fn abort(&self, task: &str) -> Result<()> {
        let value = self.submit("scan_abort", json!({"taskId":task})).await?;
        if value["aborted"].as_bool() == Some(true) {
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
        batch: DriverBatch,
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
                .map(|h| {
                    let origin = if h.matched_in == "key" {
                        Origin::Key
                    } else {
                        Origin::StringValue
                    };
                    let end = h
                        .preview
                        .char_indices()
                        .map(|(i, _)| i)
                        .take_while(|i| *i <= 512)
                        .last()
                        .unwrap_or(0);
                    let end = if h.preview.len() <= 512 {
                        h.preview.len()
                    } else {
                        end
                    };
                    AllHit {
                        key: h.key,
                        origin,
                        preview: h.preview[..end].to_owned(),
                    }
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
                json!({
                    "dbIndex":slot.owner.db_index, "query":slot.query, "pattern":"*", "mode": if mode == Mode::All { "all" } else { "value" },
                    "taskId":slot.task, "cursor":slot.cursor, "maxKeys":MAX_KEYS,
                    "byteBudget":BYTE_BUDGET, "perValuePeek":PEEK, "count":COUNT,
                }),
            ))
        } else {
            // This reserved dispatch never started. A previous known task
            // still has to be aborted; no task implies no command ever ran.
            slot.pending = None;
            None
        }
    };
    let Some((expected_task, old_scanned, args)) = payload else {
        retire(live, route, &request.owner, lease).await?;
        return Err(Error::Stale);
    };
    let result = route
        .submit("scan_values", args)
        .await
        .and_then(|value| {
            serde_json::from_value::<DriverBatch>(value)
                .map_err(|_| Error::Failed("Redis returned an invalid search batch.".into()))
        })
        .and_then(|batch| {
            let outcome = batch.outcome_for(mode)?;
            if batch.scanned_keys < old_scanned
                || (mode == Mode::All
                    && batch.matched.len() as u64
                        > batch
                            .scanned_keys
                            .saturating_sub(old_scanned)
                            .saturating_mul(2))
                || expected_task
                    .as_ref()
                    .is_some_and(|id| id != &batch.task_id)
            {
                return Err(Error::Failed(
                    "Redis returned a mismatched search batch.".into(),
                ));
            }
            Ok((batch, outcome))
        });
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
    session.connection.as_deref() == Some(request.connection_id.as_str())
        && session.kv.map(|(_, generation)| generation) == Some(request.session_generation)
        && session.kv_state.databases.contains(&db)
        && session.handle.as_ref().is_some_and(|handle| {
            handle.id == route.handle.id && handle.pool_id == route.handle.pool_id
        })
}

fn legacy_error(error: Error) -> String {
    match error {
        Error::Busy => "Another Redis value search owns this session.".into(),
        Error::Stale => "This Redis search no longer owns the active session.".into(),
        Error::PermissionDenied => "Redis denied permission to read values.".into(),
        Error::Unavailable
        | Error::Quarantined {
            permission_denied: false,
        } => "Redis search is unavailable. Reconnect before retrying.".into(),
        Error::Quarantined {
            permission_denied: true,
        } => "Redis denied permission to read values. Reconnect before retrying.".into(),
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
            .submit(
                "scan_values",
                json!({
                    "dbIndex":db, "query":query, "pattern":pattern, "mode":"value",
                    "taskId":token, "cursor":cursor, "maxKeys":MAX_KEYS,
                    "byteBudget":BYTE_BUDGET, "perValuePeek":PEEK, "count":COUNT,
                }),
            )
            .await;
        let decoded = raw.and_then(|raw| {
            let batch = serde_json::from_value::<DriverBatch>(raw.clone())
                .map_err(|_| Error::Failed("Redis returned an invalid search batch.".into()))?;
            let outcome = batch.outcome()?;
            if batch.scanned_keys < scanned || token.as_ref().is_some_and(|id| id != &batch.task_id)
            {
                return Err(Error::Failed(
                    "Redis returned a mismatched search batch.".into(),
                ));
            }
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
        Some(task) => command(driver, handle, "scan_abort", json!({"taskId":task}))
            .await
            .is_ok(),
        None => true,
    }
}

pub(super) async fn close_slot(driver: &dyn DatabaseDriver, handle: &ConnectionHandle, gate: Gate) {
    if let Some(task) = gate.active.and_then(|s| s.task) {
        let _ = command(driver, handle, "scan_abort", json!({"taskId":task})).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_same_profile_open_retires_the_old_activation_reservation() {
        futures_executor::block_on(async {
            let live = env();
            let first = owner(0, 1);
            let attached = req(&first, 1, Action::Attach);
            assert!(matches!(
                admit_current(&live, &attached),
                Ok((_, Admission::Ready(_)))
            ));
            let old = req(&first, 2, start());
            let (activation, _) = admit_current(&live, &old).unwrap();
            // The earlier Open now takes the exact Redis attachment away
            // from admission, pauses it, and puts it back with a new activation.
            let mut previous = std::mem::take(&mut *live.lock().unwrap());
            let registry = crate::live::host_registry();
            let driver = registry.get(&"redis".to_owned()).await.unwrap();
            let unused_handle = ConnectionHandle {
                id: "unused".into(),
                pool_id: "unused".into(),
            };
            assert!(
                pause_slot(
                    driver.as_ref(),
                    &unused_handle,
                    &mut previous.kv_state.string_search
                )
                .await
            );
            previous.generation = activation + 1;
            *live.lock().unwrap() = previous;
            let second = Owner {
                view_epoch: first.view_epoch + 1,
                ..first
            };
            assert!(
                matches!(admit_current(&live, &req(&second, 3, Action::Attach)), Ok((now, Admission::Ready(_))) if now != activation)
            );
            assert!(
                matches!(admit_current(&live, &req(&second, 4, start())), Ok((now, Admission::Work(_))) if now != activation)
            );
        });
    }

    fn env() -> Arc<Mutex<LiveSession>> {
        let mut session = LiveSession::default();
        session.connection = Some("owned".into());
        session.kv = Some((datazen_ui_api::native_kv::NativeKvDriver::Redis, 7));
        session.handle = Some(handle());
        session.kv_state.databases = vec![0, 2];
        session.kv_state.string_search_standalone = true;
        Arc::new(Mutex::new(session))
    }
    fn handle() -> ConnectionHandle {
        ConnectionHandle {
            id: "h".into(),
            pool_id: "p".into(),
        }
    }
    fn owner(db: u32, epoch: u64) -> Owner {
        Owner {
            connection_id: "owned".into(),
            session_generation: 7,
            db_index: db,
            pane_id: format!("pane-{epoch}"),
            view_epoch: epoch,
        }
    }
    fn req(owner: &Owner, id: u64, action: Action) -> Request {
        Request {
            owner: owner.clone(),
            request_id: id,
            action,
        }
    }
    fn start() -> Action {
        Action::Start {
            query: "nEeDlE".into(),
        }
    }
    fn ready(r: Result<Admission>) -> Reply {
        match r {
            Ok(Admission::Ready(reply)) => reply,
            _ => panic!("expected immediate reply"),
        }
    }
    fn work(r: Result<Admission>) -> Work {
        match r {
            Ok(Admission::Work(work)) => work,
            _ => panic!("expected reserved work"),
        }
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
    }
    fn batch(id: &str, cursor: u64, key: &str) -> Value {
        json!({"taskId":id,"cursor":cursor,"scannedKeys":1,"done":cursor==0,
               "limitHit":false,"cancelled":false,
               "matched":[{"key":key,"preview":"nEeDlE","matchedIn":"value"}]})
    }

    fn all_req(owner: &Owner, request_id: u64, action: AllAction) -> AllRequest {
        AllRequest {
            owner: owner.clone(),
            request_id,
            action,
        }
    }

    fn all_work(result: Result<Work>) -> Work {
        match result {
            Ok(work) => work,
            Err(err) => panic!("unexpected All admission: {err:?}"),
        }
    }

    #[test]
    fn all_and_string_share_lease_but_cannot_operate_each_others_mode() {
        let live = env();
        let owner = owner(0, 1);
        assert!(all_supported(&live, &owner));
        live.lock().unwrap().kv_state.string_search_standalone = false;
        assert!(!all_supported(&live, &owner));
        live.lock().unwrap().kv_state.string_search_standalone = true;
        assert_eq!(
            ready(admit(&live, &req(&owner, 1, Action::Attach))),
            Reply::Attached
        );
        let request = all_req(
            &owner,
            2,
            AllAction::Start {
                query: "needle".into(),
            },
        );
        let reserved = all_work(admit_all(&live, &request));
        assert!(matches!(
            admit(&live, &req(&owner, 3, start())),
            Err(Error::Busy)
        ));
        assert!(matches!(
            admit(&live, &req(&owner, 4, Action::Cancel { lease: None })),
            Err(Error::Stale)
        ));
        assert!(matches!(
            admit_all(
                &live,
                &all_req(
                    &owner,
                    5,
                    AllAction::Cancel {
                        target: AllTarget::PendingStart { request_id: 3 },
                    }
                )
            ),
            Err(Error::Stale)
        ));
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(|command, args| match command {
                "scan_values" => {
                    assert_eq!(args["mode"], "all");
                    assert_eq!(args["dbIndex"], 0);
                    assert_eq!(args["count"], COUNT);
                    let key = "needle-clé";
                    Ok(
                        json!({"taskId":"owned-all","cursor":41,"scannedKeys":1,"done":false,
                        "limitHit":false,"cancelled":false,
                        "matched":[{"key":key,"preview":key,"matchedIn":"key"},
                                   {"key":key,"preview":"needle-value","matchedIn":"value"}]}),
                    )
                }
                "scan_abort" => {
                    assert_eq!(args["taskId"], "owned-all");
                    Ok(json!({"aborted":true}))
                }
                _ => panic!("unexpected command {command}"),
            })),
        };
        let (normalized, _) = normalize_all(&request);
        let rt = runtime();
        let AllReply::Batch(batch) = rt
            .block_on(run_all_route(&live, &normalized, reserved, &route))
            .unwrap()
        else {
            panic!("expected an All batch");
        };
        assert_eq!(
            batch
                .hits
                .iter()
                .map(|h| (h.key.as_str(), h.origin))
                .collect::<Vec<_>>(),
            vec![
                ("needle-clé", Origin::Key),
                ("needle-clé", Origin::StringValue)
            ]
        );
        assert!(matches!(
            admit(&live, &req(&owner, 6, Action::Next { lease: batch.lease })),
            Err(Error::Stale)
        ));
        assert!(matches!(
            admit(
                &live,
                &req(
                    &owner,
                    7,
                    Action::Cancel {
                        lease: Some(batch.lease)
                    }
                )
            ),
            Err(Error::Stale)
        ));
        assert!(matches!(
            live.lock().unwrap().kv_state.string_search.begin_legacy(),
            Err(Error::Busy)
        ));
        let cancel = all_req(
            &owner,
            8,
            AllAction::Cancel {
                target: AllTarget::Lease(batch.lease),
            },
        );
        let reserved = all_work(admit_all(&live, &cancel));
        let (normalized, _) = normalize_all(&cancel);
        assert_eq!(
            rt.block_on(run_all_route(&live, &normalized, reserved, &route)),
            Ok(AllReply::Cancelled)
        );

        let _string = work(admit(&live, &req(&owner, 9, start())));
        assert!(matches!(
            admit_all(
                &live,
                &all_req(
                    &owner,
                    10,
                    AllAction::Next {
                        lease: batch.lease + 1
                    }
                )
            ),
            Err(Error::Stale)
        ));
        assert!(matches!(
            admit_all(
                &live,
                &all_req(
                    &owner,
                    11,
                    AllAction::Cancel {
                        target: AllTarget::PendingStart { request_id: 9 },
                    }
                )
            ),
            Err(Error::Stale)
        ));
    }

    #[test]
    fn all_pending_cancel_targets_only_exact_start_and_never_dispatches_retired_work() {
        let live = env();
        let owner = owner(2, 1);
        ready(admit(&live, &req(&owner, 1, Action::Attach)));
        let request = all_req(
            &owner,
            2,
            AllAction::Start {
                query: "needle".into(),
            },
        );
        let pending = all_work(admit_all(&live, &request));
        let cancel = all_req(
            &owner,
            3,
            AllAction::Cancel {
                target: AllTarget::PendingStart { request_id: 2 },
            },
        );
        let cancel_work = all_work(admit_all(&live, &cancel));
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(|_, _| panic!("retired start did not dispatch"))),
        };
        let rt = runtime();
        let (request, _) = normalize_all(&request);
        let (cancel, _) = normalize_all(&cancel);
        assert_eq!(
            rt.block_on(run_all_route(&live, &request, pending, &route)),
            Err(Error::Stale)
        );
        assert_eq!(
            rt.block_on(run_all_route(&live, &cancel, cancel_work, &route)),
            Ok(AllReply::Cancelled)
        );
    }

    #[test]
    fn unknown_first_id_retirement_blocks_b_until_exact_abort_of_a() {
        let live = env();
        let a = owner(0, 1);
        let b = owner(2, 2);
        assert_eq!(
            ready(admit(&live, &req(&a, 1, Action::Attach))),
            Reply::Attached
        );
        let request_a = req(&a, 2, start());
        let first_a = work(admit(&live, &request_a));
        let during = live.clone();
        let old = a.clone();
        let new = b.clone();
        let trace = Arc::new(Mutex::new(Vec::new()));
        let recorder = trace.clone();
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(move |cmd, args| {
                recorder.lock().unwrap().push((cmd, args.clone()));
                if cmd == "scan_abort" {
                    assert_eq!(args, json!({"taskId":"task-a"}));
                    assert!(matches!(
                        admit(&during, &req(&new, 4, start())),
                        Err(Error::Busy)
                    ));
                    return Ok(json!({"aborted":true}));
                }
                assert_eq!(cmd, "scan_values");
                if args["dbIndex"] == 0 {
                    assert!(args["taskId"].is_null());
                    let _queued = work(admit(&during, &req(&old, 3, Action::Retire)));
                    assert_eq!(
                        ready(admit(&during, &req(&new, 1, Action::Attach))),
                        Reply::Attached
                    );
                    assert!(matches!(
                        admit(&during, &req(&new, 2, start())),
                        Err(Error::Busy)
                    ));
                    assert!(matches!(
                        admit(&during, &req(&old, 4, Action::Next { lease: 1 })),
                        Err(Error::Stale)
                    ));
                    return Ok(batch("task-a", 19, "old-hit"));
                }
                assert_eq!(args["dbIndex"], 2);
                assert!(args["taskId"].is_null());
                Ok(batch("task-b", 0, "db2-hit"))
            })),
        };
        let rt = runtime();
        assert_eq!(
            rt.block_on(run_route(&live, &request_a, first_a, &route)),
            Err(Error::Stale)
        );
        let request_b = req(&b, 5, start());
        let second = work(admit(&live, &request_b));
        let Reply::Batch(batch) = rt
            .block_on(run_route(&live, &request_b, second, &route))
            .unwrap()
        else {
            panic!("expected real B batch");
        };
        assert_eq!(batch.outcome, Outcome::Complete);
        assert_eq!(batch.hits[0].key, "db2-hit");
        let trace = trace.lock().unwrap();
        assert_eq!(
            trace.iter().map(|(cmd, _)| *cmd).collect::<Vec<_>>(),
            ["scan_values", "scan_abort", "scan_values"]
        );
    }

    #[test]
    fn known_cancel_never_aborts_b_and_legacy_contends() {
        let live = env();
        let a = owner(0, 1);
        let b = owner(2, 2);
        ready(admit(&live, &req(&a, 1, Action::Attach)));
        live.lock().unwrap().kv_state.string_search.legacy_inflight = true;
        assert!(matches!(
            admit(&live, &req(&a, 2, start())),
            Err(Error::Busy)
        ));
        live.lock().unwrap().kv_state.string_search.legacy_inflight = false;
        let events = Arc::new(Mutex::new(Vec::new()));
        let sent = events.clone();
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(move |cmd, args| {
                sent.lock().unwrap().push((cmd, args.clone()));
                if cmd == "scan_abort" {
                    assert_eq!(args, json!({"taskId":"task-a"}));
                    return Ok(json!({"aborted":true}));
                }
                if args["dbIndex"] == 0 {
                    Ok(batch("task-a", 22, "a"))
                } else {
                    Ok(batch("task-b", 0, "b"))
                }
            })),
        };
        let rt = runtime();
        let ra = req(&a, 3, start());
        let wa = work(admit(&live, &ra));
        let Reply::Batch(a_batch) = rt.block_on(run_route(&live, &ra, wa, &route)).unwrap() else {
            panic!("expected search batch");
        };
        assert_eq!(
            live.lock().unwrap().kv_state.string_search.begin_legacy(),
            Err(Error::Busy)
        );
        assert!(matches!(
            admit(
                &live,
                &req(
                    &a,
                    4,
                    Action::Next {
                        lease: a_batch.lease + 1
                    }
                )
            ),
            Err(Error::Stale)
        ));
        let cancel = req(
            &a,
            5,
            Action::Cancel {
                lease: Some(a_batch.lease),
            },
        );
        let w = work(admit(&live, &cancel));
        let _also_retire = work(admit(&live, &req(&a, 6, Action::Retire)));
        ready(admit(&live, &req(&b, 1, Action::Attach)));
        assert!(matches!(
            admit(&live, &req(&b, 2, start())),
            Err(Error::Busy)
        ));
        assert_eq!(
            rt.block_on(run_route(&live, &cancel, w, &route)),
            Ok(Reply::Cancelled)
        );
        let rb = req(&b, 3, start());
        let wb = work(admit(&live, &rb));
        assert!(matches!(
            admit(
                &live,
                &req(
                    &a,
                    7,
                    Action::Cancel {
                        lease: Some(a_batch.lease)
                    }
                )
            ),
            Err(Error::Stale)
        ));
        assert!(matches!(
            rt.block_on(run_route(&live, &rb, wb, &route)),
            Ok(Reply::Batch(Batch {
                outcome: Outcome::Complete,
                ..
            }))
        ));
        assert_eq!(events.lock().unwrap().len(), 3);
    }

    #[test]
    fn unknown_token_error_quarantines_instead_of_using_unconditional_abort() {
        let live = env();
        let a = owner(0, 1);
        let b = owner(2, 2);
        ready(admit(&live, &req(&a, 1, Action::Attach)));
        let r = req(&a, 2, start());
        let w = work(admit(&live, &r));
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(|cmd, _| {
                assert_eq!(cmd, "scan_values");
                Err(Error::PermissionDenied)
            })),
        };
        assert_eq!(
            runtime().block_on(run_route(&live, &r, w, &route)),
            Err(Error::Quarantined {
                permission_denied: true
            })
        );
        ready(admit(&live, &req(&a, 3, Action::Retire)));
        ready(admit(&live, &req(&b, 1, Action::Attach)));
        assert!(matches!(
            admit(&live, &req(&b, 2, start())),
            Err(Error::Quarantined {
                permission_denied: true
            })
        ));
    }
    #[test]
    fn continuation_uses_only_the_owned_driver_token_and_limit_is_not_empty_success() {
        let live = env();
        let a = owner(0, 1);
        ready(admit(&live, &req(&a, 1, Action::Attach)));
        let trace = Arc::new(Mutex::new(Vec::new()));
        let recorder = trace.clone();
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(move |cmd, args| {
                assert_eq!(cmd, "scan_values");
                assert_eq!(args["maxKeys"], MAX_KEYS);
                assert_eq!(args["byteBudget"], BYTE_BUDGET);
                assert_eq!(args["perValuePeek"], PEEK);
                let mut seen = recorder.lock().unwrap();
                seen.push(args.clone());
                if seen.len() == 1 {
                    assert!(args["taskId"].is_null());
                    assert_eq!(args["cursor"], 0);
                    return Ok(batch("task-a", 33, "first"));
                }
                assert_eq!(args["taskId"], "task-a");
                assert_eq!(args["cursor"], 33);
                Ok(json!({"taskId":"task-a","cursor":78,"scannedKeys":200,
                      "done":false,"limitHit":true,"cancelled":false,"matched":[]}))
            })),
        };
        let rt = runtime();
        let first = req(&a, 2, start());
        let w = work(admit(&live, &first));
        let Reply::Batch(first) = rt.block_on(run_route(&live, &first, w, &route)).unwrap() else {
            panic!("expected search batch");
        };
        assert_eq!(first.outcome, Outcome::More);
        let next = req(&a, 3, Action::Next { lease: first.lease });
        let w = work(admit(&live, &next));
        let Reply::Batch(last) = rt.block_on(run_route(&live, &next, w, &route)).unwrap() else {
            panic!("expected search limit");
        };
        assert_eq!(last.outcome, Outcome::Limit);
        assert!(last.hits.is_empty());
        assert_eq!(last.scanned_keys, 200);
        assert!(matches!(
            admit(&live, &req(&a, 4, Action::Next { lease: first.lease })),
            Err(Error::Stale)
        ));
        assert_eq!(trace.lock().unwrap().len(), 2);
    }

    fn right_request(id: u64) -> KvRead {
        KvRead {
            connection_id: "owned".into(),
            session_generation: 7,
            request_id: id,
            db_index: Some(0),
            kind: datazen_ui_api::native_kv::KvReadKind::Tool(KvTool::SearchNext),
        }
    }

    #[test]
    fn legacy_failed_next_drops_cursor_and_only_aborts_exact_original_token() {
        for issue in ["wrong", "missing", "timeout", "error"] {
            for ack in [json!(true), json!(false), json!("true")] {
                let live = env();
                let a = owner(0, 1);
                ready(admit(&live, &req(&a, 1, Action::Attach)));
                let trace = Arc::new(Mutex::new(Vec::new()));
                let recorded = trace.clone();
                let acknowledged = ack.as_bool() == Some(true);
                let route = Route {
                    handle: handle(),
                    port: Port::Recorder(Box::new(move |cmd, args| {
                        let mut events = recorded.lock().unwrap();
                        events.push((cmd, args.clone()));
                        match (cmd, events.len()) {
                            ("scan_values", 1) => Ok(batch("original", 19, "first")),
                            ("scan_values", 2) => {
                                assert_eq!(args["taskId"], "original");
                                assert_eq!(args["cursor"], 19);
                                match issue {
                                    "wrong" => Ok(batch("replacement", 0, "not-owned")),
                                    "missing" => {
                                        let mut value = batch("original", 0, "invalid");
                                        value.as_object_mut().unwrap().remove("taskId");
                                        Ok(value)
                                    }
                                    "timeout" => {
                                        Err(Error::Failed("Redis search request timed out.".into()))
                                    }
                                    _ => Err(Error::PermissionDenied),
                                }
                            }
                            ("scan_abort", 3) => {
                                assert_eq!(args, json!({"taskId":"original"}));
                                Ok(json!({"aborted":ack.clone()}))
                            }
                            _ => panic!("a stale right cursor dispatched after error"),
                        }
                    })),
                };
                let rt = runtime();
                let right_start = KvTool::SearchStart {
                    query: "needle".into(),
                    pattern: "*".into(),
                };
                assert!(matches!(
                    rt.block_on(run_legacy_route(
                        &live,
                        &right_request(1),
                        0,
                        &right_start,
                        &route
                    )),
                    Ok(Some((true, _)))
                ));
                let result = rt.block_on(run_legacy_route(
                    &live,
                    &right_request(2),
                    0,
                    &KvTool::SearchNext,
                    &route,
                ));
                if acknowledged {
                    assert!(matches!(
                        result,
                        Err(Error::Failed(_) | Error::PermissionDenied)
                    ));
                } else {
                    assert_eq!(
                        result,
                        Err(Error::Quarantined {
                            permission_denied: issue == "error"
                        })
                    );
                    assert!(matches!(
                        admit(&live, &req(&a, 2, start())),
                        Err(Error::Quarantined { .. })
                    ));
                }
                assert!(rt
                    .block_on(run_legacy_route(
                        &live,
                        &right_request(3),
                        0,
                        &KvTool::SearchNext,
                        &route
                    ))
                    .is_err());
                assert_eq!(trace.lock().unwrap().len(), 3);
            }
        }
    }

    #[test]
    fn cancelled_driver_terminal_accepts_either_done_bit_without_abort() {
        for done in [true, false] {
            let live = env();
            let a = owner(0, 1);
            ready(admit(&live, &req(&a, 1, Action::Attach)));
            let first = req(&a, 2, start());
            let w = work(admit(&live, &first));
            let route = Route {
                handle: handle(),
                port: Port::Recorder(Box::new(move |cmd, _| {
                    assert_eq!(cmd, "scan_values"); // cancelled response is already terminal.
                    Ok(
                        json!({"taskId":"original","cursor":0,"scannedKeys":0,"done":done,
                          "limitHit":false,"cancelled":true,"matched":[]}),
                    )
                })),
            };
            assert!(matches!(
                runtime().block_on(run_route(&live, &first, w, &route)),
                Ok(Reply::Batch(Batch {
                    outcome: Outcome::Cancelled,
                    ..
                }))
            ));
            let _new = work(admit(&live, &req(&a, 3, start())));
        }
    }

    #[test]
    fn typed_and_legacy_explicit_abort_ack_false_or_string_quarantines() {
        for ack in [json!(false), json!("true")] {
            for typed in [true, false] {
                let live = env();
                let a = owner(0, 1);
                ready(admit(&live, &req(&a, 1, Action::Attach)));
                let count = Arc::new(Mutex::new(0));
                let events = count.clone();
                let ack = ack.clone();
                let route = Route {
                    handle: handle(),
                    port: Port::Recorder(Box::new(move |cmd, args| {
                        let mut n = events.lock().unwrap();
                        *n += 1;
                        match *n {
                            1 => {
                                assert_eq!(cmd, "scan_values");
                                Ok(batch("original", 5, "first"))
                            }
                            2 => {
                                assert_eq!(cmd, "scan_abort");
                                assert_eq!(args, json!({"taskId":"original"}));
                                Ok(json!({"aborted":ack.clone()}))
                            }
                            _ => panic!("quarantined state dispatched another command"),
                        }
                    })),
                };
                let rt = runtime();
                if typed {
                    let first = req(&a, 2, start());
                    let work1 = work(admit(&live, &first));
                    let Reply::Batch(batch) = rt
                        .block_on(run_route(&live, &first, work1, &route))
                        .unwrap()
                    else {
                        panic!("first batch expected");
                    };
                    let cancel = req(
                        &a,
                        3,
                        Action::Cancel {
                            lease: Some(batch.lease),
                        },
                    );
                    let cancel_work = work(admit(&live, &cancel));
                    assert_eq!(
                        rt.block_on(run_route(&live, &cancel, cancel_work, &route)),
                        Err(Error::Quarantined {
                            permission_denied: false
                        })
                    );
                    assert!(matches!(
                        admit(&live, &req(&a, 4, Action::Next { lease: batch.lease })),
                        Err(Error::Quarantined { .. })
                    ));
                } else {
                    let op = KvTool::SearchStart {
                        query: "needle".into(),
                        pattern: "*".into(),
                    };
                    assert!(rt
                        .block_on(run_legacy_route(&live, &right_request(1), 0, &op, &route))
                        .is_ok());
                    assert_eq!(
                        rt.block_on(run_legacy_route(
                            &live,
                            &right_request(2),
                            0,
                            &KvTool::SearchStop,
                            &route
                        )),
                        Err(Error::Quarantined {
                            permission_denied: false
                        })
                    );
                }
                assert_eq!(
                    rt.block_on(run_legacy_route(
                        &live,
                        &right_request(3),
                        0,
                        &KvTool::SearchNext,
                        &route
                    )),
                    Err(Error::Quarantined {
                        permission_denied: false
                    })
                );
                assert_eq!(*count.lock().unwrap(), 2);
            }
        }
    }
}
