//! Durable application of a detached window's exact reviewed change selection.
use std::{
    collections::HashMap,
    fs::OpenOptions,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use datazen::{
    application::ConnectionUseCases,
    connection::application::ConnectionService,
    execution::{
        EffectOutcome, IdempotentOperation, SessionHandle,
        application::{
            LivePurpose,
            orchestration::RuntimeConnectionUseCases,
            requests::{CloseMode, CloseSessionRequest, OpenSessionRequest},
        },
        runtime::budget::{BudgetConfig, BudgetLedger},
        target::{ExecutionTarget, NamespaceTarget},
    },
    history::{HistoryService, MigrationRunRecord},
    jobs::{
        EndpointRef, EndpointRole, JobClock, JobHost, SystemJobClock,
        job::{JobDefinition, JobDetails, JobRecoveryTarget, JobState, RecoveryFilter},
    },
    migration::{
        data_sync::{
            DataSyncError, Endpoint, SyncOptions,
            job::{
                ApplySpec, DataSyncHandler, FailureSink, HostConnectionConfigs,
                RecordingDataSyncHost, RuntimeDataSyncHost, SyncArtifactStore,
                artifact::{ChangeBlock, ChangeSetArtifact, artifact_digest},
                body::{APPLY_KIND, HANDLER_VERSION},
                host::ArtifactRepositoryGuard,
            },
        },
        data_transfer::transfer::adapter_registry::SyncAdapterRegistry,
    },
    services::migration_endpoint::checked_identify,
    shared::{
        context::{OwnerRef, RequestContext},
        id::{ConnectionId, IdempotencyKey, JobId, WorkerId},
    },
};
use datazen_driver_api::ConnectionConfig;
use datazen_ui_api::{
    DataSyncExecutionOutcome, native_data_sync::ApplyResult, native_transfer::TransferEndpoint,
};
use fd_lock::RwLock;
use sha2::{Digest, Sha256};

const JOBS_UNAVAILABLE: &str = "The local Data Sync job store is unavailable.";
const SCOPE_CHANGED: &str = "The saved Data Sync connection or schema changed. Compare again.";

pub(in super::super) fn jobs_lock(directory: &Path) -> Option<RwLock<std::fs::File>> {
    let path = directory.join("rune-data-sync-jobs.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    Some(RwLock::new(file))
}

pub(in super::super) async fn jobs_host(directory: &Path) -> Result<JobHost, String> {
    let clock: Arc<dyn JobClock> = Arc::new(SystemJobClock);
    let repository = datazen_local_jobs::SqliteJobRepository::open(
        &directory.join("rune-data-sync-jobs.sqlite"),
        Arc::clone(&clock),
        300,
    )
    .map_err(|_| JOBS_UNAVAILABLE)?;
    let ledger = Arc::new(Mutex::new(BudgetLedger::new(BudgetConfig::team_default())));
    let host = JobHost::new(Arc::new(repository), ledger, clock);
    host.mark_restart_candidates_for_verification(
        crate::host_request_context(),
        RecoveryFilter {
            kinds: vec![APPLY_KIND.into()],
            ..Default::default()
        },
    )
    .await
    .map_err(|_| JOBS_UNAVAILABLE)?;
    Ok(host)
}

pub(super) struct ReviewedApply {
    pub source: TransferEndpoint,
    pub target: TransferEndpoint,
    pub artifact: ChangeSetArtifact,
    pub selection: Vec<ChangeBlock>,
    pub options: SyncOptions,
    pub destructive_confirmed: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    service: &Arc<ConnectionService>,
    runtime: &Arc<RuntimeConnectionUseCases>,
    jobs: &JobHost,
    history: &HistoryService,
    request: ReviewedApply,
    cancelled: &AtomicBool,
) -> Result<ApplyResult, String> {
    let source = open(
        service,
        runtime,
        &request.source,
        EndpointRole::SourceReader,
    )
    .await?;
    let result = match open(
        service,
        runtime,
        &request.target,
        EndpointRole::TargetWriter,
    )
    .await
    {
        Ok(target) => {
            let result = dispatch(
                service, runtime, jobs, history, request, &source, &target, cancelled,
            )
            .await;
            close(runtime, target.handle).await;
            result
        }
        Err(error) => Err(error),
    };
    close(runtime, source.handle).await;
    result
}

struct Opened {
    endpoint: Endpoint,
    handle: SessionHandle,
    budget: EndpointRef,
    recovery: JobRecoveryTarget,
}

async fn open(
    service: &ConnectionService,
    runtime: &RuntimeConnectionUseCases,
    reviewed: &TransferEndpoint,
    role: EndpointRole,
) -> Result<Opened, String> {
    let ctx = crate::host_request_context();
    let scope = reviewed
        .sql_scope
        .as_ref()
        .ok_or("SQLite Data Sync is read-only.")?;
    let config =
        super::super::live_transfer::read_profile(service, &reviewed.connection_id).await?;
    if config.database_type != scope.engine
        || config.database.as_deref() != Some(scope.database.as_str())
    {
        return Err(SCOPE_CHANGED.into());
    }
    if role == EndpointRole::TargetWriter && config.read_only {
        return Err("The selected target connection is read-only.".into());
    }
    let connection_id = ConnectionId::new(reviewed.connection_id.clone());
    let namespace = NamespaceTarget::new(
        Some(scope.database.clone()),
        None,
        scope.schema.clone(),
        Vec::new(),
    );
    let token = runtime
        .issue_submission_token(ctx, IdempotentOperation::OpenSession, None)
        .await
        .map_err(|_| "Could not authorize the dedicated Data Sync session.")?;
    let handle = runtime
        .open_session(
            ctx,
            OpenSessionRequest {
                initial_target: ExecutionTarget::new(connection_id.clone(), namespace),
                owner: OwnerRef::ClientSession {
                    client_instance_id: ctx.client_instance_id.clone(),
                    purpose: "native-data-sync-apply".into(),
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await
        .map_err(|_| "Could not open the dedicated Data Sync session.")?
        .session
        .handle;
    let verified = async {
        let (view, lease) = runtime
            .borrow_live_connection_by_id(
                ctx,
                handle.db_session_id.as_str(),
                LivePurpose::Inspection,
            )
            .await
            .map_err(|_| SCOPE_CHANGED)?;
        if view.connection_id != connection_id {
            return Err(SCOPE_CHANGED);
        }
        let connection = lease.connection().map_err(|_| SCOPE_CHANGED)?;
        let driver = connection.driver();
        let live_identity = driver
            .physical_database_identity(connection.handle(), &scope.database)
            .await
            .ok()
            .flatten()
            .ok_or(SCOPE_CHANGED)?;
        if live_identity != reviewed.identity
            || super::compare::server_scope(driver.as_ref(), &config)
                .as_ref()
                .ok()
                != Some(scope)
        {
            return Err(SCOPE_CHANGED);
        }
        let physical = checked_identify(&config, driver.as_ref()).map_err(|_| SCOPE_CHANGED)?;
        let scope_digest = Sha256::digest(
            serde_json::to_vec(&(&scope.database, &scope.schema)).map_err(|_| SCOPE_CHANGED)?,
        );
        Ok((
            EndpointRef {
                connection_id,
                service_key: physical.service_key,
                objects: vec![format!("scope:{scope_digest:x}")],
                role,
            },
            JobRecoveryTarget {
                connection_id: config.id.clone(),
                object_ids: vec![format!("scope:{scope_digest:x}")],
            },
        ))
    }
    .await;
    let (budget, recovery) = match verified {
        Ok(verified) => verified,
        Err(error) => {
            close(runtime, handle).await;
            return Err(error.into());
        }
    };
    Ok(Opened {
        endpoint: Endpoint::new(
            handle.db_session_id.as_str(),
            scope.database.clone(),
            scope.schema.clone(),
        ),
        handle,
        budget,
        recovery,
    })
}

async fn close(runtime: &RuntimeConnectionUseCases, handle: SessionHandle) {
    if runtime
        .close_session(
            crate::host_request_context(),
            CloseSessionRequest::new(handle, CloseMode::RollbackAndClose),
        )
        .await
        .is_err()
    {
        tracing::warn!("Data Sync job-owned session cleanup was not confirmed");
    }
}

struct Configs(Arc<ConnectionService>);

#[async_trait::async_trait]
impl HostConnectionConfigs for Configs {
    async fn connection_config(
        &self,
        ctx: &RequestContext,
        connection_id: &str,
    ) -> Option<ConnectionConfig> {
        let scope = datazen::connection::ConnectionScope::new(ctx.organization_id.as_str());
        self.0.get(&scope, connection_id).await.ok().flatten()
    }
}

/// Keep the artifact and subset inside this one accepted job's execution.
struct Artifact {
    full: ChangeSetArtifact,
    selected: Vec<ChangeBlock>,
}

#[async_trait::async_trait]
impl SyncArtifactStore for Artifact {
    async fn store_artifact(
        &self,
        _: ChangeSetArtifact,
    ) -> Result<ArtifactRepositoryGuard, DataSyncError> {
        Err(DataSyncError::validation(
            "This accepted job already owns a frozen comparison.",
        ))
    }

    async fn load_artifact(&self, plan: &str) -> Result<Option<ChangeSetArtifact>, DataSyncError> {
        Ok((self.full.plan_id == plan).then(|| self.full.clone()))
    }

    async fn selection(
        &self,
        plan: &str,
        revision: u64,
    ) -> Result<Vec<ChangeBlock>, DataSyncError> {
        if self.full.plan_id != plan || revision != 1 {
            return Err(DataSyncError::validation("Data Sync review expired."));
        }
        Ok(self.selected.clone())
    }
}

#[derive(Default)]
struct Failure(Mutex<Option<&'static str>>);

impl FailureSink for Failure {
    fn record(&self, _: &str, message: String) {
        let safe = if message.contains("PlanStale") || message.contains("fingerprint changed") {
            "The table structure changed after review. Compare again."
        } else if message.to_ascii_lowercase().contains("conflict") {
            "The target row changed after review. Compare again."
        } else {
            "Data Sync could not finish applying the reviewed changes."
        };
        if let Ok(mut state) = self.0.lock() {
            *state = Some(safe);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn dispatch(
    service: &Arc<ConnectionService>,
    runtime: &Arc<RuntimeConnectionUseCases>,
    jobs: &JobHost,
    history: &HistoryService,
    mut request: ReviewedApply,
    source: &Opened,
    target: &Opened,
    cancelled: &AtomicBool,
) -> Result<ApplyResult, String> {
    let ctx = crate::host_request_context();
    request.artifact.digest = artifact_digest(
        &request.artifact.blocks,
        &request.artifact.source,
        &request.artifact.target,
    );
    request.artifact.source = source.endpoint.clone();
    request.artifact.target = target.endpoint.clone();
    let selected_count = request.selection.len() as u64;
    let plan_id = request.artifact.plan_id.clone();
    let requested_job_id = JobId::new(format!("sync-{plan_id}"));
    let idempotency_key = IdempotencyKey::new(format!("data-sync-apply:{plan_id}"));
    let endpoints = [source.budget.clone(), target.budget.clone()];
    jobs.ensure_endpoint_services(&endpoints)
        .map_err(|_| JOBS_UNAVAILABLE)?;
    let definition = JobDefinition {
        job_id: requested_job_id.clone(),
        organization_id: ctx.organization_id.clone(),
        owner: OwnerRef::ClientSession {
            client_instance_id: ctx.client_instance_id.clone(),
            purpose: "native-data-sync-apply".into(),
        },
        kind: APPLY_KIND.into(),
        payload: serde_json::json!({
            "planVersion": HANDLER_VERSION,
            "handlerVersion": HANDLER_VERSION,
            "checkpointVersion": HANDLER_VERSION,
            "planId": plan_id,
            "consumedPlanId": plan_id,
            "selectionRevision": 1,
            "planDigest": format!("sha256:{}", request.artifact.digest),
            "targetBeforeFingerprint": format!("sha256:{}", request.artifact.structure_fingerprint),
            "confirmedDestructive": request.destructive_confirmed,
            "recoveryTargets": [&source.recovery, &target.recovery],
            "recoveryPolicy": "verify-only",
        }),
        created_at: jobs.now(),
    };
    let receipt = jobs
        .accept(ctx, definition, &idempotency_key)
        .await
        .map_err(|_| JOBS_UNAVAILABLE)?;
    let id = receipt.view.job_id;
    let failure = Arc::new(Failure::default());
    if receipt.view.state == JobState::Queued && id == requested_job_id {
        if cancelled.load(Ordering::Acquire) {
            jobs.cancel(ctx, &id).await.map_err(|_| JOBS_UNAVAILABLE)?;
        } else {
            let port = RuntimeDataSyncHost::new(
                Arc::clone(runtime),
                ctx.clone(),
                Arc::new(Configs(Arc::clone(service))),
                Arc::new(Artifact {
                    full: request.artifact,
                    selected: request.selection,
                }),
                Arc::new(SyncAdapterRegistry::new()),
                source.endpoint.clone(),
                target.endpoint.clone(),
                HashMap::new(),
            );
            let recording =
                RecordingDataSyncHost::new(Arc::new(port), id.as_str(), failure.clone());
            let handler = Arc::new(DataSyncHandler::for_apply_with_endpoints(
                ApplySpec {
                    plan_id,
                    selection_revision: 1,
                    options: request.options,
                },
                Arc::new(recording),
                source.endpoint.clone(),
                target.endpoint.clone(),
            ));
            let worker = WorkerId::new("native-data-sync");
            let run = jobs.dispatch(ctx, &id, &worker, &endpoints, handler);
            let watch = async {
                while !cancelled.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                if jobs.cancel(ctx, &id).await.is_err() {
                    tracing::warn!("Data Sync cancellation intent could not be persisted");
                }
            };
            tokio::pin!(run);
            let outcome = tokio::select! {
                result = &mut run => result,
                _ = watch => run.await,
            };
            if outcome.is_err() {
                let repo = jobs.repository();
                let record = jobs
                    .get(ctx, id.clone())
                    .await
                    .map_err(|_| JOBS_UNAVAILABLE)?;
                match record.view.state {
                    JobState::Queued => {
                        let _ = repo
                            .mark_failed_unstarted(ctx, &id, "dispatchNotStarted")
                            .await;
                    }
                    JobState::Running => {
                        let _ = jobs
                            .mark_restart_candidates_for_verification(
                                ctx,
                                RecoveryFilter {
                                    kinds: vec![APPLY_KIND.into()],
                                    ..Default::default()
                                },
                            )
                            .await;
                    }
                    _ => {}
                }
            }
        }
    }
    let details = jobs.details(ctx, id).await.map_err(
        |_| "Data Sync status is unavailable. Review the target before starting another sync.",
    )?;
    let reason = failure.0.lock().ok().and_then(|state| *state);
    let result = project_result(&details, reason);
    if details.job.state.is_terminal() {
        let record = history_record(&details, &result, source, target, selected_count);
        if history.save_migration_run(&record).await.is_err() {
            tracing::warn!(
                "The durable Data Sync job completed but its migration history could not be updated"
            );
        }
    }
    Ok(result)
}

fn project_result(details: &JobDetails, reason: Option<&'static str>) -> ApplyResult {
    let outcome = match details.job.effect_outcome {
        Some(EffectOutcome::Completed) => DataSyncExecutionOutcome::Committed,
        Some(EffectOutcome::PartiallyApplied) => DataSyncExecutionOutcome::PartiallyApplied,
        Some(EffectOutcome::RolledBack) => DataSyncExecutionOutcome::RolledBack,
        Some(EffectOutcome::NotStarted) => DataSyncExecutionOutcome::NotStarted,
        None | Some(EffectOutcome::Unknown) => DataSyncExecutionOutcome::Unknown,
    };
    let rows = |operation: &str| {
        details
            .commit_boundaries
            .iter()
            .filter_map(|boundary| {
                let reached = boundary
                    .evidence
                    .iter()
                    .any(|entry| entry.strip_prefix("operation=") == Some(operation));
                reached
                    .then(|| {
                        boundary
                            .evidence
                            .iter()
                            .find_map(|entry| entry.strip_prefix("affected=")?.parse::<u64>().ok())
                    })
                    .flatten()
            })
            .sum()
    };
    let message = match (outcome, details.job.state) {
        (DataSyncExecutionOutcome::Committed, JobState::Succeeded) => None,
        (DataSyncExecutionOutcome::Unknown, _) => Some("The commit outcome is unknown. Review the target before starting another sync."),
        (DataSyncExecutionOutcome::PartiallyApplied, _) => Some("Only the confirmed batches were applied. Review the target before starting another sync."),
        (_, JobState::Cancelled) => Some("Data Sync Apply cancelled."),
        _ => Some(reason.unwrap_or("Data Sync could not finish applying the reviewed changes.")),
    }.map(str::to_owned);
    ApplyResult {
        outcome,
        message,
        inserted: rows("insert"),
        updated: rows("update"),
        deleted: rows("delete"),
    }
}

fn history_record(
    details: &JobDetails,
    result: &ApplyResult,
    source: &Opened,
    target: &Opened,
    selected_count: u64,
) -> MigrationRunRecord {
    let completed = details.job.state == JobState::Succeeded;
    let cancelled = details.job.state == JobState::Cancelled;
    let committed = result.inserted + result.updated + result.deleted;
    let outcome = result.outcome;
    let rollback = match outcome {
        DataSyncExecutionOutcome::Committed => "notRequired",
        DataSyncExecutionOutcome::RolledBack => "rolledBack",
        DataSyncExecutionOutcome::NotStarted => "notStarted",
        _ => "unknown",
    };
    MigrationRunRecord {
        id: details.job.job_id.as_str().to_owned(),
        operation: "dataSync".into(),
        status: if completed {
            "completed"
        } else if cancelled {
            "cancelled"
        } else {
            "failed"
        }
        .into(),
        outcome: outcome.as_str().into(),
        phase: "finished".into(),
        profile_id: None,
        profile_revision: None,
        source_connection_id: Some(source.recovery.connection_id.clone()),
        target_connection_id: Some(target.recovery.connection_id.clone()),
        started_at: details.job.created_at.as_str().to_owned(),
        finished_at: Some(details.job.updated_at.as_str().to_owned()),
        selected_count,
        committed_count: committed,
        failed_count: if completed || cancelled || outcome == DataSyncExecutionOutcome::Unknown {
            0
        } else {
            selected_count.saturating_sub(committed)
        },
        conflict_count: 0,
        cancelled,
        rollback_outcome: rollback.into(),
        error_summary: result.message.clone(),
    }
}
