//! The real [`ResourceProvider`] for the mysql driver family.
//!
//! `lib.rs` hands out one memoized provider per factory id (`mysql`,
//! `mariadb`, `doris`, `starrocks`, `manticore`, `ob_oracle`), each bound to
//! the very driver `create()` returns. Every one of them carries its own
//! `provider_id`, its own `runtime_epoch` and its own `CapabilityRegistry`, so
//! a capability granted to one id is never inherited by another — while a
//! handle issued by the same id stays valid across any number of lookups,
//! which is exactly what the memoization buys.
//!
//! Two design rules shape everything below.
//!
//! 1. **The provider only ever speaks the wire protocol.** It works through
//!    `Arc<dyn DatabaseDriver>`, never through a downcast. Four of the six
//!    factories wrap the driver in `ReuseDriver`, whose inner driver has no
//!    accessor, so a downcast-based design could not serve them at all.
//! 2. **Nothing is reported that was not observed.** A capability cell the
//!    driver cannot back up stays `Unsupported`/`Unknown`, and an observation
//!    the provider did not read off the wire is returned `unobserved()`
//!    rather than filled in from the acquisition request. See
//!    `docs/architecture/platform/connection-management.md` §5.2.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use datazen_driver_api::capabilities::{
    CapabilityRegistry, CapabilitySet, CapabilitySnapshot, SessionContinuity,
};
use datazen_driver_api::namespace::{NamespaceShape, NamespaceTarget, TargetRequirements};
use datazen_driver_api::resource::{
    AcquireResourceRequest, Baseline, BudgetPermit, BudgetPort, CommandCall, ConnectionCostPolicy,
    DescribeResourceRequest, InitializationRequirement, ResourceDescriptor, ResourceError,
    ResourceHandle, ResourceProvider, ResultSink, ReusePolicy, StatementSummary,
};
use datazen_driver_api::session::{
    CancelDisposition, CancelReceipt, CloseDisposition, CompletionStatus, ContextChangeDisposition,
    EffectOutcome, ExecutionCompletion, ExecutionState, ObservationConfidence, ResetDisposition,
    ResourceHealth, SessionContext, SessionHandleKind, SessionHandleRef, SessionObservation,
    SessionState, TransactionObservation, TransactionOptions, TransactionState,
};
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, DriverError, QueryExecutionId, SqlTarget,
    TransactionHandle, Value, PROTOCOL_VERSION,
};

use crate::mysql::MysqlDriver;
use crate::resource_capabilities::{mysql_connection_cost, mysql_namespace_shape};
use datazen_driver_api::resource::ResourcePurpose;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportOnly {
    Ordinary,
    Ready,
    Busy,
    Failed,
}

struct CommittedClaim<'a> {
    provider: &'a MysqlResourceProvider,
    key: String,
    connection: ConnectionHandle,
    succeeded: bool,
}

impl Drop for CommittedClaim<'_> {
    fn drop(&mut self) {
        if let Some(resource) = lock(&self.provider.live).get_mut(&self.key) {
            if resource.export_only == ExportOnly::Busy {
                resource.export_only = if self.succeeded {
                    ExportOnly::Ready
                } else {
                    ExportOnly::Failed
                };
            }
        }
    }
}

/// One acquired resource: the live driver connection plus the budget permit
/// that was taken for it. The permit is released exactly once, by
/// [`MysqlResourceProvider::close_resource`].
struct LiveResource {
    connection: ConnectionHandle,
    /// Once disconnect starts, its cancellation or failure cannot prove closure.
    close_started: bool,
    fixed: bool,
    export_only: ExportOnly,
    permit: BudgetPermit,
    budget: Arc<dyn BudgetPort>,
    /// The namespace this resource is currently pointed at, as last read back
    /// or last confirmed by `change_context`. Never a wish: it is written only
    /// from a server read-back.
    target: NamespaceTarget,
}

/// A transaction this provider opened. The driver pins the physical connection
/// (`mysql.rs::begin_transaction`), so the provider has to know about it:
/// while one is open, `change_context` must not pretend an in-place switch
/// happened.
struct OpenTransaction {
    handle: TransactionHandle,
    /// Opened through `begin_read_snapshot`, i.e. a `READ ONLY` repeatable-read
    /// snapshot rather than a plain transaction.
    snapshot: bool,
}

pub(crate) struct MysqlResourceProvider {
    driver: Arc<dyn DatabaseDriver>,
    committed_reader: Option<Arc<MysqlDriver>>,
    driver_id: String,
    runtime_epoch: u64,
    namespace_shape: NamespaceShape,
    capabilities: CapabilityRegistry,
    live: Mutex<BTreeMap<String, LiveResource>>,
    transactions: Mutex<BTreeMap<String, OpenTransaction>>,
    close_gate: tokio::sync::Mutex<()>,
    revision: AtomicU64,
}

/// Per-instance runtime epoch. `ResourceHandle::runtime_epoch` is a `u64`,
/// so a monotonically increasing counter is the honest identifier: every
/// provider instance takes a different one and therefore rejects every handle
/// minted by another.
static RUNTIME_EPOCH_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Poison-tolerant lock. A panicking driver call must not turn every later
/// provider call into a panic.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `TransactionHandle` is neither `Clone` nor `Copy` — the driver takes it by
/// value. Re-mint an equivalent one instead of losing the bookkeeping.
fn copy_transaction(handle: &TransactionHandle) -> TransactionHandle {
    TransactionHandle {
        id: handle.id.clone(),
        connection_id: handle.connection_id.clone(),
    }
}

