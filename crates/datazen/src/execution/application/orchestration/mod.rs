//! Shared connection application implementation; transports inject repositories, policy and drivers.
mod backend;
mod backup;
mod export_output;
pub use backup::{BackupOutput, BackupOutputBinding};
pub use export_output::ExportOutputBinding;
mod convert;
mod idle;
mod idle_activity;
mod live;
mod operations;
mod results;
mod tokens;
mod transactions;
pub use transactions::SessionTransactionOperation;

pub use idle::{IdlePolicy, IdleReclaimer, IdleReclamation};
pub use live::{
    LiveConnection, LiveConnectionError, LiveConnectionLease, LiveConnectionLedger,
    LiveConnectionRequest, LiveConnectionSource, LiveConnections, LivePurpose, LiveRelease,
};

use crate::connection::{ProfileRecord, ProfileRepository};
use crate::execution::application::policy::{
    AuthorizationAction, AuthorizationSubject, PolicyService,
};
use crate::execution::domain::ExecutionTarget;
use crate::execution::runtime::{
    connection as rt,
    directory::{DbSessionIdGenerator, InMemorySessionDirectory},
    gateway::*,
    registry::{ContextReplacer, SessionBackend, SessionPort, SessionRegistry},
};
use crate::execution::SessionDirectory;
use crate::execution::*;
use crate::shared::context::{OwnerRef, RequestContext};
use crate::shared::error::{ApiError, ApiErrorCode};
use crate::shared::id::*;
use results::lock;
pub use results::{RuntimeArtifactChunk, RuntimeResultSink};
pub mod wait;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};
pub use wait::WaitOutcome;

#[derive(Clone)]
pub struct RuntimeConnectionUseCases {
    inner: Arc<Inner>,
}
struct Inner {
    profiles: Arc<dyn ProfileRepository>,
    policy: Arc<dyn PolicyService>,
    registry: Arc<SessionRegistry>,
    directory: Arc<InMemorySessionDirectory>,
    replacer: ContextReplacer,
    gateway: Arc<ExecutionGateway>,
    sink: RuntimeResultSink,
    physical: backend::PhysicalLedger,
    sessions: Mutex<HashMap<DbSessionId, SessionEntry>>,
    tokens: Mutex<HashMap<String, tokens::IssuedToken>>,
    keyring: TokenKeyring,
    clock: Arc<RuntimeClock>,
    idle_activity: tokio::sync::Mutex<HashMap<SessionHandle, idle_activity::ActivityState>>,
    transaction_gates: Mutex<HashMap<SessionHandle, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    transaction_unknown: Mutex<std::collections::HashSet<SessionHandle>>,
    pending_renewals: Mutex<std::collections::HashSet<SessionHandle>>,
    /// 出向端口：宿主取活连接的唯一入口。未接线是配置事实，不是故障。
    live: Mutex<LiveConnections>,
    /// 空闲回收策略。`deadline == None` 表示本部署不做空闲回收。
    idle: Mutex<IdlePolicy>,
    target_admissions: Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    receipts: tokio::sync::Mutex<HashMap<String, (serde_json::Value, serde_json::Value)>>,
}
#[derive(Clone)]
struct SessionEntry {
    ctx: RequestContext,
    owner: OwnerRef,
    initial: ExecutionTarget,
    handle: SessionHandle,
    attached: bool,
    closed: Option<CloseReceipt>,
    closed_at: Option<Instant>,
}
struct RuntimeClock(Arc<dyn MonotonicClock>);
/// 标准单调时钟（进程内 `Instant`）。宿主租约源构造
/// `RuntimeConnectionUseCases` 时的缺省时间源——pub 以便 server 形态
/// 的每调用现取装配（`new_with_parts`）与 `new` 共用同一时间语义。
pub struct SystemRuntimeClock(pub Instant);
impl MonotonicClock for SystemRuntimeClock {
    fn now_nanos(&self) -> u64 {
        self.0.elapsed().as_nanos().min(u64::MAX as u128) as u64
    }
}
impl RuntimeClock {
    /// 单调毫秒。与 `OpenRequest::idle_deadline_ms` / `evict_idle_at(at_ms)` 共用同一把
    /// 尺子——两处单位不一致会让「到期」变成一个随机器负载漂移的量。
    fn now_ms(&self) -> u64 {
        self.now_nanos() / 1_000_000
    }
}
impl MonotonicClock for RuntimeClock {
    fn now_nanos(&self) -> u64 {
        self.0.now_nanos()
    }
}
struct BoundAuthorizer;
impl Authorizer for BoundAuthorizer {
    fn authorize(
        &self,
        p: &RequestPrincipal,
        action: GatewayAction,
        view: &rt::SessionView,
        source: &ExecutionSource,
    ) -> Result<(), AuthorizationDenial> {
        let valid = match &view.owner {
            rt::OwnerRef::Editor {
                organization_id,
                principal_id,
                ..
            } => organization_id == p.organization_id() && principal_id == p.principal_id(),
            rt::OwnerRef::ClientSession { .. } => {
                source.organization_id() == Some(p.organization_id())
                    && source.principal_id() == Some(p.principal_id())
            }
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            Err(AuthorizationDenial::new(action, "ownerMismatch"))
        }
    }
}
impl RuntimeConnectionUseCases {
    /// Product Job adapters obtain ManageJob authority from the host policy.
    pub async fn authorize_job(&self, ctx: &RequestContext) -> Result<(), ApiError> {
        self.authorize(ctx, AuthorizationAction::ManageJob).await
    }

