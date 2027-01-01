//! Persistent lifecycle for a detached, read-only comparison.
//! The preview stays in the originating window session and is regenerated
//! after restart rather than replaying a comparison from a stale endpoint.
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use datazen::{
    connection::application::ConnectionService,
    execution::{
        domain::ExecutionErrorCode, runtime::driver_registry::DriverRegistry, EffectOutcome,
    },
    jobs::{
        job::{Checkpoint, JobDefinition, JobState},
        CancelToken, EndpointRef, EndpointRole, FrozenPlan, JobError, JobHandler, JobHost,
        RecoveryVerdict, StageOutcome, StageSpec, StageTerminal,
    },
    migration::data_sync::{
        job::body::{CHECKPOINT_VERSION, HANDLER_VERSION, PLAN_VERSION, PREPARE_KIND},
        SyncOptions,
    },
    services::migration_endpoint::checked_identify,
    shared::id::{ConnectionId, IdempotencyKey, JobId, StageId, WorkerId},
};
use datazen_ui_api::{
    native_data_sync::{ApplyJobReceipt, TablePair},
    native_transfer::TransferEndpoint,
    native_transfer_scope::SourceSelection,
};

use super::{apply, compare, Plan, CANCELLED, JOBS_UNAVAILABLE};

pub(super) struct Input {
    pub source: TransferEndpoint,
    pub target: TransferEndpoint,
    pub tables: Vec<TablePair>,
    pub scopes: BTreeMap<String, SourceSelection>,
    pub options: SyncOptions,
}

struct Prepare {
    connections: Arc<ConnectionService>,
    registry: Arc<DriverRegistry>,
    input: Mutex<Option<Input>>,
    result: Mutex<Option<Result<Plan, String>>>,
}

#[async_trait::async_trait]
impl JobHandler for Prepare {
    fn kind(&self) -> &str {
        PREPARE_KIND
    }

    fn handler_version(&self) -> u64 {
        HANDLER_VERSION
    }

    fn validate_plan(&self, plan: &FrozenPlan) -> Result<Vec<StageSpec>, JobError> {
        if plan.kind != PREPARE_KIND || plan.is_apply || plan.handler_version != HANDLER_VERSION {
            return Err(JobError::PlanProjectionInvalid(
                "invalid Data Sync prepare plan".into(),
            ));
        }
        Ok(vec![StageSpec {
            stage_id: StageId::new("prepare"),
            kind: "prepare".into(),
            depends_on: Vec::new(),
        }])
    }

    async fn run_stage(
        &self,
        stage: &StageSpec,
        cancel: &CancelToken,
    ) -> Result<StageOutcome, JobError> {
        let error =
            || JobError::PlanProjectionInvalid("Data Sync comparison is unavailable".into());
        let input = self
            .input
            .lock()
            .map_err(|_| error())?
            .take()
            .ok_or_else(error)?;
        let result = compare::run(
            &self.connections,
            &self.registry,
            input.source,
            input.target,
            input.tables,
            input.scopes,
            input.options,
            cancel.flag(),
        )
        .await;
        let (terminal, effect_outcome, error_code) = if cancel.is_cancelled() {
            (
                StageTerminal::Cancelled,
                EffectOutcome::NotStarted,
                Some(ExecutionErrorCode::Cancelled),
            )
        } else if result.is_ok() {
            (StageTerminal::Succeeded, EffectOutcome::Completed, None)
        } else {
            (
                StageTerminal::Failed,
                EffectOutcome::NotStarted,
                Some(ExecutionErrorCode::HostRejected),
            )
        };
        *self.result.lock().map_err(|_| error())? = Some(result);
        Ok(StageOutcome {
            stage_id: stage.stage_id.clone(),
            terminal,
            progress: Default::default(),
            commit_boundaries: Vec::new(),
            execution_ids: Vec::new(),
            artifact_ids: Vec::new(),
            effect_outcome,
            error_code,
        })
    }

    fn verify_recovery(&self, _: &Checkpoint) -> RecoveryVerdict {
        RecoveryVerdict::Reject {
            reason: "Start a fresh Data Sync comparison.".into(),
        }
    }
}