impl MysqlResourceProvider {
    /// Build a provider bound to one driver instance. The `runtime_epoch` is
    /// per instance, so a handle issued by one family id is rejected by every
    /// other id. `lib.rs` memoizes exactly one instance per factory, which is
    /// what lets a handle outlive the lookup that produced it.
    pub(crate) fn new(
        driver: Arc<dyn DatabaseDriver>,
        driver_id: &str,
        declared: CapabilitySet,
    ) -> Self {
        let mut snapshot =
            CapabilitySnapshot::new(driver_id, env!("CARGO_PKG_VERSION"), PROTOCOL_VERSION, 1);
        if driver_id == "mysql" {
            snapshot.confirmed.insert(
                datazen_driver_api::sql_dump::stream::BACKUP_CAPABILITY.into(),
                "bounded retained SQL dump".into(),
            );
            snapshot.confirmed.insert(
                datazen_driver_api::restore_sql::CAPABILITY_KEY.into(),
                datazen_driver_api::restore_sql::IMPLICIT_COMMIT.into(),
            );
        }
        let mut capabilities = CapabilityRegistry::new(driver_id.to_string(), snapshot);
        capabilities.capabilities = declared;
        Self {
            driver,
            committed_reader: None,
            driver_id: driver_id.to_string(),
            runtime_epoch: RUNTIME_EPOCH_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
            namespace_shape: mysql_namespace_shape(),
            capabilities,
            live: Mutex::new(BTreeMap::new()),
            transactions: Mutex::new(BTreeMap::new()),
            close_gate: tokio::sync::Mutex::new(()),
            revision: AtomicU64::new(0),
        }
    }

    pub(crate) fn with_committed_reader(mut self, reader: Arc<MysqlDriver>) -> Self {
        self.committed_reader = Some(reader);
        self
    }

    async fn acquire_with_export_mode(
        &self,
        request: &AcquireResourceRequest,
        budget: &Arc<dyn BudgetPort>,
        export_only: bool,
    ) -> Result<ResourceHandle, ResourceError> {
        self.validate_target(&request.target)?;
        // The cost policy is the single source of truth for the charge. Charging
        // a caller's requested scope instead would let the budget admit a scope
        // the provider then exceeds, which is exactly what the descriptor
        // promises not to happen.
        let fixed = export_only
            || fixed_purpose(request.scope.purpose)
            || request.scope.pin_for_streaming
            || request.scope.holds_open_transaction;
        let cost =
            resource_connection_cost(&request.connection_config, request.scope.purpose, fixed);
        let ConnectionCostPolicy::PoolBounded {
            max_physical_connections: required,
        } = cost
        else {
            return Err(ResourceError::OperationNotSupported {
                driver: self.driver_id.clone(),
                operation: "acquire_resource".to_string(),
                reason: "mysql must report a bounded pool so acquisition can be charged honestly"
                    .to_string(),
            });
        };
        if request.scope.max_physical_connections < required {
            return Err(ResourceError::BudgetDenied {
                requested: required,
                reason: format!(
                    "the scope allows {} physical connection(s); this resource needs {required} for \
                     its data pool (the cancel-only control connection is driver-internal and not \
                     charged)",
                    request.scope.max_physical_connections
                ),
            });
        }
        if !request.baseline.initialization_requirements.is_empty() {
            return Err(ResourceError::unsupported(
                &self.driver_id,
                "acquire_resource",
                "baseline replay is unsupported",
            ));
        }
        let permit = budget.acquire_physical_connections(required).await?;
        let mut config = request.connection_config.clone();
        if request.target.database.is_some() {
            config.database = request.target.database.clone();
        }
        let opened = if fixed {
            self.driver.connect_fixed_session(&config).await
        } else {
            self.driver.connect(&config).await
        };
        let connection = match opened {
            Ok(connection) => connection,
            Err(error) => {
                // The permit was taken before the connect; a failed connect must
                // give it back, exactly once.
                let _ = budget.release_physical_connections(&permit).await;
                return Err(ResourceError::Driver(error));
            }
        };
        let handle = ResourceHandle::issue(
            self.driver_id.clone(),
            connection.id.clone(),
            self.runtime_epoch,
        );
        let target = request
            .target
            .database
            .as_deref()
            .map(|database| NamespaceTarget::empty().with_database(database.to_string()))
            .unwrap_or_else(NamespaceTarget::empty);
        lock(&self.live).insert(
            handle.resource_key().to_string(),
            LiveResource {
                connection,
                close_started: false,
                fixed,
                export_only: if export_only {
                    ExportOnly::Ready
                } else {
                    ExportOnly::Ordinary
                },
                permit,
                budget: Arc::clone(budget),
                target,
            },
        );
        Ok(handle)
    }

