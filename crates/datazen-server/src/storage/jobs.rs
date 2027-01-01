//! `JobRepository` 的服务端适配器（WR-D2 第三切片）。
//!
//! 同一 domain trait、另一个宿主的实现：语义与内核 `InMemoryJobRepository`
//! **逐方法对齐**（同一用例、两种绑定）——
//!
//! * **先持久化后取资源**（连接 §10.1）：`accept` 成功返回即已受理；
//! * **幂等受理**：同键同指纹 → 原 Job receipt；同键不同指纹 →
//!   `IdempotencyConflict`；apply 类 Job 的 `payload.consumedPlanId` 在受理
//!   事务内建立唯一消费（部分唯一索引兜底，失败也不释放消费资格）；
//! * **claim fencing**：generation/worker 匹配 + 租约未过期才放行写入；
//!   越组织的写入按 `StaleClaim` 拒绝（不是 `NotFound`），越组织的读取按
//!   「不存在」处理（CM-05，与 `ProfileRepository` 同口径）；
//! * **状态 CAS**：版本不匹配拒绝，不做覆盖写；终态清空 claim；
//! * **checkpoint** 以 `(organization_id, job_id, state_version)` 为键，
//!   重复版本冲突；**不保存** live session / lease / cursor（§4.2）；
//! * **恢复扫描**只产出待核验候选，绝不重放副作用阶段。
//!
//! 与内存实现的两处**已记录**形状差异（均由存储键形状决定，行为不变）：
//! 1. 内存实现的全量 `jobs` 表按 `job_id` 单键（进程内全局唯一）；SQLite 按
//!    persistence-model §3.6 的复合主键 `(organization_id, job_id)`——本适配器
//!    的「job 身份已被受理」检查按组织限定，跨组织撞 `job_id` 是两行而不是
//!    覆盖（UUID 现实下不可达，语义上也不存在覆盖入口）。
//! 2. `list` 的 `after` 游标：内存实现同样未消费该字段（端口文档允许游标
//!    不落盘），两腿一致，待分页切片一起接线。
//!
//! 异步边界：内核 trait 是 async，SQLite 是同步——每个 trait 方法把同步
//! 核心丢进 `spawn_blocking`，差异只允许出现在这一层。

use std::sync::Arc;

use async_trait::async_trait;

use datazen::execution::domain::EffectOutcome;
use datazen::jobs::domain::job::{
    Checkpoint, CommitBoundary, JobClaim, JobDefinition, JobFilter, JobProgress, JobRecord,
    JobState, RecoveryFilter, StageRecord,
};
use datazen::jobs::domain::repository::JobRepository;
use datazen::jobs::domain::time::JobClock;
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{ArtifactId, IdempotencyKey, JobId, JobStateVersion, StageId, WorkerId};

use super::AdminStore;

mod admission;
mod claims;
mod lifecycle;
mod read;
mod recovery;
mod results;
use read::{db_row_from_row, state_name};

/// 行投影的完整列清单（所有 SELECT 共用，顺序即 `record_from_row` 的下标）。
const JOB_COLUMNS: &str = "organization_id, job_id, kind, state, state_version, stage, \
     owner_json, payload_json, created_at, updated_at, execution_ids_json, artifact_ids_json, \
     effect_outcome, cancel_requested, pending_verification_reason, error, progress_json";

/// claim 列（`JobRowCore` 的读取面，紧跟 `JOB_COLUMNS` 之后）。
const CLAIM_COLUMNS: &str =
    "worker_id, claim_stage_id, claimed_at, claim_expires_at, claim_generation";

#[derive(Clone)]
pub struct ServerJobs {
    store: Arc<AdminStore>,
    clock: Arc<dyn JobClock>,
    claim_ttl_secs: i64,
}

/// 一行的完整读取面：端口投影（`JobRecord`）+ claim 核心列。
struct JobDbRow {
    record: JobRecord,
    core: JobRowCore,
}

/// 行上与 claim 相关的核心列（`check_claim` / CAS / claim 的公共读取面）。
struct JobRowCore {
    organization_id: String,
    job_id: String,
    worker_id: Option<String>,
    claim_stage_id: Option<String>,
    claimed_at: Option<String>,
    claim_expires_at: Option<String>,
    claim_generation: i64,
}

impl ServerJobs {
    /// 在已迁移的管理库上构造。调用方负责先跑 `AdminStore::migrate`。
    ///
    /// `claim_ttl_secs` 与内核内存实现同义：租约时长由组装层给定，
    /// 仓储只负责按 `clock + ttl` 铸造与校验到期时间。
    pub fn new(store: Arc<AdminStore>, clock: Arc<dyn JobClock>, claim_ttl_secs: i64) -> Self {
        Self {
            store,
            clock,
            claim_ttl_secs,
        }
    }

