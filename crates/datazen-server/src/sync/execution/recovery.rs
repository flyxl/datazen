//! Explicit Data Sync recovery against freshly authorized sessions. This
//! verifies and persists evidence, never dispatching the old job or SQL.
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use datazen::jobs::domain::job::{
    JobDetails, JobRecoveryRequest, JobRecoveryResult, JobRecoveryTarget, JobRecoveryVerdict,
    JobRecoveryVerification,
};
use datazen::jobs::JobRecoveryVerifier;
use datazen::migration::data_sync::job::body::{APPLY_KIND, PREPARE_KIND};
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::JobId;
use futures_util::FutureExt;

use super::super::sessions::{own_sessions, release_sessions};
use super::{SyncExecution, SyncExecutionError, SyncRecoveryRequest};
use crate::schema_diff::endpoints::SessionEndpoints;

impl SyncExecution {
    // ── 恢复核验 ────────────────────────────────────────────────────────

    /// `verifyDataSyncRecovery`：显式只读核验（受理 apply/prepare 类 Job 的
    /// PendingVerification 态；端点重新授权 + 证据记录，永不续写）。桌面
    /// `verify_data_sync_recovery` 同链。
    pub async fn verify_recovery(
        &self,
        ctx: &RequestContext,
        request: &SyncRecoveryRequest,
    ) -> Result<JobDetails, SyncExecutionError> {
        let details = self.details(ctx, &request.job_id).await?;
        if details.job.kind != APPLY_KIND && details.job.kind != PREPARE_KIND {
            return Err(SyncExecutionError::NotFound(
                "Data Sync recovery candidate was not found".into(),
            ));
        }
        if !details
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.verdict == JobRecoveryVerdict::PendingVerification)
        {
            return Err(SyncExecutionError::Validation(
                "Data Sync job is not awaiting recovery verification".into(),
            ));
        }
        let sessions = own_sessions(
            &self.endpoints,
            ctx,
            &request.source_db_session_id,
            &request.target_db_session_id,
            &request.source_database,
            &request.target_database,
            request.source_schema.as_deref(),
            request.target_schema.as_deref(),
        )
        .await?;
        let verifier = Arc::new(ServerSyncRecoveryVerifier {
            endpoints: self.endpoints.clone(),
            ctx: ctx.clone(),
            sessions: sessions.ids(),
            targets: sessions.recovery_targets(),
            kind: details.job.kind.clone(),
        });
        let result = AssertUnwindSafe(self.host.verify_recovery(
            ctx,
            JobId::new(request.job_id.clone()),
            verifier,
        ))
        .catch_unwind()
        .await;
        release_sessions(&self.endpoints, ctx, &sessions.ids()).await;
        match result {
            Ok(result) => result.map_err(SyncExecutionError::from),
            Err(_) => Err(SyncExecutionError::Storage(
                "Data Sync recovery verification failed safely".into(),
            )),
        }
    }
}

/// 恢复核验器（桌面 `DataSyncRecoveryVerifier` 同款：端点重授权 + 活会话
/// 证据；durable 回执不含行值与 SQL，端点匹配证明不了行效果——记录证据
/// 并要求人工比较，永不续写）。
struct ServerSyncRecoveryVerifier {
    endpoints: SessionEndpoints,
    ctx: RequestContext,
    sessions: Vec<String>,
    targets: Vec<JobRecoveryTarget>,
    kind: String,
}

#[async_trait::async_trait]
impl JobRecoveryVerifier for ServerSyncRecoveryVerifier {
    fn kind(&self) -> &str {
        &self.kind
    }

    async fn verify(
        &self,
        _context: &RequestContext,
        request: &JobRecoveryRequest,
    ) -> Result<JobRecoveryVerification, datazen::PortError> {
        if request.details.recovery_targets != self.targets || self.sessions.len() != 2 {
            return Ok(manual_review("reauthorizedEndpointScopeMismatch"));
        }
        let runtime = self
            .endpoints
            .lease
            .resolve()
            .await
            .map_err(|error| PortError::BackendUnavailable(error))?;
        let live = futures_util::future::try_join_all(
            self.sessions
                .iter()
                .map(|id| runtime.get_session_by_id(&self.ctx, id)),
        )
        .await;
        if live.is_err() {
            return Ok(manual_review("reauthorizedSessionUnavailable"));
        }
        // The durable Sync receipt intentionally omits row values and SQL, so
        // an endpoint match cannot prove the row effects. Record the explicit
        // live-session evidence and require a human compare before any write.
        Ok(manual_review("syncEffectsRequireFreshComparison"))
    }
}

fn manual_review(reason_code: &str) -> JobRecoveryVerification {
    JobRecoveryVerification {
        result: JobRecoveryResult {
            verdict: JobRecoveryVerdict::RequireManualReview,
            resume_through: None,
            reason_code: Some(reason_code.to_string()),
        },
        confirmed_boundaries: Vec::new(),
        domain_results: Vec::new(),
    }
}