    fn committed_claim(
        &self,
        handle: &ResourceHandle,
        target: SqlTarget<'_>,
    ) -> Result<CommittedClaim<'_>, ResourceError> {
        handle.check(&self.driver_id, self.runtime_epoch)?;
        let denied = || ResourceError::InvalidResourceState {
            resource_key: handle.resource_key().to_string(),
            state: "a dedicated committed export lease for this target is unavailable".into(),
            operation: "committed_export".into(),
        };
        if self.committed_reader.is_none()
            || target.schema.is_some()
            || target.database().is_none()
            || target.database() != target.database
        {
            return Err(denied());
        }
        let mut live = lock(&self.live);
        let resource = live
            .get_mut(handle.resource_key())
            .filter(|resource| {
                resource.export_only == ExportOnly::Ready
                    && resource.fixed
                    && !resource.close_started
                    && resource.target.database.as_deref() == target.database()
            })
            .ok_or_else(denied)?;
        resource.export_only = ExportOnly::Busy;
        Ok(CommittedClaim {
            provider: self,
            key: handle.resource_key().to_string(),
            connection: resource.connection.clone(),
            succeeded: false,
        })
    }

    fn next_revision(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Validate the handle's ownership and runtime epoch, then look up the live
    /// connection. Every public method starts here.
    fn connection_of(
        &self,
        handle: &ResourceHandle,
        operation: &str,
    ) -> Result<ConnectionHandle, ResourceError> {
        handle.check(&self.driver_id, self.runtime_epoch)?;
        lock(&self.live)
            .get(handle.resource_key())
            .filter(|resource| {
                !resource.close_started && resource.export_only == ExportOnly::Ordinary
            })
            .map(|resource| resource.connection.clone())
            .ok_or_else(|| ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().to_string(),
                state: "resource is not held by this provider".to_string(),
                operation: operation.to_string(),
            })
    }

    /// The namespace this resource is currently pointed at, or an explicit
    /// error when the handle is not ours.
    fn target_of(&self, handle: &ResourceHandle) -> Result<NamespaceTarget, ResourceError> {
        handle.check(&self.driver_id, self.runtime_epoch)?;
        lock(&self.live)
            .get(handle.resource_key())
            .map(|resource| resource.target.clone())
            .ok_or_else(|| ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().to_string(),
                state: "resource is not held by this provider".to_string(),
                operation: "target".to_string(),
            })
    }

    fn store_target(&self, handle: &ResourceHandle, target: NamespaceTarget) {
        if let Some(resource) = lock(&self.live).get_mut(handle.resource_key()) {
            resource.target = target;
        }
    }

    fn open_transaction_of(&self, handle: &ResourceHandle) -> Option<OpenTransaction> {
        lock(&self.transactions)
            .get(handle.resource_key())
            .map(|transaction| OpenTransaction {
                handle: copy_transaction(&transaction.handle),
                snapshot: transaction.snapshot,
            })
    }

    fn transaction_observation(&self, handle: &ResourceHandle) -> TransactionObservation {
        match self.open_transaction_of(handle) {
            Some(transaction) => TransactionObservation {
                state: TransactionState::Active,
                transaction_id: Some(transaction.handle.id.clone()),
                effect: None,
                revision: 0,
            },
            // No record means no claim. The physical connection comes from a
            // pool, so the provider cannot rule out a transaction somebody
            // else left open on it; `Idle` would be an invented observation.
            None => TransactionObservation {
                state: TransactionState::Unknown,
                transaction_id: None,
                effect: None,
                revision: 0,
            },
        }
    }

    fn reconcile_transaction(
        &self,
        handle: &ResourceHandle,
        connection: &ConnectionHandle,
        state: TransactionState,
    ) {
        let mut transactions = lock(&self.transactions);
        if state == TransactionState::Idle {
            transactions.remove(handle.resource_key());
        } else if matches!(
            state,
            TransactionState::Active | TransactionState::Aborted | TransactionState::Unknown
        ) {
            transactions
                .entry(handle.resource_key().into())
                .or_insert_with(|| OpenTransaction {
                    handle: TransactionHandle {
                        id: format!("mysql_sql_tx_{}", uuid::Uuid::new_v4()),
                        connection_id: connection.id.clone(),
                    },
                    snapshot: false,
                });
        }
    }
    fn session_handles_of(&self, handle: &ResourceHandle) -> Vec<SessionHandleRef> {
        self.open_transaction_of(handle)
            .map(|transaction| {
                vec![SessionHandleRef::new(
                    transaction.handle.id,
                    SessionHandleKind::Transaction,
                    handle.resource_key(),
                    self.runtime_epoch,
                )]
            })
            .unwrap_or_default()
    }

    /// Take the open transaction off the resource, or report that there is
    /// none. A caller must never "commit" or "roll back" nothing successfully.
    fn take_transaction(
        &self,
        handle: &ResourceHandle,
        operation: &str,
    ) -> Result<OpenTransaction, ResourceError> {
        lock(&self.transactions)
            .remove(handle.resource_key())
            .ok_or_else(|| ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().to_string(),
                state: "no transaction is open on this resource".to_string(),
                operation: operation.to_string(),
            })
    }

    /// Reject a target the namespace shape cannot express before anything is
    /// connected or issued.
    fn validate_target(&self, target: &NamespaceTarget) -> Result<(), ResourceError> {
        self.namespace_shape
            .canonicalize(target)
            .and_then(|canonical| {
                self.namespace_shape
                    .validate_requirements(&canonical.requested, &TargetRequirements::default())
            })
            .map(|_| ())
    }

    /// `read DATABASE()` on the wire. This is the only accepted evidence of the
    /// current namespace; a remembered target is never treated as a read-back.
    async fn read_back_database(
        &self,
        connection: &ConnectionHandle,
    ) -> Result<Option<String>, ResourceError> {
        let result = self
            .driver
            .query_at(connection, "SELECT DATABASE()", SqlTarget::new(None, None))
            .await
            .map_err(ResourceError::Driver)?;
        Ok(result
            .rows
            .iter()
            .find_map(|row| row.first().and_then(first_string)))
    }

    /// Effect of a completed statement: with no transaction open the effects
    /// are durable, with one open they exist but a rollback can still discard
    /// them, which is `PartiallyApplied` and not `Completed`.
    fn effect_outcome(&self, handle: &ResourceHandle) -> EffectOutcome {
        if self.open_transaction_of(handle).is_some() {
            EffectOutcome::PartiallyApplied
        } else {
            EffectOutcome::Completed
        }
    }

    /// A completion that reports the driver command's own dispatch result.
    fn completion(
        &self,
        handle: &ResourceHandle,
        statement_results: Vec<datazen_driver_api::StatementResult>,
        effect_outcome: EffectOutcome,
    ) -> ExecutionCompletion {
        ExecutionCompletion {
            completion_status: CompletionStatus::Succeeded,
            effect_outcome,
            statement_results,
            // Not read on the hot path: `observe_session` is the method that
            // pays for a read-back. Reporting a remembered target here would be
            // an invented observation.
            context_before: SessionContext::unobserved(),
            context_after: SessionContext::unobserved(),
            transaction_observation: self.transaction_observation(handle),
            // `session_scoped_handles` is `Unsupported`: the provider issues
            // none, so it must not report any.
            session_handles: self.session_handles_of(handle),
            protocol_drained: true,
            // The command round-tripped on this very connection, which is
            // evidence of liveness.
            resource_health: ResourceHealth::Healthy,
        }
    }
}