    pub fn new(
        profiles: Arc<dyn ProfileRepository>,
        policy: Arc<dyn PolicyService>,
        backend: Arc<dyn SessionBackend>,
    ) -> Self {
        Self::new_with_clock(
            profiles,
            policy,
            backend,
            Arc::new(SystemRuntimeClock(Instant::now())),
        )
    }
    /// Inject the same monotonic time source for execution timing and idle expiry.
    pub fn new_with_clock(
        profiles: Arc<dyn ProfileRepository>,
        policy: Arc<dyn PolicyService>,
        backend: Arc<dyn SessionBackend>,
        clock: Arc<dyn MonotonicClock>,
    ) -> Self {
        Self::new_with_parts(
            profiles,
            policy,
            backend,
            clock,
            RuntimeResultSink::default(),
            Arc::new(InMemorySessionDirectory::new()),
        )
    }
    /// Inject every assembly part, including a **shared result sink**.
    ///
    /// Hosts that re-resolve [`RuntimeConnectionUseCases`] per call (the
    /// server lease-source shape, `RuntimeLeaseSource::resolve`) must keep
    /// ONE result sink across those resolutions: results are published into
    /// the sink instance that admitted the execution, and a fresh default
    /// sink per resolve would orphan them. Passing a shared sink here keeps
    /// the revocation semantics (fresh use cases each resolve) while making
    /// result publication reachable from the host's publisher hook.
    pub fn new_with_parts(
        profiles: Arc<dyn ProfileRepository>,
        policy: Arc<dyn PolicyService>,
        backend: Arc<dyn SessionBackend>,
        clock: Arc<dyn MonotonicClock>,
        sink: RuntimeResultSink,
        directory: Arc<InMemorySessionDirectory>,
    ) -> Self {
        let physical = Arc::new(Mutex::new(HashMap::new()));
        let registry = Arc::new(SessionRegistry::new(
            Arc::new(backend::ObservedBackend {
                inner: backend,
                sink: sink.clone(),
                physical: physical.clone(),
            }),
            128,
        ));
        let clock = Arc::new(RuntimeClock(clock));
        let gateway = Arc::new(ExecutionGateway::new(
            registry.clone(),
            Arc::new(BoundAuthorizer),
            Arc::new(InMemoryIdempotencyRepository::new()),
            clock.clone(),
        ));
        let secret = DbSessionIdGenerator::new()
            .generate()
            .as_str()
            .as_bytes()
            .to_vec();
        Self {
            inner: Arc::new(Inner {
                profiles,
                policy,
                replacer: ContextReplacer::new(registry.clone(), directory.clone()),
                registry,
                directory,
                gateway,
                sink,
                physical,
                sessions: Mutex::new(HashMap::new()),
                tokens: Mutex::new(HashMap::new()),
                keyring: TokenKeyring::single(secret),
                clock,
                idle_activity: tokio::sync::Mutex::new(HashMap::new()),
                transaction_gates: Mutex::new(HashMap::new()),
                transaction_unknown: Mutex::new(std::collections::HashSet::new()),
                pending_renewals: Mutex::new(std::collections::HashSet::new()),
                live: Mutex::new(LiveConnections::unwired()),
                idle: Mutex::new(IdlePolicy::default()),
                target_admissions: Mutex::new(HashMap::new()),
                receipts: tokio::sync::Mutex::new(HashMap::new()),
            }),
        }
    }
    /// 接线活连接出口端口。
    ///
    /// 与 [`Self::new`] 分开而不是塞进参数：端口是**宿主装配期**决定的事，而 `new` 的
    /// 三个参数是业务依赖。分开之后既有的调用方与既有测试一行都不用改。
    /// 重复调用是**覆盖**而不是叠加——门面只有一个，台账也是同一个。
    pub fn with_live_connections(&self, source: Arc<dyn LiveConnectionSource>) -> &Self {
        *lock(&self.inner.live) = LiveConnections::wired(source);
        self
    }
    /// 覆盖空闲回收策略。默认是 §9.2 的业务空闲 30 分钟。
    pub fn with_idle_policy(&self, policy: IdlePolicy) -> &Self {
        *lock(&self.inner.idle) = policy;
        self
    }
    /// 当前空闲策略（只读投影）。
    pub fn idle_policy(&self) -> IdlePolicy {
        *lock(&self.inner.idle)
    }
    /// 本次建会话要写入的空闲期限（绝对单调毫秒）。策略关闭时为 `None`。
    fn idle_deadline_ms(&self) -> Option<u64> {
        let policy = *lock(&self.inner.idle);
        policy.deadline_ms().map(|span| {
            let at = self.inner.clock.now_ms().saturating_add(span);
            // 期限早于扫描时刻就意味着「一开就到期」。截到扫描时刻而不是 `None`：
            // 用「未设期限」来表达「已经到期」会让驱逐器永远够不着它。
            at.max(self.inner.clock.now_ms())
        })
    }
    /// 活连接端口是否已接线。
    pub fn has_live_connections(&self) -> bool {
        lock(&self.inner.live).is_wired()
    }
    /// 未归还的活连接借用总数。只读投影。
    pub fn live_connection_borrows(&self) -> usize {
        lock(&self.inner.live).outstanding()
    }
    /// 活连接借用台账行数。只读投影。
    pub fn live_connection_rows(&self) -> usize {
        lock(&self.inner.live).rows()
    }
    fn reclaim_session_tombstones(&self) {
        let mut sessions = lock(&self.inner.sessions);
        sessions.retain(|_, entry| {
            entry
                .closed_at
                .is_none_or(|at| at.elapsed().as_secs() <= 86400)
        });
        let mut closed: Vec<_> = sessions
            .iter()
            .filter_map(|(id, entry)| entry.closed_at.map(|at| (id.clone(), at)))
            .collect();
        closed.sort_by_key(|(_, at)| *at);
        let excess = closed.len().saturating_sub(4095);
        for (id, _) in closed.into_iter().take(excess) {
            sessions.remove(&id);
        }
    }
    /// registry 在册会话 id（只读投影）。异常路径「没留下登记行」就靠它断言。
    pub fn registered_session_ids(
        &self,
    ) -> Vec<crate::execution::runtime::connection::DbSessionId> {
        self.inner.registry.registered_ids()
    }
    /// registry 是否仍登记着这个会话。
    pub fn is_registered(&self, id: &crate::execution::runtime::connection::DbSessionId) -> bool {
        self.inner.registry.is_registered(id)
    }
    /// Resolve the persistent profile owning an active runtime session.
    /// Closed or unknown sessions deliberately have no owner projection.
    pub fn connection_id_for_session(
        &self,
        id: &crate::execution::runtime::connection::DbSessionId,
    ) -> Option<crate::shared::id::ConnectionId> {
        let sessions = lock(&self.inner.sessions);
        let entry = sessions.get(id)?;
        if entry.closed.is_some() || self.inner.directory.resolve(&entry.handle).is_err() {
            return None;
        }
        Some(entry.initial.connection_id.clone())
    }
    /// 应用层 `sessions` 表里**仍然开着**的行数（只读投影）。
    ///
    /// 与 [`Self::registered_session_ids`] **分列**，因为「registry 摘了但这张表还在」
    /// 正是只做驱逐不做应用层清理时的确切症状；两个数一起看才能定位泄漏在哪一侧。
    ///
    /// 注意计数口径：这张表在 `close_session` 之后**保留墓碑行**（`entry.closed` 记着
    /// 关闭回执，好让重复关闭直接回放同一张回执），因此这里数的是 `closed == None`
    /// 的行。墓碑不是登记——会话已不在 registry、不在目录、不在活连接台账里，
    /// 也不可再被执行（见 §3 INV-10 关闭幂等）。
    pub fn tracked_session_rows(&self) -> usize {
        lock(&self.inner.sessions)
            .values()
            .filter(|entry| entry.closed.is_none())
            .count()
    }
    /// 目录里是否还挂着这个会话的附件（只读投影）。
    pub fn is_attached(&self, handle: &SessionHandle) -> bool {
        self.inner.directory.resolve(handle).is_ok()
    }
    /// 借一个**活连接**：宿主执行网关取得 `(Arc<dyn DatabaseDriver>, ConnectionHandle)` 的
    /// 唯一正路。
    ///
    /// 前置检查与执行路径同源（授权 → 会话视图 → 会话登记行 → epoch 校验），因此借出成功
    /// 蕴含「该会话此刻仍然登记着」；此后才向端口要引用。返回值是借用凭证，必须归还——
    /// 显式 [`LiveConnectionLease::release`] 或直接丢弃，两条路等价。
    pub async fn borrow_live_connection(
        &self,
        ctx: &RequestContext,
        handle: &SessionHandle,
        purpose: LivePurpose,
    ) -> Result<LiveConnectionLease, ApiError> {
        self.authorize(ctx, AuthorizationAction::Query).await?;
        let view = self.session_view(ctx, handle).await?;
        self.session_entry(ctx, handle)?;
        // 先把门面**拷出来**再 await：锁守卫不可跨 await 点持有。
        let live = lock(&self.inner.live).clone();
        live.borrow(LiveConnectionRequest {
            handle: convert::handle(handle)?,
            connection_id: view.connection_id,
            purpose,
        })
        .await
        .map_err(convert::live)
    }

