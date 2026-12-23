//! Durable JobRuntime adapter for the Native database-transfer window.
//!
//! The handler receives the already reviewed, freshly revalidated plan and the
//! live endpoint handles opened by this host. Only stable identities, plan
//! fingerprints, counters and commit evidence are written to the Job store.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use datazen::{
    execution::EffectOutcome,
    jobs::{
        job::{
            JobDefinition, JobDetails, JobRecoveryResult, JobRecoveryTarget, JobRecoveryVerdict,
            JobState, RecoveryFilter,
        },
        EndpointRef, EndpointRole, JobHandler, JobHost, RecoveryVerdict,
    },
    migration::data_transfer::{
        job::{derive_evidence, DataTransferHandler, TransferEndpoints, TransferFreezeBody},
        model::TransferMode,
    },
    shared::{
        context::OwnerRef,
        id::{IdempotencyKey, JobId, WorkerId},
    },
};
use datazen_ui_api::native_database_transfer::{
    TransferJobCommitBoundary, TransferJobDetails as UiJobDetails, TransferJobState,
    TransferProgress,
};
use sha2::{Digest, Sha256};

use super::plan::{Handles, Prepared, Sides};

const ENDPOINT_BUDGET_ERROR: &str = "Could not reserve the Data Transfer job endpoints.";
const JOB_ACCEPT_ERROR: &str = "Could not persist the Data Transfer job.";
const JOB_READ_ERROR: &str = "Could not read the persisted Data Transfer job.";
const JOB_CANCEL_ERROR: &str = "Could not persist Data Transfer cancellation.";
const JOB_RECOVERY_ERROR: &str = "Could not persist Data Transfer recovery details.";
const APPLY_KIND: &str = "dataTransferApply";
const HANDLER_VERSION: u64 = 1;
const PLAN_VERSION: u64 = 1;
const CHECKPOINT_VERSION: u64 = 1;