async fn read_endpoint(
    connections: &ConnectionService,
    registry: &DriverRegistry,
    endpoint: &TransferEndpoint,
) -> Result<EndpointRef, String> {
    let config =
        super::super::transfer_support::read_profile(connections, &endpoint.connection_id).await?;
    crate::live_tunnels::require_direct_native_connection(&config)?;
    let driver = registry
        .get(&config.database_type)
        .await
        .ok_or("The Data Sync driver is unavailable.")?;
    let physical = checked_identify(&config, driver.as_ref())
        .map_err(|_| "Could not verify the Data Sync endpoint.")?;
    Ok(EndpointRef {
        connection_id: ConnectionId::new(endpoint.connection_id.clone()),
        service_key: physical.service_key,
        objects: Vec::new(),
        role: EndpointRole::SourceReader,
    })
}

pub(super) async fn run(
    jobs: &JobHost,
    connections: &Arc<ConnectionService>,
    registry: &Arc<DriverRegistry>,
    input: Input,
    cancelled: &AtomicBool,
    progress: &(dyn Fn(ApplyJobReceipt) + Sync),
) -> Result<Plan, String> {
    let ctx = crate::host_request_context();
    let endpoints = [
        read_endpoint(connections, registry, &input.source).await?,
        read_endpoint(connections, registry, &input.target).await?,
    ];
    jobs.ensure_endpoint_services(&endpoints)
        .map_err(|_| JOBS_UNAVAILABLE)?;
    let id = JobId::new(format!("sync-prepare-{}", uuid::Uuid::new_v4()));
    let recovery_targets = [
        super::recovery::target(&input.source)?.1,
        super::recovery::target(&input.target)?.1,
    ];
    let definition = JobDefinition {
        job_id: id.clone(),
        organization_id: ctx.organization_id.clone(),
        owner: apply::job_owner(ctx),
        kind: PREPARE_KIND.into(),
        payload: serde_json::json!({
            "planVersion": PLAN_VERSION,
            "handlerVersion": HANDLER_VERSION,
            "checkpointVersion": CHECKPOINT_VERSION,
            "recoveryTargets": recovery_targets,
            "recoveryPolicy": "verify-only",
        }),
        created_at: jobs.now(),
    };
    let accepted = jobs
        .accept(ctx, definition, &IdempotencyKey::new(id.as_str()))
        .await
        .map_err(|_| JOBS_UNAVAILABLE)?;
    let mut latest = apply::job_receipt(&accepted.view);
    progress(latest.clone());
    if cancelled.load(Ordering::Acquire) {
        let record = jobs.cancel(ctx, &id).await.map_err(|_| JOBS_UNAVAILABLE)?;
        progress(apply::job_receipt(&record.view));
        return Err(CANCELLED.into());
    }
    let handler = Arc::new(Prepare {
        connections: Arc::clone(connections),
        registry: Arc::clone(registry),
        input: Mutex::new(Some(input)),
        result: Mutex::new(None),
    });
    let worker = WorkerId::new("native-data-sync-prepare");
    let dispatch = jobs.dispatch(ctx, &id, &worker, &endpoints, handler.clone());
    tokio::pin!(dispatch);
    let mut refresh = tokio::time::interval(Duration::from_millis(100));
    refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut cancel_sent = false;
    let dispatch_result = loop {
        tokio::select! {
            result = &mut dispatch => break result,
            _ = refresh.tick() => {
                if !cancel_sent && cancelled.load(Ordering::Acquire) {
                    cancel_sent = jobs.cancel(ctx, &id).await.is_ok();
                }
                if let Ok(record) = jobs.get(ctx, id.clone()).await {
                    let current = apply::job_receipt(&record.view);
                    if latest != current {
                        progress(current.clone());
                        latest = current;
                    }
                }
            }
        }
    };
    if dispatch_result.is_err() {
        let _ = jobs
            .repository()
            .mark_failed_unstarted(ctx, &id, "dispatchNotStarted")
            .await;
    }
    let record = jobs
        .get(ctx, id.clone())
        .await
        .map_err(|_| JOBS_UNAVAILABLE)?;
    progress(apply::job_receipt(&record.view));
    if record.view.state == JobState::Cancelled || cancelled.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let result = handler.result.lock().map_err(|_| JOBS_UNAVAILABLE)?.take();
    match (record.view.state, result) {
        (JobState::Succeeded, Some(Ok(plan))) => Ok(plan),
        (_, Some(Err(error))) => Err(error),
        _ => Err("The Data Sync comparison could not be completed.".into()),
    }
}