    /// Resolve a runtime-owned session from its public `dbSessionId`.
    ///
    /// Callers that receive the legacy scalar session id over an existing IPC
    /// contract must still resolve it through the runtime's owner and epoch
    /// checks. This lookup never reconstructs a handle or falls back to a
    /// persisted connection id.
    pub async fn get_session_by_id(
        &self,
        ctx: &RequestContext,
        db_session_id: &str,
    ) -> Result<SessionView, ApiError> {
        self.authorize(ctx, AuthorizationAction::Connect).await?;
        let id = crate::execution::runtime::connection::DbSessionId::new(db_session_id);
        let handle = lock(&self.inner.sessions)
            .get(&id)
            .map(|entry| entry.handle.clone())
            .ok_or_else(|| ApiError::new(ApiErrorCode::SessionNotFound, "session unavailable"))?;
        self.session_view(ctx, &handle).await
    }

    /// Resolve and borrow a runtime-owned session from its public scalar id.
    ///
    /// The returned lease keeps the physical reference borrowed until it is
    /// dropped, while `SessionView` supplies the authoritative connection and
    /// observed-context metadata for the caller.
    pub async fn borrow_live_connection_by_id(
        &self,
        ctx: &RequestContext,
        db_session_id: &str,
        purpose: LivePurpose,
    ) -> Result<(SessionView, LiveConnectionLease), ApiError> {
        let view = self.get_session_by_id(ctx, db_session_id).await?;
        let lease = self
            .borrow_live_connection(ctx, &view.handle, purpose)
            .await?;
        Ok((view, lease))
    }