pub(super) async fn apply(
    jobs: &JobHost,
    sides: &Sides,
    handles: &Handles,
    prepared: Prepared,
    plan_id: &str,
    cancelled: &Arc<AtomicBool>,
) -> Result<(JobDetails, bool), String> {
    let ctx = crate::host_request_context();
    let target = prepared
        .job
        .database_target()
        .map_err(|_| "The transfer target is unavailable.")?;
    let (source_identity, target_identity) = sides.endpoint_identities()?;
    let source_objects = object_ids(
        &prepared.job.source.database,
        prepared.job.source.normalized_schema(),
        prepared
            .job
            .tables
            .iter()
            .map(|table| table.source_table.as_str()),
    );
    let target_objects = object_ids(
        &target.database,
        target.normalized_schema(),
        prepared
            .job
            .tables
            .iter()
            .map(|table| table.target_table.as_str()),
    );
    let endpoints = vec![
        EndpointRef {
            connection_id: source_identity.connection_id.clone(),
            service_key: source_identity.service_key,
            objects: source_objects.clone(),
            role: EndpointRole::SourceReader,
        },
        EndpointRef {
            connection_id: target_identity.connection_id.clone(),
            service_key: target_identity.service_key,
            objects: target_objects.clone(),
            role: EndpointRole::TargetWriter,
        },
    ];
    jobs.ensure_endpoint_services(&endpoints)
        .map_err(|_| ENDPOINT_BUDGET_ERROR)?;

    let mapping_bytes = serde_json::to_vec(&prepared.job.tables)
        .map_err(|_| "Could not fingerprint the reviewed table mappings.")?;
    let mapping_fingerprint = format!("sha256:{:x}", Sha256::digest(mapping_bytes));
    let plan_bytes = serde_json::to_vec(&prepared.job)
        .map_err(|_| "Could not fingerprint the reviewed transfer plan.")?;
    let plan_digest = format!("sha256:{:x}", Sha256::digest(plan_bytes));
    let stable_key_columns = prepared
        .job
        .tables
        .iter()
        .filter(|table| table.enabled)
        .map(|table| {
            prepared
                .inspected
                .iter()
                .find(|row| row.source_table == table.source_table)
                .map(|row| row.source_primary_keys.clone())
                .filter(|keys| !keys.is_empty())
                .or_else(|| {
                    prepared
                        .schemas
                        .get(&table.source_table)
                        .map(datazen_driver_api::TableSchema::effective_primary_keys)
                })
                .unwrap_or_default()
        })
        .collect::<Vec<_>>();
    let snapshot_proven = prepared
        .job
        .tables
        .iter()
        .filter(|table| table.enabled)
        .all(|table| {
            prepared
                .schemas
                .get(&table.source_table)
                .is_some_and(|schema| {
                    schema.table_options.supports_consistent_snapshot == Some(true)
                })
        });
    let all_keys_proven = stable_key_columns.iter().all(|keys| !keys.is_empty())
        && stable_key_columns.len()
            == prepared
                .job
                .tables
                .iter()
                .filter(|table| table.enabled)
                .count();
    let recovery_policy = if snapshot_proven
        && all_keys_proven
        && prepared.job.write_mode == datazen::migration::data_transfer::model::WriteMode::Insert
        && prepared.job.source.db_session_id != target.db_session_id
    {
        "resumeAfterVerify"
    } else {
        "forbidAutoResume"
    };
    let freeze = TransferFreezeBody {
        job: prepared.job.clone(),
        mapping_fingerprint,
        recovery_policy: recovery_policy.to_owned(),
        has_structure_ir: prepared.job.mode != TransferMode::Data,
        stable_key_columns,
        snapshot_proven,
    };
    let handler = Arc::new(DataTransferHandler::apply(
        freeze,
        prepared.inspected,
        prepared.schemas,
        prepared.target_schemas,
        TransferEndpoints::Database {
            source_driver: sides.source_driver_arc(),
            source_handle: handles.source.clone(),
            target_driver: sides.target_driver_arc(),
            target_handle: handles.target.clone(),
            source_type: sides.source_driver().driver_type(),
            target_type: sides.target_driver().driver_type(),
        },
        (prepared.job.mode != TransferMode::Data).then_some(prepared.preview.ddl),
    ));

    let recovery_targets = vec![
        JobRecoveryTarget {
            connection_id: source_identity.connection_id.as_str().to_owned(),
            object_ids: source_objects,
        },
        JobRecoveryTarget {
            connection_id: target_identity.connection_id.as_str().to_owned(),
            object_ids: target_objects,
        },
    ];
    let requested_job_id = JobId::new(format!("native-transfer-{}", uuid::Uuid::new_v4()));
    let payload = serde_json::json!({
        "planVersion": PLAN_VERSION,
        "handlerVersion": HANDLER_VERSION,
        "checkpointVersion": CHECKPOINT_VERSION,
        "consumedPlanId": plan_id,
        "planId": plan_id,
        "planDigest": plan_digest,
        "selectionRevision": 1,
        "targetBeforeFingerprint": format!("sha256:{}", prepared.fingerprint),
        "recoveryTargets": recovery_targets,
        "recoveryPolicy": handler.recovery_policy(),
    });
    let definition = JobDefinition {
        job_id: requested_job_id.clone(),
        organization_id: ctx.organization_id.clone(),
        owner: OwnerRef::ClientSession {
            client_instance_id: ctx.client_instance_id.clone(),
            purpose: APPLY_KIND.into(),
        },
        kind: APPLY_KIND.into(),
        payload,
        created_at: jobs.now(),
    };
    let idempotency_key = IdempotencyKey::new(format!("native-data-transfer-apply:{plan_id}"));
    let accepted = jobs
        .accept(&ctx, definition, &idempotency_key)
        .await
        .map_err(|_| JOB_ACCEPT_ERROR)?;
    let replayed = accepted.view.job_id != requested_job_id;
    let id = accepted.view.job_id;

    if replayed {
        let details = jobs.details(&ctx, id).await.map_err(|_| JOB_READ_ERROR)?;
        return Ok((details, true));
    }

    if cancelled.load(Ordering::Acquire) {
        jobs.cancel(&ctx, &id).await.map_err(|_| JOB_CANCEL_ERROR)?;
    } else {
        let worker = WorkerId::new("native-data-transfer");
        let run = jobs.dispatch(
            &ctx,
            &id,
            &worker,
            &endpoints,
            handler.clone() as Arc<dyn JobHandler>,
        );
        tokio::pin!(run);
        let mut cancellation_sent = false;
        loop {
            tokio::select! {
                result = &mut run => {
                    if let Err(error) = result {
                        mark_dispatch_failure(jobs, &ctx, &id, error).await;
                    }
                    break;
                }
                _ = wait_for_cancel(cancelled), if !cancellation_sent => {
                    cancellation_sent = true;
                    if jobs.cancel(&ctx, &id).await.is_err() {
                        tracing::warn!(job_id = id.as_str(), "Native Data Transfer cancel intent could not be persisted");
                    }
                }
            }
        }
    }

    let current = jobs
        .get(&ctx, id.clone())
        .await
        .map_err(|_| JOB_READ_ERROR)?;
    if current.view.state.is_terminal() {
        persist_recovery(
            jobs,
            &ctx,
            &id,
            &handler,
            &current.view.state,
            current
                .view
                .effect_outcome
                .unwrap_or(EffectOutcome::Unknown),
        )
        .await?;
    }
    let details = jobs.details(&ctx, id).await.map_err(|_| JOB_READ_ERROR)?;
    Ok((details, false))
}