    // ── 同步核心（trait 实现只做 spawn_blocking 包装） ──
}

fn backend(source: impl std::fmt::Display) -> PortError {
    PortError::BackendUnavailable(source.to_string())
}

fn lock(store: &AdminStore) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, PortError> {
    store
        .lock_for_adapter()
        .map_err(|source| PortError::BackendUnavailable(source.to_string()))
}

#[async_trait]
impl JobRepository for ServerJobs {
    async fn accept(
        &self,
        ctx: &RequestContext,
        definition: JobDefinition,
        idem: &IdempotencyKey,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let idem = idem.clone();
        tokio::task::spawn_blocking(move || this.sync_accept(&ctx, definition, &idem))
            .await
            .map_err(backend)?
    }

    async fn get(&self, ctx: &RequestContext, job_id: JobId) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || {
            let conn = lock(&this.store)?;
            let now = this.clock.now();
            Self::sync_get(
                &conn,
                ctx.organization_id.as_str(),
                job_id.as_str(),
                now.as_str(),
            )?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().to_string()))
        })
        .await
        .map_err(backend)?
    }

    async fn list(
        &self,
        ctx: &RequestContext,
        filter: JobFilter,
    ) -> Result<Vec<JobRecord>, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || this.sync_list(&ctx, filter))
            .await
            .map_err(backend)?
    }

    async fn record_stage(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        stage: StageRecord,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || this.sync_record_stage(&ctx, &claim, stage))
            .await
            .map_err(backend)?
    }

    async fn record_commit_boundary(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        boundary: CommitBoundary,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || {
            this.sync_record_commit_boundary(&ctx, &claim, boundary)
        })
        .await
        .map_err(backend)?
    }

    async fn compare_and_set_state(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        expected: JobStateVersion,
        next: JobState,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || {
            this.sync_compare_and_set_state(&ctx, &claim, expected, next)
        })
        .await
        .map_err(backend)?
    }

    async fn claim(
        &self,
        ctx: &RequestContext,
        job_id: JobId,
        worker: WorkerId,
    ) -> Result<JobClaim, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || this.sync_claim(&ctx, &job_id, &worker))
            .await
            .map_err(backend)?
    }

    async fn renew(&self, claim: &JobClaim) -> Result<JobClaim, PortError> {
        let this = self.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || this.sync_renew(&claim))
            .await
            .map_err(backend)?
    }

    async fn save_checkpoint(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        cp: Checkpoint,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || this.sync_save_checkpoint(&ctx, &claim, cp))
            .await
            .map_err(backend)?
    }

    async fn list_recoverable(
        &self,
        ctx: &RequestContext,
        filter: RecoveryFilter,
    ) -> Result<Vec<JobRecord>, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || this.sync_list_recoverable(&ctx, filter))
            .await
            .map_err(backend)?
    }
}

// ─────────────────────────────────────────────────────────────────────────
// W8 刀3b：`JobRuntimeRepository`（schema_diff 域的 job 运行时面）。
//
// 桌面对照：`datazen-desktop/src/store/app_db/jobs/{runtime_ops,results,
// access,owner,writes}.rs`（`JOB_SCHEMA_V2` 的运行时方法族）。语义逐方法
// 对齐，形状差异四处（全部由两宿主的表形状决定，行为不变）：
//
// 1. **组织作用域**：桌面按 `organization_id + owner_principal_id` 过滤
//    ctx 作用域方法；服务端 jobs 家族的可见性口径是**组织级**（v3 表 +
//    jobs 域读面 + `TaskCenter` 同口径，CM-05），本实现按
//    `(organization_id, job_id)` 复合键过滤——claim 作用域方法的栅栏
//    仍是 worker + generation + 租约（`sync_check_claim`，越组织写按
//    `StaleClaim` 拒绝）。
// 2. **`error` 列 ≡ 桌面 `result_error_code`**：同一「终态错误码」语义
//    的两宿主列名。
// 3. **幂等回执不开表**：桌面 `job_idempotency_receipts` 的服务端对偶
//    是受理行自持的 `idem_scope_key`（v3 部分唯一索引 `uq_jobs_idem`），
//    `receipt_for` 直查受理行。桌面 `cancel_requested_at` /
//    `claim_client_instance_id` 两列不移植：被移植的读路径都不消费它们。
// 4. **checkpoint 是结构化列**（v3 `job_checkpoints` 的六列）而非桌面的
//    `checkpoint_json` blob——`latest_checkpoint` 从结构化列重建
//    `Checkpoint`（`save_checkpoint` 的逆投影，同一份列词汇）。
// ─────────────────────────────────────────────────────────────────────────

/// 桌面 codec.rs `safe_identifier` 的同款副本（跨 crate 不导入，逻辑钉死）。
fn safe_identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 512
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