/// Pull the first string out of a `Value`, whether it arrived as a text column
/// or a typed one.
fn first_string(cell: &Option<Value>) -> Option<String> {
    let value = cell.as_ref()?;
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bytes(bytes) => String::from_utf8(bytes.clone()).ok(),
        _ => None,
    }
}

/// Parse `{"sql": ..., "limit": ...}` out of a standard SQL command input.
/// `sql_input_with_target` is private to `driver-api`, so each provider parses
/// the standard envelope itself instead of duplicating a shared helper there.
fn sql_of(driver_id: &str, input: &serde_json::Value) -> Result<String, ResourceError> {
    input
        .get("sql")
        .and_then(|value| value.as_str())
        .map(|sql| sql.to_string())
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| {
            ResourceError::unsupported(
                driver_id,
                "execute_on_resource",
                "command input requires a non-empty \"sql\" field",
            )
        })
}

fn limit_of(input: &serde_json::Value) -> Option<u32> {
    input
        .get("limit")
        .and_then(|value| value.as_u64())
        .map(|limit| limit.min(u32::MAX as u64) as u32)
}

#[async_trait::async_trait]
impl datazen_driver_api::resource::CommittedSnapshotExportPort for MysqlResourceProvider {
    async fn acquire_committed_export_resource(
        &self,
        request: &AcquireResourceRequest,
        budget: &Arc<dyn BudgetPort>,
    ) -> Result<ResourceHandle, ResourceError> {
        if self.committed_reader.is_none()
            || request.scope.purpose != ResourcePurpose::ExportJob
            || request.scope.max_physical_connections != 1
            || !request.scope.pin_for_streaming
            || request.scope.holds_open_transaction
            || request
                .target
                .database
                .as_deref()
                .is_none_or(|db| db.trim().is_empty() || db.trim() != db)
            || request.target.schema.is_some()
        {
            return Err(ResourceError::unsupported(
                &self.driver_id,
                "acquire_committed_export_resource",
                "An explicit dedicated one-connection committed export job is required",
            ));
        }
        self.acquire_with_export_mode(request, budget, true).await
    }

    async fn committed_export_schema(
        &self,
        handle: &ResourceHandle,
        identity: &datazen_driver_api::verified_table_read::CommittedExportIdentity,
        table: &str,
        target: SqlTarget<'_>,
    ) -> Result<datazen_driver_api::verified_table_read::VerifiedSqlUpdateSource, ResourceError>
    {
        let reader = self.committed_reader.as_ref().ok_or_else(|| {
            ResourceError::unsupported(
                &self.driver_id,
                "committed_export_schema",
                "Dedicated committed reader unavailable",
            )
        })?;
        let mut claim = self.committed_claim(handle, target)?;
        let result = reader
            .committed_export_schema_owned(&claim.connection, identity, table, target)
            .await;
        claim.succeeded = result.is_ok();
        result.map_err(ResourceError::Driver)
    }

    async fn stream_committed_export(
        &self,
        handle: &ResourceHandle,
        identity: &datazen_driver_api::verified_table_read::CommittedExportIdentity,
        read: datazen_driver_api::verified_table_read::VerifiedTableRead<'_>,
        callback: datazen_driver_api::QueryStreamCallback,
    ) -> Result<(), ResourceError> {
        if read.require_complete_key_domain {
            return Err(ResourceError::unsupported(
                &self.driver_id,
                "stream_committed_export",
                "Loaded or selected live rows are not authorized by a committed snapshot.",
            ));
        }
        let reader = self.committed_reader.as_ref().ok_or_else(|| {
            ResourceError::unsupported(
                &self.driver_id,
                "stream_committed_export",
                "Dedicated committed reader unavailable",
            )
        })?;
        reader
            .committed_full_select(read)
            .map_err(ResourceError::Driver)?;
        let mut claim = self.committed_claim(handle, read.target)?;
        let result = reader
            .stream_committed_export_owned(&claim.connection, identity, read, callback)
            .await;
        claim.succeeded = result.is_ok();
        result.map_err(ResourceError::Driver)
    }
}

#[async_trait::async_trait]
impl ResourceProvider for MysqlResourceProvider {
    fn provider_id(&self) -> &str {
        &self.driver_id
    }

    fn capabilities(&self) -> &CapabilityRegistry {
        &self.capabilities
    }

    fn namespace_shape(&self) -> &NamespaceShape {
        &self.namespace_shape
    }

    fn connection_handle(
        &self,
        handle: &ResourceHandle,
    ) -> Result<ConnectionHandle, ResourceError> {
        self.connection_of(handle, "connection_handle")
    }

