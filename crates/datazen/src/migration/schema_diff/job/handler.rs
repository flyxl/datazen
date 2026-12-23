//! SchemaDiffHandler：JobHandler 三态协议（validatePlan / runStage / verifyRecovery）。
//!
//! 拆成两个受理实例：`schemaDiffPrepare` 与 `schemaDiffApply`（§2.1）。
//! handler 按请求构造（携带准备请求或应用请求），JobRuntime 负责 claim、
//! 预算、阶段调度、取消意图、事件与 cleanup；handler 只汇报阶段结局。

use std::sync::Arc;

use crate::execution::domain::{EffectOutcome, ExecutionErrorCode};
use crate::jobs::job::{
    Checkpoint, CommitBoundary, JobDomainResult, JobProgress, JobResultCounter, JobResultItem,
};
use crate::shared::clock::{Clock, SystemClock};
use crate::shared::id::{ArtifactId, Counter, StageId, Timestamp};

use crate::jobs::{
    CancelToken, JobError, JobHandler, RecoveryVerdict, StageOutcome, StageSpec, StageTerminal,
};

use crate::migration::schema_diff::job::backend::{
    ApplyRequest, PrepareRequest, SchemaDiffJobBackend,
};
use crate::migration::schema_diff::job::plan::{
    fnv1a64_hex, PlanRepository, SchemaDiffPlanError, StoredPlan,
};
use crate::migration::schema_diff::job::recovery::decide_recovery;
use crate::migration::schema_diff::types::{DeployStatus, SchemaDiffDeployResult};

/// handler 角色：prepare 与 apply 是两个 kind。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerRole {
    Prepare,
    Apply,
}

/// Schema Diff 的 JobHandler 实现。
///
/// 构造时携带一次受理的最小上下文：prepare 携带 [`PrepareRequest`]，
/// apply 携带 [`ApplyRequest`] + planId/selectionRevision。物理资源访问一律
/// 经 [`SchemaDiffJobBackend`]（§2.3：handler 不持有 live session）。
///
/// 时间来源是注入的 [`Clock`]：构造函数默认装配 [`SystemClock`]，
/// [`Self::with_clock`] 让调用方（含测试）换成别的时钟，提交边界与 plan 过期判定
/// 都读同一个来源。
pub struct SchemaDiffHandler<B: SchemaDiffJobBackend> {
    role: HandlerRole,
    backend: Arc<B>,
    plans: Arc<PlanRepository>,
    clock: Arc<dyn Clock>,
    prepare_request: Option<PrepareRequest>,
    apply_request: Option<ApplyRequest>,
    consumed_plan_id: Option<String>,
    selection_revision: Option<u64>,
}

impl<B: SchemaDiffJobBackend> SchemaDiffHandler<B> {
    pub fn for_prepare(
        backend: Arc<B>,
        plans: Arc<PlanRepository>,
        request: PrepareRequest,
    ) -> Self {
        Self {
            role: HandlerRole::Prepare,
            backend,
            plans,
            clock: Arc::new(SystemClock),
            prepare_request: Some(request),
            apply_request: None,
            consumed_plan_id: None,
            selection_revision: None,
        }
    }

    pub fn for_apply(
        backend: Arc<B>,
        plans: Arc<PlanRepository>,
        consumed_plan_id: String,
        selection_revision: u64,
        request: ApplyRequest,
    ) -> Self {
        Self {
            role: HandlerRole::Apply,
            backend,
            plans,
            clock: Arc::new(SystemClock),
            prepare_request: None,
            apply_request: Some(request),
            consumed_plan_id: Some(consumed_plan_id),
            selection_revision: Some(selection_revision),
        }
    }

