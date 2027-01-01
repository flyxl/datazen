//! Durable job recovery and checkpoint persistence. Recovery scans only
//! identify candidates; verified boundaries and CAS are recorded atomically.
//!
//! The repository owns SQL and transaction mechanics, never execution/replay.

use rusqlite::{params, OptionalExtension};

use datazen::jobs::domain::job::{Checkpoint, CommitBoundary, JobClaim, JobRecord, RecoveryFilter};
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{JobId, JobStateVersion};

use super::{
    backend, db_row_from_row, lock, validate_code, ServerJobs, CLAIM_COLUMNS, JOB_COLUMNS,
};

impl ServerJobs {
    pub(super) fn sync_record_commit_boundary(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        boundary: CommitBoundary,
    ) -> Result<(), PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;

        // 边界的 durable 投影：落库后不再只由 checkpoint 兜底（§3.6）。
        let boundary_json = serde_json::to_string(&boundary)
            .map_err(|_| backend("boundary serialization failed"))?;
        let next_index: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(boundary_index) + 1, 0) FROM job_commit_boundaries
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, claim.job_id.as_str()],
                |row| row.get(0),
            )
            .map_err(backend)?;
        tx.execute(
            "INSERT INTO job_commit_boundaries (
               organization_id, job_id, boundary_index, boundary_json
             ) VALUES (?1, ?2, ?3, ?4)",
            params![
                organization_id,
                claim.job_id.as_str(),
                next_index,
                boundary_json,
            ],
        )
        .map_err(backend)?;
        tx.execute(
            "UPDATE jobs SET updated_at = ?3
             WHERE organization_id = ?1 AND job_id = ?2",
            params![organization_id, claim.job_id.as_str(), now.as_str()],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_save_checkpoint(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        cp: Checkpoint,
    ) -> Result<(), PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;

        let committed_json = serde_json::to_string(&cp.committed)
            .map_err(|_| backend("committed serialization failed"))?;
        let evidence_json = serde_json::to_string(&cp.verification_evidence)
            .map_err(|_| backend("evidence serialization failed"))?;
        let inserted = tx
            .execute(
                "INSERT INTO job_checkpoints (
                   organization_id, job_id, checkpoint_version,
                   stable_target_fingerprint, committed_json,
                   verification_evidence_json, recovery_policy, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (organization_id, job_id, checkpoint_version) DO NOTHING",
                params![
                    organization_id,
                    cp.job_id.as_str(),
                    cp.state_version.get() as i64,
                    cp.stable_target_fingerprint,
                    committed_json,
                    evidence_json,
                    cp.recovery_policy,
                    now.as_str(),
                ],
            )
            .map_err(backend)?;
        if inserted == 0 {
            return Err(PortError::CasConflict {
                entity: "job_checkpoint",
                id: cp.job_id.as_str().to_string(),
            });
        }
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_list_recoverable(
        &self,
        ctx: &RequestContext,
        filter: RecoveryFilter,
    ) -> Result<Vec<JobRecord>, PortError> {
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        // 恢复扫描按 ctx 的组织限定；只产出待核验候选（queued/running/cancelled
        // 或带 pending_verification_reason），绝不重放副作用阶段。与内存实现
        // 同口径：kinds 空表示不过滤；older_than 两腿一致暂未消费。
        let mut sql = format!(
            "SELECT {JOB_COLUMNS}, {CLAIM_COLUMNS} FROM jobs
             WHERE organization_id = ?1
               AND (state IN ('queued', 'running', 'cancelled')
                    OR pending_verification_reason IS NOT NULL)"
        );
        let mut bind: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(organization_id.clone())];
        if !filter.kinds.is_empty() {
            let placeholders = (0..filter.kinds.len())
                .map(|index| format!("?{}", bind.len() + 1 + index))
                .collect::<Vec<_>>()
                .join(", ");
            sql.push_str(&format!(" AND kind IN ({placeholders})"));
            for kind in &filter.kinds {
                bind.push(Box::new(kind.clone()));
            }
        }
        sql.push_str(" ORDER BY created_at, job_id");

        let mut stmt = conn.prepare(&sql).map_err(backend)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind.iter()), db_row_from_row)
            .map_err(backend)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(backend)?;
        let mut out = Vec::with_capacity(rows.len());
        for mut row in rows {
            row.record.stages = row.core.stages(&conn)?;
            out.push(row.record);
        }
        Ok(out)
    }

    pub(super) fn sync_persist_recovery(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        recovery: datazen::jobs::domain::job::JobRecoveryResult,
    ) -> Result<(), PortError> {
        if let Some(code) = recovery.reason_code.as_deref() {
            validate_code(code)?;
        }
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let recovery_json =
            serde_json::to_string(&recovery).map_err(|_| backend("recovery encode failed"))?;
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let boundaries: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM job_commit_boundaries \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| row.get(0),
            )
            .map_err(backend)?;
        if recovery
            .resume_through
            .is_some_and(|index| i64::try_from(index).unwrap_or(i64::MAX) > boundaries)
        {
            return Err(PortError::BackendUnavailable(
                "recovery boundary index is invalid".into(),
            ));
        }
        let changed = tx
            .execute(
                "INSERT INTO job_result_details (organization_id, job_id, recovery_json) \
                 SELECT organization_id, job_id, ?1 FROM jobs \
                 WHERE organization_id = ?2 AND job_id = ?3 \
                 ON CONFLICT (organization_id, job_id) DO UPDATE SET recovery_json = excluded.recovery_json",
                params![recovery_json, organization_id, job_id.as_str()],
            )
            .map_err(backend)?;
        if changed != 1 {
            return Err(PortError::NotFound(job_id.as_str().into()));
        }
        tx.execute(
            "UPDATE jobs SET pending_verification_reason = \
             CASE WHEN ?1 IN ('pendingVerification','reject','requireManualReview') \
             THEN ?2 ELSE pending_verification_reason END, \
             updated_at = ?3 WHERE organization_id = ?4 AND job_id = ?5",
            params![
                verdict_text(recovery.verdict),
                recovery.reason_code,
                now.as_str(),
                organization_id,
                job_id.as_str()
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_persist_recovery_verification(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        expected: JobStateVersion,
        verification: datazen::jobs::domain::job::JobRecoveryVerification,
    ) -> Result<(), PortError> {
        let verification_valid = verification.domain_results.len() <= 64
            && verification.confirmed_boundaries.len() <= 4096
            && verification
                .result
                .reason_code
                .as_deref()
                .is_some_and(|code| datazen::jobs::runtime_repository::safe_result_marker(code));
        if !verification_valid {
            return Err(PortError::BackendUnavailable(
                "recovery verification is outside the safe format".into(),
            ));
        }
        for boundary in &verification.confirmed_boundaries {
            if verification.result.verdict
                != datazen::jobs::domain::job::JobRecoveryVerdict::ResumeAfterVerify
            {
                return Err(PortError::BackendUnavailable(
                    "recovery verification is outside the safe format".into(),
                ));
            }
            validate_boundary(boundary)?;
        }
        for result in &verification.domain_results {
            datazen::jobs::runtime_repository::validate_job_domain_result(result)?;
        }
        let recovery_json = serde_json::to_string(&verification.result)
            .map_err(|_| backend("recovery encode failed"))?;
        let mut result_rows = Vec::new();
        for result in &verification.domain_results {
            let json = serde_json::to_string(result)
                .map_err(|_| backend("domain result encode failed"))?;
            if json.len() > 512 * 1024 {
                return Err(PortError::QuotaExceeded(
                    "job result exceeds the local size limit".into(),
                ));
            }
            result_rows.push((result.stage_id.as_str().to_string(), json));
        }
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let current = tx
            .query_row(
                "SELECT state, pending_verification_reason, state_version FROM jobs \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        let persisted_recovery: Option<String> = tx
            .query_row(
                "SELECT recovery_json FROM job_result_details \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(backend)?
            .flatten();
        let pending_verdict = persisted_recovery
            .as_deref()
            .and_then(|value| {
                serde_json::from_str::<datazen::jobs::domain::job::JobRecoveryResult>(value).ok()
            })
            .is_some_and(|result| {
                result.verdict
                    == datazen::jobs::domain::job::JobRecoveryVerdict::PendingVerification
            });
        if current.0 != "failed"
            || current.1.is_none()
            || current.2 != i64::try_from(expected.get()).unwrap_or(i64::MAX)
            || !pending_verdict
        {
            return Err(PortError::CasConflict {
                entity: "job_recovery",
                id: job_id.as_str().into(),
            });
        }
        let existing_boundaries: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM job_commit_boundaries \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| row.get(0),
            )
            .map_err(backend)?;
        let boundary_total = existing_boundaries.saturating_add(
            i64::try_from(verification.confirmed_boundaries.len()).unwrap_or(i64::MAX),
        );
        if verification
            .result
            .resume_through
            .is_some_and(|index| i64::try_from(index).unwrap_or(i64::MAX) > boundary_total)
        {
            return Err(PortError::BackendUnavailable(
                "recovery boundary index is invalid".into(),
            ));
        }
        let mut sequence: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(boundary_index), 0) FROM job_commit_boundaries \
                 WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| row.get(0),
            )
            .map_err(backend)?;
        for boundary in &verification.confirmed_boundaries {
            sequence = sequence.checked_add(1).ok_or_else(|| {
                PortError::BackendUnavailable("commit boundary sequence overflow".into())
            })?;
            let boundary_json =
                serde_json::to_string(boundary).map_err(|_| backend("boundary encode failed"))?;
            tx.execute(
                "INSERT INTO job_commit_boundaries \
                 (organization_id, job_id, boundary_index, boundary_json) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![organization_id, job_id.as_str(), sequence, boundary_json],
            )
            .map_err(backend)?;
        }
        for (stage_id, serialized) in &result_rows {
            tx.execute(
                "INSERT INTO job_domain_results (organization_id, job_id, stage_id, result_json) \
                 VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (organization_id, job_id, stage_id) DO UPDATE SET result_json = excluded.result_json",
                params![organization_id, job_id.as_str(), stage_id, serialized],
            )
            .map_err(backend)?;
        }
        tx.execute(
            "INSERT INTO job_result_details (organization_id, job_id, recovery_json) \
             VALUES (?1, ?2, ?3) \
             ON CONFLICT (organization_id, job_id) DO UPDATE SET recovery_json = excluded.recovery_json",
            params![organization_id, job_id.as_str(), recovery_json],
        )
        .map_err(backend)?;
        let is_resumable = verification.result.verdict
            == datazen::jobs::domain::job::JobRecoveryVerdict::ResumeAfterVerify;
        let pending_reason = if is_resumable {
            None
        } else {
            Some(
                verification
                    .result
                    .reason_code
                    .as_deref()
                    .unwrap_or("recoveryNeedsReview"),
            )
        };
        let changed = tx
            .execute(
                "UPDATE jobs SET pending_verification_reason = ?1, error = ?1, \
                 state_version = state_version + 1, updated_at = ?2 \
                 WHERE organization_id = ?3 AND job_id = ?4 AND state_version = ?5",
                params![
                    pending_reason,
                    now.as_str(),
                    organization_id,
                    job_id.as_str(),
                    current.2
                ],
            )
            .map_err(backend)?;
        if changed != 1 {
            return Err(PortError::CasConflict {
                entity: "job_recovery",
                id: job_id.as_str().into(),
            });
        }
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_committed_boundaries(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<Vec<CommitBoundary>, PortError> {
        let conn = lock(&self.store)?;
        let now = self.clock.now();
        Self::sync_get(
            &conn,
            ctx.organization_id.as_str(),
            job_id.as_str(),
            now.as_str(),
        )?
        .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        read_boundaries(&conn, ctx.organization_id.as_str(), job_id)
    }

    pub(super) fn sync_latest_checkpoint(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<Option<Checkpoint>, PortError> {
        let conn = lock(&self.store)?;
        let now = self.clock.now();
        Self::sync_get(
            &conn,
            ctx.organization_id.as_str(),
            job_id.as_str(),
            now.as_str(),
        )?
        .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        let row = conn
            .query_row(
                "SELECT checkpoint_version, stable_target_fingerprint, committed_json, \
                 verification_evidence_json, recovery_policy FROM job_checkpoints \
                 WHERE organization_id = ?1 AND job_id = ?2 \
                 ORDER BY checkpoint_version DESC LIMIT 1",
                params![ctx.organization_id.as_str(), job_id.as_str()],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(backend)?;
        let Some((version, fingerprint, committed_json, evidence_json, policy)) = row else {
            return Ok(None);
        };
        Ok(Some(Checkpoint {
            job_id: job_id.clone(),
            state_version: JobStateVersion::new(
                u64::try_from(version).map_err(|_| backend("checkpoint version invalid"))?,
            ),
            stable_target_fingerprint: fingerprint,
            committed: serde_json::from_str(&committed_json)
                .map_err(|_| backend("checkpoint committed decode failed"))?,
            verification_evidence: serde_json::from_str(&evidence_json)
                .map_err(|_| backend("checkpoint evidence decode failed"))?,
            recovery_policy: policy,
        }))
    }
}

/// 桌面 writes.rs `safe_marker` 的同款副本（提交边界/证据词汇的校验）。
fn safe_marker(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 2048
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-/#=".contains(&byte))
}

fn verdict_text(verdict: datazen::jobs::domain::job::JobRecoveryVerdict) -> &'static str {
    match verdict {
        datazen::jobs::domain::job::JobRecoveryVerdict::NotExecuted => "notExecuted",
        datazen::jobs::domain::job::JobRecoveryVerdict::PendingVerification => {
            "pendingVerification"
        }
        datazen::jobs::domain::job::JobRecoveryVerdict::ResumeAfterVerify => "resumeAfterVerify",
        datazen::jobs::domain::job::JobRecoveryVerdict::Reject => "reject",
        datazen::jobs::domain::job::JobRecoveryVerdict::RequireManualReview => {
            "requireManualReview"
        }
    }
}

fn validate_boundary(boundary: &CommitBoundary) -> Result<(), PortError> {
    if !safe_marker(boundary.stage_id.as_str())
        || !safe_marker(&boundary.stable_target_fingerprint)
        || boundary
            .operation_id
            .as_deref()
            .is_some_and(|id| !safe_marker(id))
        || boundary
            .batch_id
            .as_deref()
            .is_some_and(|id| !safe_marker(id))
        || boundary
            .payload_digest
            .as_deref()
            .is_some_and(|id| !safe_marker(id))
        || boundary.evidence.iter().any(|item| !safe_marker(item))
    {
        return Err(PortError::BackendUnavailable(
            "commit boundary is outside the safe format".into(),
        ));
    }
    Ok(())
}

pub(super) fn read_boundaries(
    conn: &rusqlite::Connection,
    organization_id: &str,
    job_id: &JobId,
) -> Result<Vec<CommitBoundary>, PortError> {
    let mut stmt = conn
        .prepare(
            "SELECT boundary_json FROM job_commit_boundaries \
             WHERE organization_id = ?1 AND job_id = ?2 ORDER BY boundary_index",
        )
        .map_err(backend)?;
    let rows = stmt
        .query_map(params![organization_id, job_id.as_str()], |row| {
            row.get::<_, String>(0)
        })
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)?;
    rows.into_iter()
        .map(|json| serde_json::from_str(&json).map_err(|_| backend("boundary decode failed")))
        .collect()
}
