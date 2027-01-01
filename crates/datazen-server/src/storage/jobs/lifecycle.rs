//! Job stage progression, cancellation flags and terminal state transitions.
//! Every persistence mutation keeps its original transaction and CAS gate.

use datazen::execution::domain::EffectOutcome;
use datazen::jobs::domain::job::{JobClaim, JobProgress, JobRecord, JobState, StageRecord};
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{JobId, JobStateVersion};
use rusqlite::{params, OptionalExtension};

use super::{backend, lock, state_name, validate_code, ServerJobs};

impl ServerJobs {
    pub(super) fn sync_record_stage(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        stage: StageRecord,
    ) -> Result<(), PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;

        // 阶段 upsert（按 stage_id，主键冲突即更新——与内存实现的
        // `find + replace or push` 同口径）。
        let stage_execution_ids = serde_json::to_string(&stage.execution_ids)
            .map_err(|_| backend("stage execution ids serialization failed"))?;
        tx.execute(
            "INSERT INTO job_stages (
               organization_id, job_id, stage_id, kind, claimed_by,
               execution_ids_json, started_at, finished_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (organization_id, job_id, stage_id) DO UPDATE SET
               kind = excluded.kind,
               claimed_by = excluded.claimed_by,
               execution_ids_json = excluded.execution_ids_json,
               started_at = excluded.started_at,
               finished_at = excluded.finished_at",
            params![
                organization_id,
                claim.job_id.as_str(),
                stage.stage_id.as_str(),
                stage.kind,
                stage
                    .claimed_by
                    .as_ref()
                    .map(|worker| worker.as_str().to_string()),
                stage_execution_ids,
                stage.started_at.as_ref().map(|ts| ts.as_str().to_string()),
                stage.finished_at.as_ref().map(|ts| ts.as_str().to_string()),
            ],
        )
        .map_err(backend)?;

