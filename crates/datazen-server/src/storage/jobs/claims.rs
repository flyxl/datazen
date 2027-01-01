//! Exclusive worker claims and generation/expiry fencing. No execution or
//! cancellation orchestration lives in the persistence adapter.

use datazen::jobs::domain::job::{JobClaim, JobState};
use datazen::jobs::domain::time::after_seconds;
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{Counter, JobId, StageId, WorkerId};
use rusqlite::{params, OptionalExtension};

use super::{
    backend, db_row_from_row, lock, JobDbRow, JobRowCore, ServerJobs, CLAIM_COLUMNS, JOB_COLUMNS,
};

impl ServerJobs {
    /// claim fencing：行存在 + 行上组织与 ctx 一致 + generation/worker 匹配 +
    /// 租约未过期。越组织的行按 `StaleClaim` 拒绝（写入路径兜底，端口契约）。
    /// 返回整行读取面（CAS / 阶段登记复用 claim 列）。
    pub(super) fn sync_check_claim(
        conn: &rusqlite::Connection,
        ctx: &RequestContext,
        claim: &JobClaim,
        now: &str,
    ) -> Result<JobDbRow, PortError> {
        // 行读取不带组织谓词：先区分「行不存在」与「行存在但别组织」。
        let row = conn
            .query_row(
                &format!("SELECT {JOB_COLUMNS}, {CLAIM_COLUMNS} FROM jobs WHERE job_id = ?1"),
                params![claim.job_id.as_str()],
                db_row_from_row,
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| PortError::NotFound(claim.job_id.as_str().to_string()))?;
        if row.core.organization_id != ctx.organization_id.as_str() {
            return Err(PortError::StaleClaim);
        }
        let current_worker = row.core.worker_id.as_deref().ok_or(PortError::StaleClaim)?;
        if current_worker != claim.worker_id.as_str()
            || row.core.claim_generation != claim.claim_generation.get() as i64
        {
            return Err(PortError::StaleClaim);
        }
        let current_expires = row
            .core
            .claim_expires_at
            .as_deref()
            .ok_or(PortError::StaleClaim)?;
        if now > current_expires {
            return Err(PortError::StaleClaim);
        }
        Ok(row)
    }