    async fn describe_resource(
        &self,
        request: &DescribeResourceRequest,
    ) -> Result<ResourceDescriptor, ResourceError> {
        self.validate_target(&request.target)?;
        Ok(ResourceDescriptor {
            provider_id: self.driver_id.clone(),
            resource_key: request.connection_config.id.clone(),
            namespace_shape: self.namespace_shape.clone(),
            session_continuity: if fixed_purpose(request.purpose) {
                SessionContinuity::Fixed
            } else {
                SessionContinuity::Leased
            },
            reuse_policy: ReusePolicy::Unknown,
            initialization_requirements: Vec::<InitializationRequirement>::new(),
            connection_cost_policy: resource_connection_cost(
                &request.connection_config,
                request.purpose,
                false,
            ),
        })
    }

    async fn acquire_resource(
        &self,
        request: &AcquireResourceRequest,
        budget: &Arc<dyn BudgetPort>,
    ) -> Result<ResourceHandle, ResourceError> {
        self.acquire_with_export_mode(request, budget, false).await
    }

    fn committed_snapshot_export_port(
        &self,
    ) -> Option<&dyn datazen_driver_api::resource::CommittedSnapshotExportPort> {
        self.committed_reader.as_ref()?;
        Some(self)
    }

    async fn execute_on_resource(
        &self,
        handle: &ResourceHandle,
        execution_id: &QueryExecutionId,
        call: &CommandCall,
        sink: &dyn ResultSink,
    ) -> Result<ExecutionCompletion, ResourceError> {
        let connection = self.connection_of(handle, "execute_on_resource")?;
        let fixed = lock(&self.live)
            .get(handle.resource_key())
            .map(|resource| resource.fixed)
            .unwrap_or(false);
        if fixed
            && !matches!(
                call.command.as_str(),
                "query"
                    | "query_stream"
                    | "execute"
                    | "explain"
                    | "get_table_schema"
                    | "backup_dump"
            )
        {
            return Err(ResourceError::unsupported(
                &self.driver_id,
                "execute_on_resource",
                "this catalog/admin command does not execute on a retained session",
            ));
        }
        // Unqualified SQL resolves against the retained physical session,
        // including a USE issued by the user in an earlier execution.
        let target = if fixed {
            NamespaceTarget::empty()
        } else {
            self.target_of(handle)?
        };
        let sql_target = SqlTarget::new(target.database.as_deref(), target.schema.as_deref());

        // Register this execution id with the driver so `request_cancel` can
        // address exactly this run and never fall back to a session-wide kill.
        self.driver
            .prepare_query_execution(&connection, execution_id)
            .await
            .map_err(ResourceError::Driver)?;

        let outcome: Result<ExecutionCompletion, ResourceError> = async {
            let completion = match call.command.as_str() {
                "backup_dump" => {
                    if !fixed || self.driver_id != "mysql" {
                        return Err(ResourceError::unsupported(
                            &self.driver_id,
                            "backup_dump",
                            "retained session required",
                        ));
                    }
                    crate::backup_stream::dump(
                        &*self.driver,
                        &connection,
                        execution_id,
                        &call.input,
                        sink,
                    )
                    .await?;
                    self.completion(handle, Vec::new(), EffectOutcome::Completed)
                }
                "query" | "query_stream" => {
                    let sql = sql_of(&self.driver_id, &call.input)?;
                    let sql = self.driver.qualified_sql(&sql, sql_target);
                    let parameters: Option<Vec<Value>> = call
                        .input
                        .get("boundParameters")
                        .map(|value| serde_json::from_value(value.clone()))
                        .transpose()
                        .map_err(|_| {
                            DriverError::InvalidConfig("invalid bound parameters".into())
                        })?;
                    let results = self
                        .driver
                        .query_to_sink(
                            &connection,
                            execution_id,
                            &sql,
                            limit_of(&call.input),
                            parameters.as_deref(),
                            sink,
                        )
                        .await?;
                    self.completion(handle, results, self.effect_outcome(handle))
                }
                "execute" => {
                    let sql = sql_of(&self.driver_id, &call.input)?;
                    let rows_affected = if let Some(parameters) = call.input.get("boundParameters")
                    {
                        let parameters: Vec<Value> = serde_json::from_value(parameters.clone())
                            .map_err(|_| {
                                ResourceError::Driver(DriverError::QueryFailed(
                                    "invalid bound parameters".into(),
                                ))
                            })?;
                        let qualified = self.driver.qualified_sql(&sql, sql_target);
                        self.driver
                            .execute_with_params(&connection, &qualified, &parameters)
                            .await
                    } else {
                        self.driver.execute_at(&connection, &sql, sql_target).await
                    }
                    .map_err(ResourceError::Driver)?;
                    sink.write_statement_summary(StatementSummary {
                        statement_index: 0,
                        sql: sql.clone(),
                        rows_affected: Some(rows_affected),
                    })
                    .await?;
                    self.completion(handle, Vec::new(), self.effect_outcome(handle))
                }
                other => {
                    // Anything else is a driver command: the driver owns its own
                    // dispatch (admin commands, DDL helpers, ...). The result is
                    // carried losslessly as one JSON row.
                    let result = self
                        .driver
                        .execute_command(&connection, other, call.input.clone())
                        .await
                        .map_err(ResourceError::Driver)?;
                    sink.write_output(
                        serde_json::json!({ "kind": "commandResult", "data": result.data }),
                    )
                    .await?;
                    self.completion(handle, Vec::new(), self.effect_outcome(handle))
                }
            };
            Ok(completion)
        }
        .await;

        // Deregistering is best effort: a cleanup failure must not turn a
        // completed execution into an error the caller sees as a query failure.
        if let Err(_error) = self
            .driver
            .cleanup_query_execution(&connection, execution_id)
            .await
        {
            tracing::debug!(
                driver = %self.driver_id,
                command = %call.command,
                "execution cleanup did not complete"
            );
        }

        let mut outcome = outcome?;
        if fixed {
            let context = self
                .driver
                .observe_fixed_session(&connection)
                .await
                .map_err(ResourceError::Driver)?;
            self.reconcile_transaction(handle, &connection, context.transaction_state);
            // A native DDL statement can commit a transaction that was open
            // before dispatch. Do not publish the stale pre-statement effect.
            if context.transaction_state == TransactionState::Idle
                && outcome.effect_outcome == EffectOutcome::PartiallyApplied
            {
                outcome.effect_outcome = EffectOutcome::Completed;
            }
            outcome.context_after = context.clone();
            outcome.transaction_observation = self.transaction_observation(handle);
            outcome.transaction_observation.state = context.transaction_state;
            outcome.session_handles = self.session_handles_of(handle);
        }
        sink.complete().await?;
        Ok(outcome)
    }