pub(super) fn project(details: &JobDetails, replayed: bool) -> UiJobDetails {
    let job = &details.job;
    UiJobDetails {
        job_id: job.job_id.as_str().to_owned(),
        state: match job.state {
            JobState::Queued => TransferJobState::Queued,
            JobState::Running => TransferJobState::Running,
            JobState::Succeeded => TransferJobState::Succeeded,
            JobState::Failed => TransferJobState::Failed,
            JobState::Cancelled => TransferJobState::Cancelled,
        },
        effect_outcome: match job.effect_outcome.unwrap_or(EffectOutcome::Unknown) {
            EffectOutcome::Completed => "completed",
            EffectOutcome::PartiallyApplied => "partiallyApplied",
            EffectOutcome::RolledBack => "rolledBack",
            EffectOutcome::NotStarted => "notStarted",
            EffectOutcome::Unknown => "unknown",
        }
        .to_owned(),
        progress: TransferProgress {
            read: job.progress.read.0,
            converted: job.progress.converted.0,
            attempted: job.progress.attempted.0,
            committed: job.progress.committed.0,
            unknown: job.progress.unknown.0,
        },
        commit_boundaries: details
            .commit_boundaries
            .iter()
            .map(|boundary| TransferJobCommitBoundary {
                stage_id: boundary.stage_id.as_str().to_owned(),
                batch_id: boundary.batch_id.clone(),
                committed_at: boundary.committed_at.as_str().to_owned(),
                evidence: boundary.evidence.clone(),
                operation_id: boundary.operation_id.clone(),
            })
            .collect(),
        artifact_ids: job
            .artifact_ids
            .iter()
            .map(|artifact| artifact.as_str().to_owned())
            .collect(),
        cancel_requested: job.cancel_requested,
        replayed,
        error: job.error.clone(),
        recovery_verdict: details.recovery.as_ref().map(|recovery| {
            match recovery.verdict {
                JobRecoveryVerdict::NotExecuted => "notExecuted",
                JobRecoveryVerdict::PendingVerification => "pendingVerification",
                JobRecoveryVerdict::ResumeAfterVerify => "resumeAfterVerify",
                JobRecoveryVerdict::Reject => "reject",
                JobRecoveryVerdict::RequireManualReview => "requireManualReview",
            }
            .to_owned()
        }),
        recovery_reason: details
            .recovery
            .as_ref()
            .and_then(|recovery| recovery.reason_code.clone()),
        recovery_resume_through: details
            .recovery
            .as_ref()
            .and_then(|recovery| recovery.resume_through),
        plan_id: details.plan_id.clone(),
        plan_digest: details.plan_digest.clone(),
        selection_revision: details.selection_revision,
    }
}