    /// 换一个时间源（测试注入固定时钟；装配层接别的 [`Clock`] 实现）。
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    fn role_kind(&self) -> &'static str {
        match self.role {
            HandlerRole::Prepare => "schemaDiffPrepare",
            HandlerRole::Apply => "schemaDiffApply",
        }
    }

    fn check_versions(plan: &crate::jobs::FrozenPlan) -> Result<(), JobError> {
        let expected = crate::jobs::SUPPORTED_PLAN_MAJOR;
        for got in [
            plan.plan_version,
            plan.handler_version,
            plan.checkpoint_version,
        ] {
            if got != expected {
                return Err(JobError::VersionIncompatible {
                    got,
                    supported: expected,
                });
            }
        }
        Ok(())
    }

    fn failed_outcome(&self, stage: &str, e: &SchemaDiffPlanError) -> StageOutcome {
        tracing::warn!(stage, error = %e, "schema-diff job stage rejected");
        StageOutcome {
            stage_id: StageId::new(stage),
            terminal: StageTerminal::Failed,
            progress: JobProgress::default(),
            commit_boundaries: Vec::new(),
            execution_ids: Vec::new(),
            artifact_ids: Vec::new(),
            effect_outcome: EffectOutcome::NotStarted,
            error_code: Some(ExecutionErrorCode::HostRejected),
        }
    }

    /// §4.2 结果语义映射。
    fn deploy_outcome(&self, deploy: SchemaDiffDeployResult, fingerprint: &str) -> StageOutcome {
        let ok_boundaries: Vec<CommitBoundary> = deploy
            .statement_results
            .iter()
            // A statement can succeed inside a transaction that ultimately
            // rolls back. Its execution result is retained below, but it
            // cannot establish a durable commit boundary.
            .filter(|r| {
                r.ok && !matches!(
                    deploy.status,
                    DeployStatus::RolledBack | DeployStatus::Failed
                )
            })
            .map(|r| CommitBoundary {
                stage_id: StageId::new("apply"),
                stable_target_fingerprint: fingerprint.to_string(),
                committed_at: self.now(),
                // §4.1 稳定 operation ID：取语句文本的 fnv 前 16 位（deploy 不提供
                // operation 字段时的稳定推导，顺序无关、可重放核验）。
                operation_id: Some(format!(
                    "op-{}",
                    fnv1a64_hex(r.sql.as_bytes())
                        .chars()
                        .take(16)
                        .collect::<String>()
                )),
                batch_id: None,
                payload_digest: Some(fnv1a64_hex(r.sql.as_bytes())),
                evidence: if deploy.status == DeployStatus::Unknown {
                    // D2：未知提交必须落「响应丢失」证据，使 verify_recovery 强制
                    // 走只读核验，不得误判 ResumeAfterVerify（§7 故障窗口表）。
                    vec!["stmtOk".into(), "ddlResponseLost".into()]
                } else {
                    vec!["stmtOk".into()]
                },
                verified_at: None,
            })
            .collect();
        let ok_count = ok_boundaries.len();
        let (terminal, effect, error_code) = match deploy.status {
            DeployStatus::Committed => (StageTerminal::Succeeded, EffectOutcome::Completed, None),
            DeployStatus::RolledBack => (
                StageTerminal::Failed,
                EffectOutcome::RolledBack,
                Some(ExecutionErrorCode::SqlError),
            ),
            DeployStatus::Mixed => (
                StageTerminal::Failed,
                EffectOutcome::PartiallyApplied,
                Some(ExecutionErrorCode::PipelineAborted),
            ),
            DeployStatus::Unknown => (
                StageTerminal::Unknown,
                EffectOutcome::Unknown,
                Some(ExecutionErrorCode::ResourceLost),
            ),
            DeployStatus::Failed => (
                StageTerminal::Failed,
                EffectOutcome::RolledBack,
                Some(ExecutionErrorCode::SqlError),
            ),
            DeployStatus::Cancelled => (
                StageTerminal::Cancelled,
                if ok_count > 0 {
                    EffectOutcome::PartiallyApplied
                } else {
                    EffectOutcome::RolledBack
                },
                Some(ExecutionErrorCode::Cancelled),
            ),
        };
        let progress = JobProgress {
            read: Counter::new(0),
            converted: Counter::new(deploy.statement_count as u64),
            attempted: Counter::new(deploy.executed_count as u64),
            committed: Counter::new(ok_count as u64),
            unknown: Counter::new(if deploy.status == DeployStatus::Unknown {
                1
            } else {
                0
            }),
        };
        // D4：deploy 不提供执行 ID，按稳定映射推导（每条被执行语句一条）。
        let execution_ids: Vec<crate::shared::id::ExecutionId> = deploy
            .statement_results
            .iter()
            .map(|r| {
                let id = format!(
                    "exec-{}",
                    fnv1a64_hex(format!("{}-{}", r.index, r.sql).as_bytes())
                        .chars()
                        .take(8)
                        .collect::<String>()
                );
                crate::shared::id::ExecutionId::new(id)
            })
            .collect();
        StageOutcome {
            stage_id: StageId::new("apply"),
            terminal,
            progress,
            commit_boundaries: ok_boundaries,
            execution_ids,
            artifact_ids: Vec::new(),
            effect_outcome: effect,
            error_code,
        }
    }

    async fn run_prepare(&self, cancel: &CancelToken) -> Result<StageOutcome, JobError> {
        let request = self
            .prepare_request
            .as_ref()
            .ok_or_else(|| JobError::PlanProjectionInvalid("prepare request missing".into()))?;
        let prepared = self
            .backend
            .prepare_plan(request, cancel)
            .await
            .map_err(|e| JobError::PlanProjectionInvalid(e.to_string()))?;
        let artifact_ids: Vec<ArtifactId> = prepared
            .meta
            .body_artifact_ids
            .iter()
            .map(|s| ArtifactId::new(s.clone()))
            .collect();
        let progress = JobProgress {
            read: Counter::new(prepared.plan.tables.len() as u64),
            converted: Counter::new(prepared.plan.statements.len() as u64),
            attempted: Counter::new(0),
            committed: Counter::new(0),
            unknown: Counter::new(0),
        };
        self.plans.insert(StoredPlan {
            meta: prepared.meta,
            plan: prepared.plan,
            body_digest: prepared.body_digest,
        });
        Ok(StageOutcome {
            stage_id: StageId::new("prepare"),
            terminal: StageTerminal::Succeeded,
            progress,
            commit_boundaries: Vec::new(),
            execution_ids: Vec::new(),
            artifact_ids,
            effect_outcome: EffectOutcome::Completed,
            error_code: None,
        })
    }

    async fn run_apply(&self, cancel: &CancelToken) -> Result<StageOutcome, JobError> {
        let request = self
            .apply_request
            .as_ref()
            .ok_or_else(|| JobError::PlanProjectionInvalid("apply request missing".into()))?;
        let plan_id = self
            .consumed_plan_id
            .as_ref()
            .ok_or_else(|| JobError::PlanProjectionInvalid("planId missing".into()))?;
        let selection_revision = self
            .selection_revision
            .ok_or_else(|| JobError::PlanProjectionInvalid("selectionRevision missing".into()))?;
        // 一次性消费 + 版本守卫 + 过期/选择版本校验（§2.1 / CM-41）。
        let stored = match self
            .plans
            .take_for_apply(plan_id, selection_revision, &self.now())
        {
            Ok(s) => s,
            Err(e) => return Ok(self.failed_outcome("apply", &e)),
        };
        // 抑制重复授权：capability/版本/credential 快照复验（§2.2）。
        if let Err(e) = self.backend.verify_authorization(&stored.meta).await {
            return Ok(self.failed_outcome("apply", &e));
        }
        // 执行前重读目标结构比对 before fingerprint → PlanStale（§4.2）。
        let before = match self
            .backend
            .read_target_fingerprint(&stored.plan, &stored.meta)
            .await
        {
            Ok(fp) => fp,
            Err(e) => return Ok(self.failed_outcome("apply", &e)),
        };
        if before != stored.meta.schema_fingerprint {
            let stale = SchemaDiffPlanError::PlanStale(format!(
                "expected {}, got {}",
                stored.meta.schema_fingerprint, before
            ));
            return Ok(self.failed_outcome("apply", &stale));
        }
        if cancel.is_cancelled() {
            return Ok(StageOutcome {
                stage_id: StageId::new("apply"),
                terminal: StageTerminal::Cancelled,
                progress: JobProgress::default(),
                commit_boundaries: Vec::new(),
                execution_ids: Vec::new(),
                artifact_ids: Vec::new(),
                effect_outcome: EffectOutcome::RolledBack,
                error_code: Some(ExecutionErrorCode::Cancelled),
            });
        }
        let deploy = match self.backend.deploy(&stored.plan, request, cancel).await {
            Ok(d) => d,
            Err(e) => return Ok(self.failed_outcome("apply", &e)),
        };
        Ok(self.deploy_outcome(deploy, &stored.meta.schema_fingerprint))
    }
}