        // 视图合并：execution_ids 取并集（与内存实现同口径），stage 置为当前阶段。
        let record = Self::sync_get_db_row(&tx, &organization_id, claim.job_id.as_str())?
            .ok_or_else(|| PortError::NotFound(claim.job_id.as_str().to_string()))?
            .record;
        let mut execution_ids = record.view.execution_ids.clone();
        for execution_id in &stage.execution_ids {
            if !execution_ids.contains(execution_id) {
                execution_ids.push(execution_id.clone());
            }
        }
        let execution_ids_json = serde_json::to_string(&execution_ids)
            .map_err(|_| backend("execution ids serialization failed"))?;
        tx.execute(
            "UPDATE jobs SET stage = ?3, execution_ids_json = ?4, updated_at = ?5
             WHERE organization_id = ?1 AND job_id = ?2",
            params![
                organization_id,
                claim.job_id.as_str(),
                stage.stage_id.as_str(),
                execution_ids_json,
                now.as_str(),
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_compare_and_set_state(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        expected: JobStateVersion,
        next: JobState,
    ) -> Result<JobRecord, PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let row = Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;

        if row.record.state_version.get() != expected.get() {
            return Err(PortError::CasConflict {
                entity: "job",
                id: claim.job_id.as_str().to_string(),
            });
        }
        let next_version = row
            .record
            .state_version
            .get()
            .checked_add(1)
            .ok_or_else(|| backend("state version exhausted"))?;
        // 终态清空 claim（成对置 NULL 的 SQLite 等价物，§3.6 ck_jobs_claim）。
        let (worker, stage_id, claimed_at, expires, generation) = if next.is_terminal() {
            (None, None, None, None, 0i64)
        } else {
            (
                row.core.worker_id,
                row.core.claim_stage_id,
                row.core.claimed_at,
                row.core.claim_expires_at,
                row.core.claim_generation,
            )
        };
        tx.execute(
            "UPDATE jobs SET state = ?3, state_version = ?4, updated_at = ?5,
                    worker_id = ?6, claim_stage_id = ?7, claimed_at = ?8,
                    claim_expires_at = ?9, claim_generation = ?10
             WHERE organization_id = ?1 AND job_id = ?2 AND state_version = ?11",
            params![
                organization_id,
                claim.job_id.as_str(),
                state_name(next),
                next_version as i64,
                now.as_str(),
                worker,
                stage_id,
                claimed_at,
                expires,
                generation,
                row.record.state_version.get() as i64,
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;

        Self::sync_get(&conn, &organization_id, claim.job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(claim.job_id.as_str().to_string()))
    }

    pub(super) fn sync_cancel_poll(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<datazen::jobs::engine::memory_repository::CancelPollSnapshot, PortError> {
        let conn = lock(&self.store)?;
        let row = conn
            .query_row(
                "SELECT state, cancel_requested FROM jobs \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![ctx.organization_id.as_str(), job_id.as_str()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        Ok(
            datazen::jobs::engine::memory_repository::CancelPollSnapshot {
                cancel_requested: row.1 != 0,
                terminal: matches!(row.0.as_str(), "succeeded" | "failed" | "cancelled"),
            },
        )
    }

    pub(super) fn sync_request_cancel(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<JobRecord, PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let changed = tx
            .execute(
                "UPDATE jobs SET cancel_requested = 1, updated_at = ?1 \
                 WHERE organization_id = ?2 AND job_id = ?3 AND state IN ('queued','running')",
                params![now.as_str(), organization_id, job_id.as_str()],
            )
            .map_err(backend)?;
        if changed == 0 {
            let exists = tx
                .query_row(
                    "SELECT 1 FROM jobs WHERE organization_id = ?1 AND job_id = ?2",
                    params![organization_id, job_id.as_str()],
                    |_| Ok(()),
                )
                .optional()
                .map_err(backend)?;
            if exists.is_none() {
                return Err(PortError::NotFound(job_id.as_str().into()));
            }
            return Err(PortError::CasConflict {
                entity: "job",
                id: job_id.as_str().into(),
            });
        }
        let record = Self::sync_get(&tx, &organization_id, job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        tx.commit().map_err(backend)?;
        Ok(record)
    }

    pub(super) fn sync_confirm_cancelled(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        outcome: EffectOutcome,
    ) -> Result<JobRecord, PortError> {
        let now = self.clock.now();
        let outcome_text = enum_text(&outcome)?;
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let changed = tx
            .execute(
                "UPDATE jobs SET state = 'cancelled', effect_outcome = ?1, \
                 state_version = state_version + 1, updated_at = ?2, \
                 worker_id = NULL, claim_stage_id = NULL, claim_expires_at = NULL, claimed_at = NULL \
                 WHERE organization_id = ?3 AND job_id = ?4 AND state = 'queued' \
                 AND cancel_requested = 1 AND worker_id IS NULL",
                params![outcome_text, now.as_str(), organization_id, job_id.as_str()],
            )
            .map_err(backend)?;
        if changed != 1 {
            return Err(not_found_or_conflict(&tx, &organization_id, job_id)?);
        }
        let record = Self::sync_get(&tx, &organization_id, job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        tx.commit().map_err(backend)?;
        Ok(record)
    }

    pub(super) fn sync_mark_failed_unstarted(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        reason_code: &str,
    ) -> Result<JobRecord, PortError> {
        validate_code(reason_code)?;
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let changed = tx
            .execute(
                "UPDATE jobs SET state = 'failed', effect_outcome = 'notStarted', error = ?1, \
                 pending_verification_reason = NULL, state_version = state_version + 1, \
                 updated_at = ?2 \
                 WHERE organization_id = ?3 AND job_id = ?4 AND state = 'queued' \
                 AND worker_id IS NULL",
                params![reason_code, now.as_str(), organization_id, job_id.as_str()],
            )
            .map_err(backend)?;
        if changed != 1 {
            return Err(not_found_or_conflict(&tx, &organization_id, job_id)?);
        }
        let recovery = datazen::jobs::domain::job::JobRecoveryResult {
            verdict: datazen::jobs::domain::job::JobRecoveryVerdict::NotExecuted,
            resume_through: None,
            reason_code: Some(reason_code.to_owned()),
        };
        tx.execute(
            "INSERT INTO job_result_details (organization_id, job_id, recovery_json) \
             VALUES (?1, ?2, ?3) \
             ON CONFLICT (organization_id, job_id) DO UPDATE SET recovery_json = excluded.recovery_json",
            params![
                organization_id,
                job_id.as_str(),
                serde_json::to_string(&recovery).map_err(|_| backend("recovery encode failed"))?
            ],
        )
        .map_err(backend)?;
        let record = Self::sync_get(&tx, &organization_id, job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        tx.commit().map_err(backend)?;
        Ok(record)
    }

    pub(super) fn sync_mark_pending_verification(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        reason_code: &str,
    ) -> Result<JobRecord, PortError> {
        validate_code(reason_code)?;
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let old_state = tx
            .query_row(
                "SELECT state, worker_id, effect_outcome FROM jobs \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        let was_terminal = matches!(old_state.0.as_str(), "succeeded" | "failed" | "cancelled");
        let outcome = if was_terminal {
            old_state.2.unwrap_or_else(|| "unknown".into())
        } else if old_state.1.is_some() || old_state.0 == "running" {
            "unknown".into()
        } else {
            "notStarted".into()
        };
        let state = if was_terminal {
            old_state.0
        } else {
            "failed".into()
        };
        let version_bump: i64 = if was_terminal { 0 } else { 1 };
        tx.execute(
            "UPDATE jobs SET state = ?1, effect_outcome = ?2, error = ?3, \
             pending_verification_reason = ?3, state_version = state_version + ?4, \
             updated_at = ?5, worker_id = NULL, claim_stage_id = NULL, \
             claim_expires_at = NULL, claimed_at = NULL \
             WHERE organization_id = ?6 AND job_id = ?7",
            params![
                state,
                outcome,
                reason_code,
                version_bump,
                now.as_str(),
                organization_id,
                job_id.as_str()
            ],
        )
        .map_err(backend)?;
        let recovery = datazen::jobs::domain::job::JobRecoveryResult {
            verdict: datazen::jobs::domain::job::JobRecoveryVerdict::PendingVerification,
            resume_through: None,
            reason_code: Some(reason_code.to_string()),
        };
        tx.execute(
            "INSERT INTO job_result_details (organization_id, job_id, recovery_json) \
             VALUES (?1, ?2, ?3) \
             ON CONFLICT (organization_id, job_id) DO UPDATE SET recovery_json = excluded.recovery_json",
            params![
                organization_id,
                job_id.as_str(),
                serde_json::to_string(&recovery).map_err(|_| backend("recovery encode failed"))?
            ],
        )
        .map_err(backend)?;
        let record = Self::sync_get(&tx, &organization_id, job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        tx.commit().map_err(backend)?;
        Ok(record)
    }

    pub(super) fn sync_record_progress(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        progress: JobProgress,
    ) -> Result<(), PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let progress_json =
            serde_json::to_string(&progress).map_err(|_| backend("progress encode failed"))?;
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;
        tx.execute(
            "UPDATE jobs SET progress_json = ?1, updated_at = ?2 \
             WHERE organization_id = ?3 AND job_id = ?4",
            params![
                progress_json,
                now.as_str(),
                organization_id,
                claim.job_id.as_str()
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_finish(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        expected: JobStateVersion,
        state: JobState,
        outcome: EffectOutcome,
        progress: JobProgress,
        error_code: Option<String>,
        pending_reason: Option<String>,
    ) -> Result<JobRecord, PortError> {
        if !state.is_terminal() {
            return Err(PortError::BackendUnavailable(
                "job finish requires terminal state".into(),
            ));
        }
        if let Some(code) = error_code.as_deref() {
            validate_code(code)?;
        }
        if let Some(code) = pending_reason.as_deref() {
            validate_code(code)?;
        }
        let now = self.clock.now();
        let state_text = state_name(state);
        let outcome_text = enum_text(&outcome)?;
        let progress_json =
            serde_json::to_string(&progress).map_err(|_| backend("progress encode failed"))?;
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;
        let expected_version = i64::try_from(expected.get())
            .map_err(|_| PortError::BackendUnavailable("job version overflow".into()))?;
        let changed = tx
            .execute(
                "UPDATE jobs SET state = ?1, effect_outcome = ?2, progress_json = ?3, error = ?4, \
                 pending_verification_reason = ?5, state_version = state_version + 1, \
                 updated_at = ?6, worker_id = NULL, claim_stage_id = NULL, \
                 claim_expires_at = NULL, claimed_at = NULL \
                 WHERE organization_id = ?7 AND job_id = ?8 AND state_version = ?9",
                params![
                    state_text,
                    outcome_text,
                    progress_json,
                    error_code,
                    pending_reason,
                    now.as_str(),
                    organization_id,
                    claim.job_id.as_str(),
                    expected_version
                ],
            )
            .map_err(backend)?;
        if changed != 1 {
            return Err(PortError::CasConflict {
                entity: "job",
                id: claim.job_id.as_str().into(),
            });
        }
        if let Some(reason_code) = pending_reason.as_deref() {
            let recovery = datazen::jobs::domain::job::JobRecoveryResult {
                verdict: datazen::jobs::domain::job::JobRecoveryVerdict::PendingVerification,
                resume_through: None,
                reason_code: Some(reason_code.to_owned()),
            };
            tx.execute(
                "INSERT INTO job_result_details (organization_id, job_id, recovery_json) \
                 VALUES (?1, ?2, ?3) \
                 ON CONFLICT (organization_id, job_id) DO UPDATE SET recovery_json = excluded.recovery_json",
                params![
                    organization_id,
                    claim.job_id.as_str(),
                    serde_json::to_string(&recovery)
                        .map_err(|_| backend("recovery encode failed"))?
                ],
            )
            .map_err(backend)?;
        }
        let record = Self::sync_get(&tx, &organization_id, claim.job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(claim.job_id.as_str().into()))?;
        tx.commit().map_err(backend)?;
        Ok(record)
    }
}

/// 枚举 → 列文本（EffectOutcome 等 camelCase 单元枚举的 serde 字面量）。
fn enum_text<T: serde::Serialize>(value: &T) -> Result<String, PortError> {
    serde_json::to_value(value)
        .map_err(|_| PortError::BackendUnavailable("job enum encoding failed".into()))?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| PortError::BackendUnavailable("job enum has invalid shape".into()))
}

fn not_found_or_conflict(
    conn: &rusqlite::Connection,
    organization_id: &str,
    job_id: &JobId,
) -> Result<PortError, PortError> {
    let exists = conn
        .query_row(
            "SELECT 1 FROM jobs WHERE organization_id = ?1 AND job_id = ?2",
            params![organization_id, job_id.as_str()],
            |_| Ok(()),
        )
        .optional()
        .map_err(backend)?;
    Ok(if exists.is_some() {
        PortError::CasConflict {
            entity: "job",
            id: job_id.as_str().into(),
        }
    } else {
        PortError::NotFound(job_id.as_str().into())
    })
}