    async fn observe_session(
        &self,
        handle: &ResourceHandle,
    ) -> Result<SessionObservation, ResourceError> {
        let connection = self.connection_of(handle, "observe_session")?;
        let revision = self.next_revision();
        let fixed = lock(&self.live)
            .get(handle.resource_key())
            .map(|resource| resource.fixed)
            .unwrap_or(false);
        let context = if fixed {
            self.driver
                .observe_fixed_session(&connection)
                .await
                .map_err(ResourceError::Driver)?
        } else {
            let mut context = SessionContext::unobserved();
            context.namespace.database = self.read_back_database(&connection).await?;
            context.confidence = if context.namespace.database.is_some() {
                ObservationConfidence::Partial
            } else {
                ObservationConfidence::Unknown
            };
            context
        };
        self.store_target(handle, context.namespace.clone());
        if fixed {
            self.reconcile_transaction(handle, &connection, context.transaction_state);
        }
        let mut transaction = self.transaction_observation(handle);
        if fixed {
            transaction.state = context.transaction_state;
        }
        transaction.revision = revision;
        Ok(SessionObservation {
            state: SessionState::Ready,
            context,
            transaction,
            handles: self.session_handles_of(handle),
            protocol_drained: true,
            resource_health: ResourceHealth::Healthy,
            context_revision: revision,
        })
    }

    async fn change_context(
        &self,
        handle: &ResourceHandle,
        desired: &NamespaceTarget,
    ) -> Result<ContextChangeDisposition, ResourceError> {
        let connection = self.connection_of(handle, "change_context")?;
        self.validate_target(desired)?;
        let database = match desired.database.as_deref() {
            Some(database) if !database.trim().is_empty() => database.trim().to_string(),
            // No database in the request: there is nothing this driver could
            // switch to. `unsupported` is the honest answer, not a fake success.
            _ => return Ok(ContextChangeDisposition::Unsupported),
        };

        if self.open_transaction_of(handle).is_some() {
            // The driver pinned a physical connection for the transaction
            // (`mysql.rs::begin_transaction`) and that connection does not
            // re-apply the pool's active database. Switching now would report
            // a context the open transaction is not running in.
            return Ok(ContextChangeDisposition::RequiresReplacement);
        }

        let use_sql =
            MysqlDriver::build_use_database_sql(&database).map_err(ResourceError::Driver)?;
        self.driver
            .execute_at(&connection, &use_sql, SqlTarget::new(None, None))
            .await
            .map_err(ResourceError::Driver)?;

        // Confirm on the wire. Anything other than an exact match is not a
        // confirmed switch, whatever the `USE` returned.
        match self.read_back_database(&connection).await? {
            Some(observed) if observed == database => {
                self.store_target(handle, NamespaceTarget::empty().with_database(database));
                Ok(ContextChangeDisposition::Confirmed)
            }
            _ => Ok(ContextChangeDisposition::RequiresReplacement),
        }
    }