    pub(super) fn sync_claim(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        worker: &WorkerId,
    ) -> Result<JobClaim, PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        let row = Self::sync_get_db_row(&tx, &organization_id, job_id.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().to_string()))?;

        if row.record.view.state.is_terminal() {
            return Err(PortError::CasConflict {
                entity: "job",
                id: job_id.as_str().to_string(),
            });
        }
        // running 且租约未到期 → 别的 worker 在岗，拒绝抢占；Queued 或租约
        // 已过期允许接管（与内存实现同口径）。
        if row.record.view.state == JobState::Running {
            let current_expires = row
                .core
                .claim_expires_at
                .as_deref()
                .ok_or(PortError::StaleClaim)?;
            if now.as_str() <= current_expires {
                return Err(PortError::StaleClaim);
            }
        }
        let generation = row.core.claim_generation + 1;
        let expires_at = after_seconds(&now, self.claim_ttl_secs).map_err(PortError::from)?;

        // claim 的 stage_id：首阶段（按插入序）；尚无阶段时用占位 `*`
        // （与内存实现 `stages.first().unwrap_or("*")` 同口径）。
        let claim_stage_id: Option<String> = tx
            .query_row(
                "SELECT stage_id FROM job_stages
                 WHERE organization_id = ?1 AND job_id = ?2 ORDER BY rowid LIMIT 1",
                params![organization_id, job_id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(backend)?;
        let claim_stage_id = claim_stage_id.unwrap_or_else(|| "*".to_string());

        tx.execute(
            "UPDATE jobs SET state = 'running', state_version = state_version + 1,
                    updated_at = ?3, worker_id = ?4, claim_stage_id = ?5,
                    claimed_at = ?6, claim_expires_at = ?7, claim_generation = ?8
             WHERE organization_id = ?1 AND job_id = ?2",
            params![
                organization_id,
                job_id.as_str(),
                now.as_str(),
                worker.as_str(),
                claim_stage_id,
                now.as_str(),
                expires_at.as_str(),
                generation,
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;

        Ok(JobClaim {
            job_id: job_id.clone(),
            stage_id: StageId::new(&claim_stage_id),
            worker_id: worker.clone(),
            claimed_at: now.clone(),
            claim_generation: Counter::new(generation as u64),
            expires_at,
        })
    }

    pub(super) fn sync_renew(&self, claim: &JobClaim) -> Result<JobClaim, PortError> {
        let now = self.clock.now();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        // 续约只凭 claim 自身判定，不做组织比对（端口契约）。
        // 拒绝理由：行不存在、行上没有 claim、worker 不符、generation 不符、
        // 租约过期——与内存实现逐条一致。
        let row = conn
            .query_row(
                &format!("SELECT {CLAIM_COLUMNS} FROM jobs WHERE job_id = ?1"),
                params![claim.job_id.as_str()],
                |row| {
                    Ok(JobRowCore {
                        organization_id: String::new(),
                        job_id: String::new(),
                        worker_id: row.get(0)?,
                        claim_stage_id: row.get(1)?,
                        claimed_at: row.get(2)?,
                        claim_expires_at: row.get(3)?,
                        claim_generation: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| PortError::NotFound(claim.job_id.as_str().to_string()))?;
        let current_worker = row.worker_id.as_deref().ok_or(PortError::StaleClaim)?;
        if current_worker != claim.worker_id.as_str()
            || row.claim_generation != claim.claim_generation.get() as i64
        {
            return Err(PortError::StaleClaim);
        }
        let current_expires = row
            .claim_expires_at
            .as_deref()
            .ok_or(PortError::StaleClaim)?;
        if now.as_str() > current_expires {
            return Err(PortError::StaleClaim);
        }
        let expires_at = after_seconds(&now, self.claim_ttl_secs).map_err(PortError::from)?;
        tx.execute(
            "UPDATE jobs SET claimed_at = ?3, claim_expires_at = ?4
             WHERE job_id = ?1 AND worker_id = ?2 AND claim_generation = ?5",
            params![
                claim.job_id.as_str(),
                claim.worker_id.as_str(),
                now.as_str(),
                expires_at.as_str(),
                claim.claim_generation.get() as i64,
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(JobClaim {
            job_id: claim.job_id.clone(),
            stage_id: claim.stage_id.clone(),
            worker_id: claim.worker_id.clone(),
            claimed_at: now,
            claim_generation: claim.claim_generation.clone(),
            expires_at,
        })
    }

    pub(super) fn sync_validate_stage_owner(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        stage: &StageId,
    ) -> Result<(), PortError> {
        let now = self.clock.now();
        let conn = lock(&self.store)?;
        conn.query_row(
            "SELECT 1 FROM jobs j JOIN job_stages s \
             ON s.organization_id = j.organization_id AND s.job_id = j.job_id \
             WHERE j.organization_id = ?1 AND j.job_id = ?2 \
             AND j.state = 'running' AND j.cancel_requested = 0 AND j.worker_id = ?3 \
             AND j.claim_generation = ?4 AND j.claim_expires_at > ?5 \
             AND j.stage = ?6 AND s.stage_id = ?6 AND s.claimed_by = ?3 \
             AND s.started_at IS NOT NULL AND s.finished_at IS NULL",
            params![
                ctx.organization_id.as_str(),
                claim.job_id.as_str(),
                claim.worker_id.as_str(),
                claim.claim_generation.get() as i64,
                now.as_str(),
                stage.as_str()
            ],
            |_| Ok(()),
        )
        .optional()
        .map_err(backend)?
        .ok_or(PortError::StaleClaim)
    }
}