#[async_trait::async_trait]
impl<B: SchemaDiffJobBackend> JobHandler for SchemaDiffHandler<B> {
    fn kind(&self) -> &str {
        self.role_kind()
    }

    fn handler_version(&self) -> u64 {
        1
    }

    fn validate_plan(&self, plan: &crate::jobs::FrozenPlan) -> Result<Vec<StageSpec>, JobError> {
        Self::check_versions(plan)?;
        match self.role {
            HandlerRole::Prepare => Ok(vec![StageSpec {
                stage_id: StageId::new("prepare"),
                kind: "prepare".into(),
                depends_on: vec![],
            }]),
            HandlerRole::Apply => {
                // planId 必填、selectionRevision 必填（§2.1）。
                let plan_id = plan.consumed_plan_id.as_deref().ok_or_else(|| {
                    JobError::PlanProjectionInvalid("consumedPlanId missing".into())
                })?;
                let selection_revision = plan.selection_revision.ok_or_else(|| {
                    JobError::PlanProjectionInvalid("selectionRevision missing".into())
                })?;
                // PlanRepository 校验：存在、未过期、版本守卫、选择版本一致（不消费）。
                match self
                    .plans
                    .validate_for_apply(plan_id, selection_revision, &self.now())
                {
                    Ok(()) => Ok(vec![StageSpec {
                        stage_id: StageId::new("apply"),
                        kind: "apply".into(),
                        depends_on: vec![],
                    }]),
                    Err(e) => Err(JobError::PlanProjectionInvalid(e.to_string())),
                }
            }
        }
    }