    /// Drivers that hold a pool per browsed database: close that pool.
    ///
    /// The demand for per-database pool maintenance is raised **here**, in the
    /// runtime session layer, not by the host reaching into a driver trait. The
    /// host names the session and the database; the runtime leases the live
    /// connection under [`LivePurpose::Inspection`] (same purpose the
    /// read-path uses), calls the driver, and the host only carries the
    /// verdict to its cache invalidation. Drivers without a per-database
    /// resource keep the trait's `Ok(false)`: nothing to close is a normal
    /// outcome, not an error.
    ///
    /// The session's own database is the exception the driver decides: it is
    /// genuinely open even though it cannot be closed individually
    /// ([`DatabaseDriver::close_database`] documents the rule), so the
    /// runtime forwards the name verbatim and reports the verdict.
    pub async fn close_database(
        &self,
        ctx: &RequestContext,
        db_session_id: &str,
        database: &str,
    ) -> Result<bool, ApiError> {
        let database = database.trim();
        if database.is_empty() {
            return Err(ApiError::new(
                ApiErrorCode::InvalidArgument,
                "close_database requires a non-empty database name",
            ));
        }
        let (_, lease) = self
            .borrow_live_connection_by_id(ctx, db_session_id, LivePurpose::Inspection)
            .await?;
        let connection = lease.connection().map_err(convert::live)?;
        connection
            .driver()
            .close_database(connection.handle(), database)
            .await
            .map_err(|_| {
                // ApiError 的 message 是脱敏文案：driver 原始错误不进入它。
                ApiError::new(
                    ApiErrorCode::ServiceUnavailable,
                    "driver pool maintenance failed",
                )
            })
    }