fn validate_code(value: &str) -> Result<(), PortError> {
    if safe_identifier(value) && value.len() <= 96 {
        Ok(())
    } else {
        Err(PortError::BackendUnavailable(
            "job result code is invalid".into(),
        ))
    }
}

#[async_trait]
impl datazen::jobs::runtime_repository::JobRuntimeRepository for ServerJobs {
    async fn validate_stage_owner(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        stage: &StageId,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        let stage = stage.clone();
        tokio::task::spawn_blocking(move || this.sync_validate_stage_owner(&ctx, &claim, &stage))
            .await
            .map_err(backend)?
    }

    async fn cancel_poll(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<datazen::jobs::engine::memory_repository::CancelPollSnapshot, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_cancel_poll(&ctx, &job_id))
            .await
            .map_err(backend)?
    }

    async fn request_cancel(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_request_cancel(&ctx, &job_id))
            .await
            .map_err(backend)?
    }

    async fn confirm_cancelled_not_started(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        outcome: EffectOutcome,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_confirm_cancelled(&ctx, &job_id, outcome))
            .await
            .map_err(backend)?
    }

    async fn mark_failed_unstarted(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        reason_code: &str,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        let reason_code = reason_code.to_owned();
        tokio::task::spawn_blocking(move || {
            this.sync_mark_failed_unstarted(&ctx, &job_id, &reason_code)
        })
        .await
        .map_err(backend)?
    }

    async fn mark_pending_verification(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        reason_code: &str,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        let reason_code = reason_code.to_owned();
        tokio::task::spawn_blocking(move || {
            this.sync_mark_pending_verification(&ctx, &job_id, &reason_code)
        })
        .await
        .map_err(backend)?
    }

    async fn record_progress(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        progress: JobProgress,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || this.sync_record_progress(&ctx, &claim, progress))
            .await
            .map_err(backend)?
    }

    async fn record_artifacts(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        artifacts: &[ArtifactId],
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        let artifacts = artifacts.to_vec();
        tokio::task::spawn_blocking(move || this.sync_record_artifacts(&ctx, &claim, &artifacts))
            .await
            .map_err(backend)?
    }

    async fn record_domain_result(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        result: datazen::jobs::domain::job::JobDomainResult,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || this.sync_record_domain_result(&ctx, &claim, result))
            .await
            .map_err(backend)?
    }

    async fn append_external_artifacts(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        artifacts: &[ArtifactId],
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        let artifacts = artifacts.to_vec();
        tokio::task::spawn_blocking(move || {
            this.sync_append_external_artifacts(&ctx, &job_id, &artifacts)
        })
        .await
        .map_err(backend)?
    }

    async fn finish(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        expected: JobStateVersion,
        state: JobState,
        outcome: EffectOutcome,
        progress: JobProgress,
        error_code: Option<String>,
        pending_verification_reason: Option<String>,
    ) -> Result<JobRecord, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let claim = claim.clone();
        tokio::task::spawn_blocking(move || {
            this.sync_finish(
                &ctx,
                &claim,
                expected,
                state,
                outcome,
                progress,
                error_code,
                pending_verification_reason,
            )
        })
        .await
        .map_err(backend)?
    }

    async fn persist_recovery(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        recovery: datazen::jobs::domain::job::JobRecoveryResult,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_persist_recovery(&ctx, &job_id, recovery))
            .await
            .map_err(backend)?
    }

    async fn persist_recovery_verification(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        expected: JobStateVersion,
        verification: datazen::jobs::domain::job::JobRecoveryVerification,
    ) -> Result<(), PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || {
            this.sync_persist_recovery_verification(&ctx, &job_id, expected, verification)
        })
        .await
        .map_err(backend)?
    }

    async fn receipt_for(
        &self,
        ctx: &RequestContext,
        key: &IdempotencyKey,
    ) -> Result<Option<JobId>, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let key = key.clone();
        tokio::task::spawn_blocking(move || this.sync_receipt_for(&ctx, &key))
            .await
            .map_err(backend)?
    }

    async fn committed_boundaries(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<Vec<CommitBoundary>, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_committed_boundaries(&ctx, &job_id))
            .await
            .map_err(backend)?
    }

    async fn latest_checkpoint(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<Option<Checkpoint>, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_latest_checkpoint(&ctx, &job_id))
            .await
            .map_err(backend)?
    }

    async fn get_details(
        &self,
        ctx: &RequestContext,
        job_id: JobId,
    ) -> Result<datazen::jobs::domain::job::JobDetails, PortError> {
        let this = self.clone();
        let ctx = ctx.clone();
        let job_id = job_id.clone();
        tokio::task::spawn_blocking(move || this.sync_get_details(&ctx, &job_id))
            .await
            .map_err(backend)?
    }
}
