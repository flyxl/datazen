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