    /// Databases this session currently holds an open resource for.
    ///
    /// The read counterpart of [`Self::close_database`]: pools the driver
    /// opened itself, reported as viewed through this session's handle. A
    /// driver with no per-database resource reports an empty list, which the
    /// caller renders as "no marker" rather than as an error.
    pub async fn open_databases(
        &self,
        ctx: &RequestContext,
        db_session_id: &str,
    ) -> Result<Vec<String>, ApiError> {
        let (_, lease) = self
            .borrow_live_connection_by_id(ctx, db_session_id, LivePurpose::Inspection)
            .await?;
        let connection = lease.connection().map_err(convert::live)?;
        connection
            .driver()
            .open_databases(connection.handle())
            .await
            .map_err(|_| {
                // ApiError 的 message 是脱敏文案：driver 原始错误不进入它。
                ApiError::new(
                    ApiErrorCode::ServiceUnavailable,
                    "driver pool maintenance failed",
                )
            })
    }

    /// Prove that this caller owns both halves of an accepted execution receipt.
    /// HTTP uses this before issuing or redeeming an ephemeral subscription ticket.
    pub async fn verify_execution_event_stream(
        &self,
        ctx: &RequestContext,
        id: &crate::shared::id::ExecutionId,
        stream: &StreamId,
    ) -> Result<(), ApiError> {
        self.authorize(ctx, AuthorizationAction::Query).await?;
        if self.inner.sink.owns_execution_stream(ctx, id, stream) {
            Ok(())
        } else {
            Err(ApiError::new(
                ApiErrorCode::NotFound,
                "execution stream unavailable",
            ))
        }
    }