    async fn begin_transaction(
        &self,
        handle: &ResourceHandle,
        options: &TransactionOptions,
    ) -> Result<TransactionObservation, ResourceError> {
        let connection = self.connection_of(handle, "begin_transaction")?;
        if let Some(level) = options.isolation_level.as_deref() {
            if !self
                .capabilities
                .capabilities
                .transactions
                .isolation_levels
                .iter()
                .any(|declared| declared.eq_ignore_ascii_case(level.trim()))
            {
                return Err(ResourceError::unsupported(
                    &self.driver_id,
                    "begin_transaction",
                    format!("isolation level `{level}` is not declared by this provider"),
                ));
            }
        }
        if self.open_transaction_of(handle).is_some() {
            return Err(ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().to_string(),
                state: "a transaction is already open on this resource".to_string(),
                operation: "begin_transaction".to_string(),
            });
        }
        // A read-only request maps onto the driver's real
        // `START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY`; anything
        // else is a plain transaction. The two are different wire statements,
        // so the distinction is preserved instead of being flattened.
        let snapshot = options.read_only == Some(true);
        if !snapshot && options.isolation_level.is_some() {
            self.driver
                .execute(
                    &connection,
                    "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ",
                )
                .await
                .map_err(ResourceError::Driver)?;
        }
        let transaction = if snapshot {
            self.driver.begin_read_snapshot(&connection).await
        } else {
            self.driver.begin_transaction(&connection).await
        }
        .map_err(ResourceError::Driver)?;
        let revision = self.next_revision();
        lock(&self.transactions).insert(
            handle.resource_key().to_string(),
            OpenTransaction {
                handle: copy_transaction(&transaction),
                snapshot,
            },
        );
        tracing::debug!(
            driver = %self.driver_id,
            snapshot,
            "transaction opened on a pinned connection"
        );
        Ok(TransactionObservation::begun(transaction.id, revision))
    }

    async fn commit_transaction(
        &self,
        handle: &ResourceHandle,
    ) -> Result<TransactionObservation, ResourceError> {
        // Ownership and epoch validation only: the driver resolves the pinned
        // connection itself, out of the `TransactionHandle`.
        self.connection_of(handle, "commit_transaction")?;
        let transaction = match self.take_transaction(handle, "commit_transaction") {
            Ok(transaction) => transaction,
            Err(error) => {
                if !lock(&self.live)
                    .get(handle.resource_key())
                    .map(|resource| resource.fixed)
                    .unwrap_or(false)
                {
                    return Err(error);
                }
                OpenTransaction {
                    handle: TransactionHandle {
                        id: "fixed_sql_transaction".into(),
                        connection_id: handle.resource_key().to_string(),
                    },
                    snapshot: false,
                }
            }
        };
        let revision = self.next_revision();
        match self.driver.commit(transaction.handle).await {
            Ok(()) => Ok(TransactionObservation::finished(
                TransactionState::Idle,
                EffectOutcome::Completed,
                revision,
            )),
            // A failed COMMIT leaves the outcome genuinely unknown. Reporting
            // `Unknown` is the supported way to say so; claiming `RolledBack`
            // or `Completed` here would be a fabrication.
            Err(_error) => Ok(TransactionObservation::finished(
                TransactionState::Unknown,
                EffectOutcome::Unknown,
                revision,
            )),
        }
    }

    async fn rollback_transaction(
        &self,
        handle: &ResourceHandle,
    ) -> Result<TransactionObservation, ResourceError> {
        // Ownership and epoch validation only: the driver resolves the pinned
        // connection itself, out of the `TransactionHandle`.
        self.connection_of(handle, "rollback_transaction")?;
        let transaction = match self.take_transaction(handle, "rollback_transaction") {
            Ok(transaction) => transaction,
            Err(error) => {
                if !lock(&self.live)
                    .get(handle.resource_key())
                    .map(|resource| resource.fixed)
                    .unwrap_or(false)
                {
                    return Err(error);
                }
                OpenTransaction {
                    handle: TransactionHandle {
                        id: "fixed_sql_transaction".into(),
                        connection_id: handle.resource_key().to_string(),
                    },
                    snapshot: false,
                }
            }
        };
        let revision = self.next_revision();
        match self.driver.rollback(transaction.handle).await {
            Ok(()) => Ok(TransactionObservation::finished(
                TransactionState::Idle,
                EffectOutcome::RolledBack,
                revision,
            )),
            Err(_error) => Ok(TransactionObservation::finished(
                TransactionState::Unknown,
                EffectOutcome::Unknown,
                revision,
            )),
        }
    }

    async fn request_cancel(
        &self,
        handle: &ResourceHandle,
        execution_id: &QueryExecutionId,
    ) -> Result<CancelReceipt, ResourceError> {
        let connection = self.connection_of(handle, "request_cancel")?;
        let receipt = |disposition: CancelDisposition| CancelReceipt {
            execution_id: execution_id.clone(),
            disposition,
            state: None,
        };
        if !self.driver.supports_query_execution_cancel() {
            return Ok(receipt(CancelDisposition::Unsupported));
        }
        match self
            .driver
            .cancel_query_with_execution(&connection, execution_id)
            .await
        {
            Ok(()) => Ok(CancelReceipt {
                execution_id: execution_id.clone(),
                disposition: CancelDisposition::Requested,
                state: Some(ExecutionState::CancelRequested),
            }),
            // Not addressable by this driver: an explicit refusal, never a
            // session-wide kill and never a silent success.
            Err(DriverError::Unsupported(_))
            | Err(DriverError::NotSupported(_))
            | Err(DriverError::QueryExecutionSessionMismatch) => {
                Ok(receipt(CancelDisposition::Unsupported))
            }
            Err(DriverError::QueryExecutionNotFound(_)) => {
                Ok(receipt(CancelDisposition::NotRegistered))
            }
            Err(error) => Err(ResourceError::Driver(error)),
        }
    }

    async fn reset_resource(
        &self,
        handle: &ResourceHandle,
        _baseline: &Baseline,
    ) -> Result<ResetDisposition, ResourceError> {
        let _ = self.connection_of(handle, "reset_resource")?;
        // `reset_for_reuse` is `Unsupported`: the provider has no verified
        // path back to a baseline, and a pool of size one is not a reason to
        // claim one (migration doc §6.1). The caller must re-acquire.
        Ok(ResetDisposition::Discard)
    }

    async fn close_resource(
        &self,
        handle: &ResourceHandle,
    ) -> Result<CloseDisposition, ResourceError> {
        handle.check(&self.driver_id, self.runtime_epoch)?;
        // Missing bookkeeping is not evidence of physical closure.
        if handle.is_closed() {
            return Ok(CloseDisposition::Closed);
        }
        // Dropping a timed-out close releases this gate so verification can retry.
        let Ok(_close_guard) = self.close_gate.try_lock() else {
            return Ok(CloseDisposition::CloseUnconfirmed);
        };
        let (connection, budget, permit) = {
            let mut live = lock(&self.live);
            let resource = live.get_mut(handle.resource_key()).ok_or_else(|| {
                ResourceError::InvalidResourceState {
                    resource_key: handle.resource_key().into(),
                    operation: "close_resource".into(),
                    state: "resource is not held by this provider and closure is unconfirmed"
                        .into(),
                }
            })?;
            // An unresolved transaction forbids reuse, not physical teardown.
            // Quarantine verification only retries close_resource; disconnect
            // drops its pinned connection and awaits the original pools closing.
            // Retain transaction bookkeeping until that closure is confirmed.
            // Persist before awaiting: other resource operations are refused
            // while closing, including after a failed or dropped attempt. A
            // later close retries the original retained driver pools.
            if resource.export_only == ExportOnly::Busy {
                return Ok(CloseDisposition::CloseUnconfirmed);
            }
            resource.close_started = true;
            (
                resource.connection.clone(),
                Arc::clone(&resource.budget),
                resource.permit.clone(),
            )
        };
        if let Err(error) = self.driver.disconnect(connection).await {
            // Keep the resource and permit addressable for quarantine and retry.
            tracing::warn!(
                driver = %self.driver_id,
                "disconnect failed during close; resource and budget permit are retained"
            );
            return Err(ResourceError::Driver(error));
        }
        budget.release_physical_connections(&permit).await?;
        // Publish confirmation only after both physical closure and accounting
        // completed. Until then any repeated close remains unconfirmed.
        handle.mark_closed();
        lock(&self.transactions).remove(handle.resource_key());
        lock(&self.live).remove(handle.resource_key());
        Ok(CloseDisposition::Closed)
    }

    async fn close_handle(
        &self,
        handle: &ResourceHandle,
        session_handle: &SessionHandleRef,
    ) -> Result<(), ResourceError> {
        handle.check(&self.driver_id, self.runtime_epoch)?;
        // The resource is gone, so every handle issued on it went with it —
        // and this provider issued none in the first place. Repeating the close
        // carries no information; refusing it would make a host that closed the
        // resource before this ref look like a caller that missed its own
        // handle. Ordered *after* the ownership check, exactly as postgres
        // does: a closed resource does not excuse a ref belonging to another
        // one, so "closed + foreign" is still refused as the ownership
        // failure it is — postgres reports exactly that as
        // `InvalidResourceState`.
        if !session_handle.belongs_to(handle.resource_key(), self.runtime_epoch)
            || session_handle.kind != SessionHandleKind::Transaction
        {
            return Err(ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().into(),
                operation: "close_handle".into(),
                state: "foreign or unsupported session handle".into(),
            });
        }
        if handle.is_closed() {
            return Ok(());
        }
        let transaction = self.open_transaction_of(handle).ok_or_else(|| {
            ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().into(),
                operation: "close_handle".into(),
                state: "transaction handle is not registered".into(),
            }
        })?;
        if transaction.handle.id != session_handle.handle_id {
            return Err(ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().into(),
                operation: "close_handle".into(),
                state: "transaction handle is not registered".into(),
            });
        }
        self.driver
            .rollback(transaction.handle)
            .await
            .map_err(ResourceError::Driver)?;
        lock(&self.transactions).remove(handle.resource_key());
        Ok(())
    }
}

