//! Atomic job acceptance and scoped idempotency receipts. Plan consumption
//! belongs to the same acceptance transaction, before acquiring resources.

use super::{backend, lock, ServerJobs};
use datazen::jobs::domain::job::{JobDefinition, JobProgress, JobRecord};
use datazen::jobs::domain::plan::project_frozen_plan;
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::hash::fnv1a64_hex;
use datazen::shared::id::{IdempotencyKey, JobId};
use rusqlite::{params, OptionalExtension};

impl ServerJobs {
    pub(super) fn sync_accept(
        &self,
        ctx: &RequestContext,
        mut definition: JobDefinition,
        idem: &IdempotencyKey,
    ) -> Result<JobRecord, PortError> {
        // 组织盖章（INV-01）：调用方自报的归属不作数，落库归属来自 ctx。
        definition.organization_id = ctx.organization_id.clone();
        let plan =
            project_frozen_plan(&definition.kind, &definition.payload).map_err(PortError::from)?;
        let fingerprint = format!(
            "{}|{}",
            definition.kind,
            fnv1a64_hex(definition.payload.to_string().as_bytes())
        );
        let idem_scope_key = format!(
            "{}|{}|{}",
            ctx.organization_id.as_str(),
            ctx.principal_id.as_str(),
            idem.as_str()
        );
        let organization_id = ctx.organization_id.as_str().to_string();
        let job_id = definition.job_id.as_str().to_string();
        let kind = definition.kind.clone();
        let owner_json = serde_json::to_string(&definition.owner)
            .map_err(|_| backend("owner serialization failed"))?;
        let payload_json = definition.payload.to_string();

        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;

        // 幂等重放：同键取回原 Job；同键不同指纹判冲突（先于一切写入路径）。
        let replayed: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT job_id, accept_fingerprint FROM jobs
                 WHERE organization_id = ?1 AND idem_scope_key = ?2",
                params![organization_id, idem_scope_key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(backend)?;
        if let Some((existing_job_id, existing_fingerprint)) = replayed {
            if existing_fingerprint.as_deref() == Some(fingerprint.as_str()) {
                let replay_now = self.clock.now();
                return Self::sync_get(
                    &tx,
                    &organization_id,
                    &existing_job_id,
                    replay_now.as_str(),
                )?
                .ok_or_else(|| PortError::NotFound(existing_job_id));
            }
            return Err(PortError::IdempotencyConflict);
        }

        // planId 唯一消费：同一计划在同一组织内只被一个 apply Job 消费。
        if let Some(consumed_plan_id) = &plan.consumed_plan_id {
            let taken: Option<String> = tx
                .query_row(
                    "SELECT job_id FROM jobs
                     WHERE organization_id = ?1 AND consumed_plan_id = ?2",
                    params![organization_id, consumed_plan_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(backend)?;
            if taken.is_some() {
                return Err(PortError::PlanAlreadyConsumed(consumed_plan_id.clone()));
            }
        }

        // job 身份占用：同组织内重复受理同一 job_id 是数据损坏，不覆盖
        // （跨组织撞 id 是两行——见模块头的形状差异登记）。
        let identity_taken: bool = tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM jobs WHERE organization_id = ?1 AND job_id = ?2)",
                params![organization_id, job_id],
                |row| row.get(0),
            )
            .map_err(backend)?;
        if identity_taken {
            return Err(backend("job identity is already admitted"));
        }

        let now = self.clock.now();
        // 受理行的 created_at 来自仓储时钟（与内存实现同口径：调用方带来的
        // definition.created_at 不作数）；progress 落全量 JSON（五类计数
        // 反序列化无缺省，空对象不是合法投影）。
        let progress_json = serde_json::to_string(&JobProgress::default())
            .map_err(|_| backend("progress serialization failed"))?;
        tx.execute(
            "INSERT INTO jobs (
               organization_id, job_id, kind, state, state_version, stage,
               owner_json, payload_json, created_at, updated_at,
               execution_ids_json, artifact_ids_json, effect_outcome,
               cancel_requested, pending_verification_reason, error, progress_json,
               worker_id, claim_stage_id, claimed_at, claim_expires_at, claim_generation,
               consumed_plan_id, idem_scope_key, accept_fingerprint
             ) VALUES (?1, ?2, ?3, 'queued', 1, NULL,
               ?4, ?5, ?6, ?6,
               '[]', '[]', NULL,
               0, NULL, NULL, ?7,
               NULL, NULL, NULL, NULL, 0,
               ?8, ?9, ?10)",
            params![
                organization_id,
                job_id,
                kind,
                owner_json,
                payload_json,
                now.as_str(),
                progress_json,
                plan.consumed_plan_id,
                idem_scope_key,
                fingerprint,
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;

        Self::sync_get(&conn, &organization_id, &job_id, now.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id))
    }

    pub(super) fn sync_receipt_for(
        &self,
        ctx: &RequestContext,
        key: &IdempotencyKey,
    ) -> Result<Option<JobId>, PortError> {
        // 服务端形状差异：桌面查 `job_idempotency_receipts` 表，服务端受理行
        // 自持幂等（`idem_scope_key` = org|principal|key，与 sync_accept 同
        // 一铸造口径）。
        let idem_scope_key = format!(
            "{}|{}|{}",
            ctx.organization_id.as_str(),
            ctx.principal_id.as_str(),
            key.as_str()
        );
        let conn = lock(&self.store)?;
        let job_id = conn
            .query_row(
                "SELECT job_id FROM jobs WHERE organization_id = ?1 AND idem_scope_key = ?2",
                params![ctx.organization_id.as_str(), idem_scope_key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(backend)?;
        match job_id {
            Some(id) => Ok(Some(JobId::new(&id))),
            None => Ok(None),
        }
    }
}