    async fn run_stage(
        &self,
        spec: &StageSpec,
        cancel: &CancelToken,
    ) -> Result<StageOutcome, JobError> {
        match (self.role, spec.kind.as_str()) {
            (HandlerRole::Prepare, "prepare") => self.run_prepare(cancel).await,
            (HandlerRole::Apply, "apply") => self.run_apply(cancel).await,
            _ => Err(JobError::PlanProjectionInvalid(format!(
                "unexpected stage kind {} for role",
                spec.kind
            ))),
        }
    }

    fn verify_recovery(&self, checkpoint: &Checkpoint) -> RecoveryVerdict {
        decide_recovery(checkpoint)
    }

    fn durable_result(&self, outcome: &StageOutcome) -> Option<JobDomainResult> {
        let outcome_code = match outcome.effect_outcome {
            EffectOutcome::NotStarted => "notStarted",
            EffectOutcome::Completed => "completed",
            EffectOutcome::RolledBack => "rolledBack",
            EffectOutcome::PartiallyApplied => "partiallyApplied",
            EffectOutcome::Unknown => "unknown",
        };
        let mut items = outcome
            .commit_boundaries
            .iter()
            .filter_map(|boundary| {
                boundary
                    .operation_id
                    .as_ref()
                    .map(|operation_id| JobResultItem {
                        item_id: operation_id.clone(),
                        outcome_code: "committed".into(),
                        reason_code: None,
                    })
            })
            .collect::<Vec<_>>();
        if items.is_empty() && outcome.stage_id.as_str() == "apply" {
            items.push(JobResultItem {
                item_id: "apply".into(),
                outcome_code: outcome_code.into(),
                reason_code: outcome.error_code.map(|_| "executionFailed".into()),
            });
        }
        Some(JobDomainResult {
            stage_id: outcome.stage_id.clone(),
            result_code: "schemaDiff".into(),
            outcome_code: outcome_code.into(),
            counters: vec![
                JobResultCounter {
                    code: "read".into(),
                    value: outcome.progress.read,
                },
                JobResultCounter {
                    code: "converted".into(),
                    value: outcome.progress.converted,
                },
                JobResultCounter {
                    code: "attempted".into(),
                    value: outcome.progress.attempted,
                },
                JobResultCounter {
                    code: "committed".into(),
                    value: outcome.progress.committed,
                },
                JobResultCounter {
                    code: "unknown".into(),
                    value: outcome.progress.unknown,
                },
            ],
            items,
            artifact_ids: outcome.artifact_ids.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::job::JobResultItem;
    use crate::migration::schema_diff::job::backend::SchemaDiffJobBackend;
    use crate::migration::schema_diff::job::backend::{
        ApplyRequest, PrepareRequest, PreparedPlan, ReadOnlyVerdict,
    };
    use crate::migration::schema_diff::job::plan::{
        PlanRepository, SchemaDiffFrozenPlan, SchemaDiffPlanError,
    };
    use crate::migration::schema_diff::types::{SchemaDiffPlan, StatementExecResult};
    use crate::shared::clock::FixedClock;
    use crate::shared::id::Counter;

    struct UnusedBackend;

    #[async_trait::async_trait]
    impl SchemaDiffJobBackend for UnusedBackend {
        async fn prepare_plan(
            &self,
            _request: &PrepareRequest,
            _cancel: &CancelToken,
        ) -> Result<PreparedPlan, SchemaDiffPlanError> {
            Err(SchemaDiffPlanError::EndpointEvidenceEmpty)
        }

        async fn verify_authorization(
            &self,
            _plan_meta: &SchemaDiffFrozenPlan,
        ) -> Result<(), SchemaDiffPlanError> {
            Err(SchemaDiffPlanError::CapabilityChanged)
        }

        async fn read_target_fingerprint(
            &self,
            _plan: &SchemaDiffPlan,
            _plan_meta: &SchemaDiffFrozenPlan,
        ) -> Result<String, SchemaDiffPlanError> {
            Err(SchemaDiffPlanError::EndpointEvidenceEmpty)
        }

        async fn deploy(
            &self,
            _plan: &SchemaDiffPlan,
            _request: &ApplyRequest,
            _cancel: &CancelToken,
        ) -> Result<SchemaDiffDeployResult, SchemaDiffPlanError> {
            Err(SchemaDiffPlanError::EndpointEvidenceEmpty)
        }

        async fn read_only_verify(
            &self,
            _plan_meta: &SchemaDiffFrozenPlan,
            _operation_id: &str,
        ) -> Result<ReadOnlyVerdict, SchemaDiffPlanError> {
            Ok(ReadOnlyVerdict::Indeterminate)
        }
    }

    fn handler() -> SchemaDiffHandler<UnusedBackend> {
        SchemaDiffHandler::for_prepare(
            Arc::new(UnusedBackend),
            Arc::new(PlanRepository::new()),
            PrepareRequest::Table {
                source_db_session_id: "source-live-session".into(),
                target_db_session_id: "target-live-session".into(),
                table_names: vec!["users".into()],
                target_table_names: vec!["users".into()],
                target_only_table_names: Vec::new(),
                source_schema: None,
                target_schema: None,
                allow_destructive: false,
                include_indexes: None,
                type_overrides: Vec::new(),
            },
        )
    }

    #[test]
    fn durable_result_projects_only_stable_codes_counters_and_operation_ids() {
        let receipt = handler()
            .durable_result(&StageOutcome {
                stage_id: StageId::new("apply"),
                terminal: StageTerminal::Succeeded,
                progress: JobProgress {
                    read: Counter::new(0),
                    converted: Counter::new(2),
                    attempted: Counter::new(2),
                    committed: Counter::new(2),
                    unknown: Counter::new(0),
                },
                commit_boundaries: vec![CommitBoundary {
                    stage_id: StageId::new("apply"),
                    stable_target_fingerprint: "sha256:0123456789abcdef".into(),
                    committed_at: Timestamp::new("2026-10-08T00:00:00Z"),
                    operation_id: Some("op-0123456789abcdef".into()),
                    batch_id: None,
                    payload_digest: Some("sha256:fedcba9876543210".into()),
                    evidence: vec!["stmtOk".into()],
                    verified_at: None,
                }],
                execution_ids: Vec::new(),
                artifact_ids: Vec::new(),
                effect_outcome: EffectOutcome::Completed,
                error_code: None,
            })
            .expect("Schema Diff emits a durable stage receipt");

        assert_eq!(receipt.result_code, "schemaDiff");
        assert_eq!(receipt.outcome_code, "completed");
        assert_eq!(
            receipt.items,
            vec![JobResultItem {
                item_id: "op-0123456789abcdef".into(),
                outcome_code: "committed".into(),
                reason_code: None,
            }]
        );
        assert_eq!(receipt.counters[1].value, Counter::new(2));
        let serialized = serde_json::to_string(&receipt).expect("safe DTO serializes");
        assert!(!serialized.contains("source-live-session"));
        assert!(!serialized.contains("target-live-session"));
        assert!(!serialized.to_ascii_lowercase().contains("sql"));
    }

    /// 一次成功 deploy 的提交边界：时间戳只可能来自注入的时钟。
    fn deploy_once(clock: Arc<dyn Clock>) -> StageOutcome {
        handler().with_clock(clock).deploy_outcome(
            SchemaDiffDeployResult {
                status: DeployStatus::Committed,
                executed_count: 1,
                statement_count: 1,
                errors: Vec::new(),
                statement_results: vec![StatementExecResult {
                    index: 0,
                    sql: "alter table users add column nickname text".into(),
                    ok: true,
                    error: None,
                }],
            },
            "sha256:0123456789abcdef",
        )
    }

    #[test]
    fn commit_boundary_timestamps_come_from_the_injected_clock() {
        let first = deploy_once(Arc::new(FixedClock::at("2026-05-05T00:00:00.000Z")));
        let second = deploy_once(Arc::new(FixedClock::at("2026-05-05T00:00:05.000Z")));

        assert_eq!(
            first.commit_boundaries[0].committed_at.as_str(),
            "2026-05-05T00:00:00.000Z"
        );
        assert_eq!(
            second.commit_boundaries[0].committed_at.as_str(),
            "2026-05-05T00:00:05.000Z"
        );
        assert_ne!(
            first.commit_boundaries[0].committed_at,
            second.commit_boundaries[0].committed_at
        );
    }

    #[test]
    fn durable_result_uses_a_stable_fallback_for_apply_without_boundaries() {
        let receipt = handler()
            .durable_result(&StageOutcome {
                stage_id: StageId::new("apply"),
                terminal: StageTerminal::Failed,
                progress: JobProgress::default(),
                commit_boundaries: Vec::new(),
                execution_ids: Vec::new(),
                artifact_ids: Vec::new(),
                effect_outcome: EffectOutcome::Unknown,
                error_code: Some(ExecutionErrorCode::ResourceLost),
            })
            .expect("Schema Diff emits a durable stage receipt");

        assert_eq!(receipt.outcome_code, "unknown");
        assert_eq!(receipt.items[0].item_id, "apply");
        assert_eq!(
            receipt.items[0].reason_code.as_deref(),
            Some("executionFailed")
        );
    }
}