#[cfg(test)]
#[path = "resource_capability_tests.rs"]
mod capability_tests;
#[cfg(test)]
mod committed_export_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
#[path = "resource_tests.rs"]
mod tests;

fn fixed_purpose(purpose: datazen_driver_api::resource::ResourcePurpose) -> bool {
    matches!(
        purpose,
        datazen_driver_api::resource::ResourcePurpose::InteractiveQuery
            | datazen_driver_api::resource::ResourcePurpose::AgentSession
    )
}

/// The one place a MySQL resource's physical cost is decided.
///
/// `describe_resource` and `acquire_resource` must never disagree: the descriptor's
/// number is what the host sizes a budget from, and the acquire is what the driver
/// actually charges. Both call this, so the two answers cannot drift.
///
/// A fixed resource (interactive query / agent session / pinned stream / open
/// transaction) holds exactly **one** physical connection for the session's
/// lifetime, whatever the configured pool size. A leased resource opens the data
/// pool, so it is charged the pool bound. Either way the driver-internal control
/// connection is not charged — it is shared per (connection identity, database)
/// and never runs user SQL.
///
/// Metadata inspection is its own case: it is short-lived and runs one command
/// at a time, so it needs **one** connection and must be charged one. Charging
/// the pool bound (10 by default) let a single Schema Diff metadata read claim
/// more than half of the host's 16-connection physical budget; with a few
/// connections open the read was then refused outright, and the migration
/// windows reported nothing but an empty object list. PostgreSQL charges this
/// purpose one connection (`METADATA_POOL_CONNECTIONS`); the two drivers must
/// price the same contract the same way.
fn resource_connection_cost(
    config: &ConnectionConfig,
    purpose: datazen_driver_api::resource::ResourcePurpose,
    fixed: bool,
) -> ConnectionCostPolicy {
    if fixed_purpose(purpose) || fixed {
        ConnectionCostPolicy::PoolBounded {
            max_physical_connections: FIXED_SESSION_CONNECTIONS,
        }
    } else if matches!(
        purpose,
        datazen_driver_api::resource::ResourcePurpose::MetadataInspection
    ) {
        ConnectionCostPolicy::PoolBounded {
            max_physical_connections: METADATA_POOL_CONNECTIONS,
        }
    } else {
        mysql_connection_cost(config)
    }
}

/// Physical connections a metadata-inspection MySQL resource holds. Matches the
/// PostgreSQL driver: one command at a time, one connection, one unit of budget.
const METADATA_POOL_CONNECTIONS: u32 = 1;

/// Physical connections a fixed (session-scoped) MySQL resource holds.
const FIXED_SESSION_CONNECTIONS: u32 = 1;