    pub async fn subscribe_events_cancellable(
        &self,
        ctx: &RequestContext,
        stream: StreamId,
        after: Option<Counter>,
        cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<crate::execution::EventSubscription, ApiError> {
        self.authorize(ctx, AuthorizationAction::Query).await?;
        self.inner.sink.subscribe(ctx, &stream, after, Some(cancel))
    }
    pub fn result_sink(&self) -> RuntimeResultSink {
        self.inner.sink.clone()
    }
    pub async fn read_artifact_chunk(
        &self,
        ctx: &RequestContext,
        id: ArtifactId,
        index: Counter,
    ) -> Result<RuntimeArtifactChunk, ApiError> {
        self.authorize(ctx, AuthorizationAction::Query).await?;
        self.inner.sink.chunk(ctx, &id, index)
    }
    /// Save an immutable finalized result to a destination chosen by the host.
    pub async fn save_published_artifact(
        &self,
        ctx: &RequestContext,
        id: ArtifactId,
        destination: std::path::PathBuf,
        partial_confirmed: bool,
    ) -> Result<crate::execution::domain::ExportReceipt, ApiError> {
        self.authorize(ctx, AuthorizationAction::Query).await?;
        self.inner
            .sink
            .save_published_artifact(ctx, id, destination, partial_confirmed)
            .await
    }
    async fn authorize(
        &self,
        ctx: &RequestContext,
        action: AuthorizationAction,
    ) -> Result<(), ApiError> {
        let subject = self.authorization_subject(ctx, &action).await?;
        let decision = self
            .inner
            .policy
            .authorize(ctx, subject, action)
            .await
            .map_err(convert::port)?;
        if decision.is_allowed() {
            Ok(())
        } else {
            Err(ApiError::permission_denied("connection permission denied"))
        }
    }
    async fn authorization_subject(
        &self,
        ctx: &RequestContext,
        action: &AuthorizationAction,
    ) -> Result<AuthorizationSubject, ApiError> {
        if let Some(id) = &ctx.delegation_id {
            let resolved = self
                .inner
                .policy
                .resolve_delegation(ctx)
                .await
                .map_err(convert::port)?;
            let grant = self
                .inner
                .policy
                .verify_delegation(ctx, resolved.delegation.clone())
                .await
                .map_err(convert::port)?;
            let reference = &grant.delegation;
            let live = chrono::DateTime::parse_from_rfc3339(reference.expires_at.as_str())
                .is_ok_and(|expiry| expiry > chrono::Utc::now());
            if grant != resolved
                || &reference.delegation_id != id
                || reference.organization_id != ctx.organization_id
                || reference.principal_id != ctx.principal_id
                || reference.client_instance_id != ctx.client_instance_id
                || !live
                || !grant.actions.contains(action)
            {
                return Err(ApiError::permission_denied(
                    "verified delegation scope required",
                ));
            }
            Ok(AuthorizationSubject::Delegated(grant.delegation))
        } else {
            Ok(AuthorizationSubject::Principal {
                principal_id: ctx.principal_id.clone(),
            })
        }
    }
    pub(crate) async fn authorize_target(
        &self,
        ctx: &RequestContext,
        action: AuthorizationAction,
        target: &ExecutionTarget,
        command: &str,
        input: &serde_json::Value,
    ) -> Result<(), ApiError> {
        let subject = self.authorization_subject(ctx, &action).await?;
        let decision = self
            .inner
            .policy
            .authorize_target(ctx, subject, action, target, command, input)
            .await
            .map_err(convert::port)?;
        if decision.is_allowed() {
            Ok(())
        } else {
            Err(ApiError::permission_denied(
                "target delegation scope denied",
            ))
        }
    }
    async fn profile(
        &self,
        ctx: &RequestContext,
        id: &ConnectionId,
    ) -> Result<ProfileRecord, ApiError> {
        self.inner
            .profiles
            .get(ctx, id.clone())
            .await
            .map_err(convert::port)?
            .filter(|p| p.organization_id == ctx.organization_id && p.enabled)
            .ok_or_else(|| ApiError::new(ApiErrorCode::NotFound, "connection unavailable"))
    }
    fn session_entry(
        &self,
        ctx: &RequestContext,
        handle: &SessionHandle,
    ) -> Result<SessionEntry, ApiError> {
        let entries = lock(&self.inner.sessions);
        let entry = entries
            .get(&handle.db_session_id)
            .filter(|e| {
                e.ctx.organization_id == ctx.organization_id
                    && e.ctx.principal_id == ctx.principal_id
                    && e.ctx.client_instance_id == ctx.client_instance_id
            })
            .ok_or_else(|| ApiError::new(ApiErrorCode::SessionNotFound, "session unavailable"))?;
        if entry.handle != *handle {
            return Err(ApiError::new(
                ApiErrorCode::SessionLost,
                "runtime epoch no longer matches",
            ));
        }
        Ok(entry.clone())
    }
    async fn session_view(
        &self,
        ctx: &RequestContext,
        handle: &SessionHandle,
    ) -> Result<SessionView, ApiError> {
        let entry = self.session_entry(ctx, handle)?;
        if entry.closed.is_some() {
            return Err(ApiError::new(
                ApiErrorCode::SessionLost,
                "session has been released",
            ));
        }
        self.inner
            .directory
            .resolve(handle)
            .map_err(convert::port)?;
        let profile = self.profile(ctx, &entry.initial.connection_id).await?;
        let view = self
            .inner
            .registry
            .session_view(&convert::handle(handle)?)
            .await
            .map_err(convert::runtime)?;
        if profile.config_revision.counter().get() != view.config_revision.get() {
            self.inner.sink.invalidate(handle);
            return Err(ApiError::new(
                ApiErrorCode::ConfigRevisionMismatch,
                "connection configuration changed",
            ));
        }
        Ok(convert::session(
            view,
            entry.owner,
            entry.initial,
            entry.attached,
        ))
    }
    fn source(ctx: &RequestContext, entry: &SessionEntry) -> ExecutionSource {
        let (kind, id) = match &entry.owner {
            OwnerRef::Editor {
                editor_session_id, ..
            } => (SourceKind::Editor, editor_session_id.as_str().to_owned()),
            OwnerRef::Job { job_id, stage_id } => (
                SourceKind::Job,
                format!("{}:{}", job_id.as_str(), stage_id.as_str()),
            ),
            OwnerRef::WorkflowBlock { job_id, block_id } => (
                SourceKind::WorkflowBlock,
                format!("{}:{}", job_id.as_str(), block_id.as_str()),
            ),
            _ => (
                SourceKind::ClientSession,
                ctx.client_instance_id.as_str().to_owned(),
            ),
        };
        ExecutionSource::new(
            kind,
            id,
            Some(ctx.organization_id.clone()),
            Some(ctx.principal_id.clone()),
        )
    }
    fn principal(ctx: &RequestContext, handle: &SessionHandle) -> RequestPrincipal {
        RequestPrincipal::new(
            ctx.principal_id.clone(),
            ctx.organization_id.clone(),
            handle.db_session_id.clone(),
        )
    }
    async fn create_session(
        &self,
        ctx: &RequestContext,
        target: ExecutionTarget,
        owner: OwnerRef,
    ) -> Result<OpenSessionReceipt, ApiError> {
        self.create_session_for_command(ctx, target, owner, "")
            .await
    }
    async fn create_session_for_command(
        &self,
        ctx: &RequestContext,
        target: ExecutionTarget,
        owner: OwnerRef,
        command: &str,
    ) -> Result<OpenSessionReceipt, ApiError> {
        let profile = self.profile(ctx, &target.connection_id).await?;
        self.create_session_with_profile(ctx, target, owner, command, &profile)
            .await
    }
    async fn create_session_with_profile(
        &self,
        ctx: &RequestContext,
        target: ExecutionTarget,
        owner: OwnerRef,
        command: &str,
        profile: &ProfileRecord,
    ) -> Result<OpenSessionReceipt, ApiError> {
        let rt_owner = convert::owner(ctx, &target.connection_id, &owner)?;
        self.reclaim_session_tombstones();
        let id = DbSessionIdGenerator::new().generate();
        let view = self
            .inner
            .registry
            .register_session_for_command(
                crate::execution::runtime::registry::OpenRequest {
                    db_session_id: id.clone(),
                    worker_id: WorkerId::new("local-runtime"),
                    connection_id: target.connection_id.clone(),
                    config_revision: rt::ConfigRevision::new(
                        profile.config_revision.counter().get(),
                    ),
                    owner: rt_owner,
                    initial_target: convert::target(&target)?,
                    expires_at: Timestamp::new(""),
                    // 绝对单调毫秒，与 `reclaim_idle` 的 `at_ms` 同尺。`None` 表示本部署
                    // 不做空闲回收（配置事实），不是「忘了配」。
                    idle_deadline_ms: self.idle_deadline_ms(),
                },
                command,
            )
            .await
            .map_err(convert::runtime)?;
        let handle = convert::public_handle(&view.handle);
        let registration = self
            .inner
            .directory
            .register(crate::execution::SessionOwner {
                db_session_id: id.clone(),
                organization_id: ctx.organization_id.clone(),
                principal_id: ctx.principal_id.clone(),
                connection_id: target.connection_id.clone(),
                owner: owner.clone(),
                worker_id: WorkerId::new("local-runtime"),
                runtime_epoch: handle.runtime_epoch.clone(),
                resource_epoch: view.handle.runtime_epoch.get(),
                last_business_activity: Timestamp::new("1970-01-01T00:00:00.000Z"),
            })
            .await;
        if let Err(error) = registration {
            let _ = self
                .inner
                .registry
                .close_registered(&view.handle, rt::CloseMode::RollbackAndClose)
                .await;
            return Err(convert::port(error));
        }
        let token = match self.inner.directory.issue_attachment_token(&handle) {
            Ok(token) => token,
            Err(_) => {
                let _ = self
                    .inner
                    .registry
                    .close_registered(&view.handle, rt::CloseMode::RollbackAndClose)
                    .await;
                return Err(ApiError::new(
                    ApiErrorCode::OutcomeUnknown,
                    "attachment publication failed",
                ));
            }
        };
        lock(&self.inner.sessions).insert(
            id,
            SessionEntry {
                ctx: ctx.clone(),
                owner: owner.clone(),
                initial: target.clone(),
                handle: handle.clone(),
                attached: true,
                closed: None,
                closed_at: None,
            },
        );
        Ok(OpenSessionReceipt {
            session: convert::session(view, owner, target, true),
            attachment_token: token,
        })
    }
}