async fn wait_for_cancel(cancelled: &AtomicBool) {
    while !cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn mark_dispatch_failure(
    jobs: &JobHost,
    ctx: &datazen::RequestContext,
    id: &JobId,
    error: datazen::PortError,
) {
    let Ok(current) = jobs.get(ctx, id.clone()).await else {
        tracing::warn!(job_id = id.as_str(), %error, "Could not read Native Data Transfer job after dispatch failure");
        return;
    };
    match current.view.state {
        JobState::Queued => {
            if jobs
                .repository()
                .mark_failed_unstarted(ctx, id, "dispatchNotStarted")
                .await
                .is_err()
            {
                tracing::warn!(
                    job_id = id.as_str(),
                    "Could not terminalize an unstarted Native Data Transfer job"
                );
            }
        }
        JobState::Running => {
            if jobs
                .mark_restart_candidates_for_verification(
                    ctx,
                    RecoveryFilter {
                        kinds: vec![APPLY_KIND.into()],
                        ..Default::default()
                    },
                )
                .await
                .is_err()
            {
                tracing::warn!(
                    job_id = id.as_str(),
                    "Could not mark Native Data Transfer job for verification"
                );
            }
        }
        JobState::Succeeded | JobState::Failed | JobState::Cancelled => {}
    }
}

async fn persist_recovery(
    jobs: &JobHost,
    ctx: &datazen::RequestContext,
    id: &JobId,
    handler: &DataTransferHandler,
    state: &JobState,
    effect: EffectOutcome,
) -> Result<(), String> {
    if *state == JobState::Succeeded
        && effect == EffectOutcome::Completed
        && handler.recovery_policy() != "resumeAfterVerify"
    {
        return Ok(());
    }
    let repository = jobs.repository();
    let progress = jobs
        .get(ctx, id.clone())
        .await
        .map_err(|_| JOB_READ_ERROR)?
        .view
        .progress;
    let boundaries = repository
        .committed_boundaries(ctx, id)
        .await
        .map_err(|_| JOB_READ_ERROR)?;
    if boundaries.is_empty()
        && progress.unknown.0 == 0
        && matches!(
            effect,
            EffectOutcome::NotStarted | EffectOutcome::RolledBack
        )
    {
        return repository
            .persist_recovery(
                ctx,
                id,
                JobRecoveryResult {
                    verdict: JobRecoveryVerdict::NotExecuted,
                    resume_through: None,
                    reason_code: Some("noCommittedWrites".into()),
                },
            )
            .await
            .map_err(|_| JOB_RECOVERY_ERROR.to_owned());
    }
    let Some(mut checkpoint) = repository
        .latest_checkpoint(ctx, id)
        .await
        .map_err(|_| JOB_READ_ERROR)?
    else {
        return repository
            .persist_recovery(
                ctx,
                id,
                JobRecoveryResult {
                    verdict: JobRecoveryVerdict::RequireManualReview,
                    resume_through: None,
                    reason_code: Some("missingCheckpoint".into()),
                },
            )
            .await
            .map_err(|_| JOB_RECOVERY_ERROR.to_owned());
    };
    let mut ordered = boundaries;
    ordered.sort_by(|left, right| left.committed_at.as_str().cmp(right.committed_at.as_str()));
    checkpoint.verification_evidence = derive_evidence(
        handler.recovery_policy(),
        handler.snapshot_proven(),
        progress.unknown.0,
        &ordered,
    );
    let recovery = match handler.verify_recovery(&checkpoint) {
        RecoveryVerdict::ResumeAfterVerify { resume_through } => JobRecoveryResult {
            verdict: JobRecoveryVerdict::ResumeAfterVerify,
            resume_through: u64::try_from(resume_through).ok(),
            reason_code: None,
        },
        RecoveryVerdict::Reject { .. } => JobRecoveryResult {
            verdict: JobRecoveryVerdict::Reject,
            resume_through: None,
            reason_code: Some("recoveryRejected".into()),
        },
        RecoveryVerdict::RequireManualReview { .. } => JobRecoveryResult {
            verdict: JobRecoveryVerdict::RequireManualReview,
            resume_through: None,
            reason_code: Some("recoveryRequiresManualReview".into()),
        },
    };
    repository
        .persist_recovery(ctx, id, recovery)
        .await
        .map_err(|_| JOB_RECOVERY_ERROR.to_owned())
}

fn object_ids<'a>(
    database: &str,
    schema: Option<&str>,
    names: impl Iterator<Item = &'a str>,
) -> Vec<String> {
    let mut objects = names
        .map(|name| {
            let mut digest = Sha256::new();
            for part in [database, schema.unwrap_or_default(), name] {
                digest.update((part.len() as u64).to_be_bytes());
                digest.update(part.as_bytes());
            }
            let digest = digest.finalize();
            format!("sha256:{digest:x}")
        })
        .collect::<Vec<_>>();
    objects.sort();
    objects.dedup();
    objects
}
