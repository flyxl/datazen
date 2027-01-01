//! Read-only verification of interrupted Data Sync jobs. A durable receipt
//! describes the old endpoint scope, not the effects of its SQL.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use datazen::{
    connection::application::ConnectionService,
    execution::runtime::driver_registry::DriverRegistry,
    jobs::{
        domain::{
            job::{
                JobDetails, JobRecoveryRequest, JobRecoveryResult, JobRecoveryTarget,
                JobRecoveryVerdict, JobRecoveryVerification, JobState,
            },
            recovery::JobRecoveryVerifier,
        },
        JobHost,
    },
    migration::data_sync::job::body::{APPLY_KIND, PREPARE_KIND},
    shared::{
        context::RequestContext,
        error::PortError,
        id::{JobId, JobStateVersion},
    },
};
use datazen_ui_api::{
    native_data_sync::{RecoveryEndpoint, Request, Response},
    native_transfer::{NativeSqlScope, TransferEndpoint},
};
use sha2::{Digest, Sha256};

use super::read_side::{comparison_family, distinct_scopes, ReadSide};

const UNAVAILABLE: &str = "The Data Sync recovery candidate is unavailable or has changed.";
const SCOPE_MISMATCH: &str = "Select the original source and target scopes for Data Sync recovery.";
const LEGACY_SCOPE: &str =
    "This older Data Sync receipt cannot prove its original database identities. Compare again.";
pub(super) const REAUTHORIZED_REASON: &str = "syncEffectsRequireFreshComparison";

/// Retain the existing namespace fingerprint for budget admission, and record
/// a second digest of the driver's credential-free physical identity for
/// recovery. Neither an absolute file path nor a server descriptor is stored.
pub(super) fn target(
    endpoint: &TransferEndpoint,
) -> Result<(String, JobRecoveryTarget), &'static str> {
    scope_target(
        &endpoint.connection_id,
        &endpoint.identity,
        endpoint.sql_scope.as_ref(),
    )
}

fn scope_target(
    connection_id: &str,
    identity: &str,
    sql_scope: Option<&NativeSqlScope>,
) -> Result<(String, JobRecoveryTarget), &'static str> {
    if identity.trim().is_empty() {
        return Err(SCOPE_MISMATCH);
    }
    let database = sql_scope.map(|scope| scope.database.as_str());
    let schema = sql_scope.and_then(|scope| scope.schema.as_deref());
    let scope =
        Sha256::digest(serde_json::to_vec(&(database, schema)).map_err(|_| SCOPE_MISMATCH)?);
    let scope_id = format!("scope:{scope:x}");
    let physical = Sha256::digest(identity.as_bytes());
    let recovery = JobRecoveryTarget {
        connection_id: connection_id.to_owned(),
        object_ids: vec![scope_id.clone(), format!("physical:{physical:x}")],
    };
    Ok((scope_id, recovery))
}

/// The production child-window request enters the same authority check as
/// direct recovery verification; it cannot re-use an existing apply review.
pub(super) async fn verify_request(
    session: &super::Session,
    registry: &DriverRegistry,
    ports: &super::ExecutionPorts<'_>,
    cancelled: &AtomicBool,
    request: Request,
) -> Result<Response, String> {
    let Request::VerifyRecovery {
        job_id,
        state_version,
        source,
        target,
    } = request
    else {
        return Err(UNAVAILABLE.into());
    };
    if cancelled.load(Ordering::Acquire) {
        return Err(super::CANCELLED.into());
    }
    let jobs = ports.jobs.ok_or(super::JOBS_UNAVAILABLE)?;
    let details = verify(
        jobs,
        ports.connections,
        registry,
        JobId::new(job_id),
        JobStateVersion::new(state_version),
        &source,
        &target,
    )
    .await?;
    session.discard();
    super::apply::terminal_receipt(&details)
        .map(Response::RecoveryVerified)
        .ok_or_else(|| super::JOBS_UNAVAILABLE.to_owned())
}

pub(super) async fn verify(
    jobs: &JobHost,
    connections: &ConnectionService,
    registry: &DriverRegistry,
    job_id: JobId,
    expected_version: JobStateVersion,
    source: &RecoveryEndpoint,
    destination: &RecoveryEndpoint,
) -> Result<JobDetails, String> {
    let ctx = crate::host_request_context();
    let record = jobs
        .get(ctx, job_id.clone())
        .await
        .map_err(|_| UNAVAILABLE)?;
    if record.definition.owner != super::apply::job_owner(ctx)
        || !matches!(record.view.kind.as_str(), APPLY_KIND | PREPARE_KIND)
        || record.state_version != expected_version
    {
        return Err(UNAVAILABLE.into());
    }
    let details = jobs
        .details(ctx, job_id.clone())
        .await
        .map_err(|_| UNAVAILABLE)?;
    if details.state_version != expected_version
        || details.job.state != JobState::Failed
        || details.job.pending_verification_reason.is_none()
        || !details
            .recovery
            .as_ref()
            .is_some_and(|r| r.verdict == JobRecoveryVerdict::PendingVerification)
    {
        return Err(UNAVAILABLE.into());
    }
    let targets = [
        scope_target(
            &source.connection_id,
            &source.identity,
            source.sql_scope.as_ref(),
        )?
        .1,
        scope_target(
            &destination.connection_id,
            &destination.identity,
            destination.sql_scope.as_ref(),
        )?
        .1,
    ];
    if details.recovery_targets.len() != 2
        || details.recovery_targets.iter().any(|target| {
            !target
                .object_ids
                .iter()
                .any(|id| id.starts_with("physical:"))
        })
    {
        return Err(LEGACY_SCOPE.into());
    }
    if details.recovery_targets != targets {
        return Err(SCOPE_MISMATCH.into());
    }
    distinct_scopes(
        &source.identity,
        source.sql_scope.as_ref(),
        &destination.identity,
        destination.sql_scope.as_ref(),
    )?;
    // Use newly opened read-only resources, with the same driver identity
    // check as the existing Data Sync comparison. Never open the writer/admit
    // or dispatch an apply job. Keep both handles alive until verification ends.
    let source = ReadSide::open_scope(
        connections,
        registry,
        &source.connection_id,
        &source.identity,
        source.explicit_scope,
        source.sql_scope.as_ref(),
    )
    .await?;
    let result = match ReadSide::open_scope(
        connections,
        registry,
        &destination.connection_id,
        &destination.identity,
        destination.explicit_scope,
        destination.sql_scope.as_ref(),
    )
    .await
    {
        Ok(destination) => {
            let result = async {
                comparison_family(&source, &destination)?;
                ensure_schema(&source).await?;
                ensure_schema(&destination).await?;
                let verifier = Arc::new(VerifiedEndpoints {
                    kind: details.job.kind,
                    targets,
                });
                jobs.verify_recovery_at(ctx, job_id, expected_version, verifier)
                    .await
                    .map_err(|_| UNAVAILABLE.to_owned())
            }
            .await;
            destination.close().await;
            result
        }
        Err(error) => Err(error),
    };
    source.close().await;
    result
}

/// A database identity alone does not prove that the selected named schema
/// is still present. Recheck the actual read-only catalog when one is named.
async fn ensure_schema(side: &ReadSide) -> Result<(), String> {
    if let Some(schema) = &side.schema {
        let available = side
            .driver
            .get_schemas(&side.handle, &side.database)
            .await
            .ok()
            .flatten()
            .is_some_and(|schemas| schemas.contains(schema));
        if !available {
            return Err(SCOPE_MISMATCH.into());
        }
    }
    Ok(())
}

struct VerifiedEndpoints {
    kind: String,
    targets: [JobRecoveryTarget; 2],
}

#[async_trait::async_trait]
impl JobRecoveryVerifier for VerifiedEndpoints {
    fn kind(&self) -> &str {
        &self.kind
    }

    async fn verify(
        &self,
        _: &RequestContext,
        request: &JobRecoveryRequest,
    ) -> Result<JobRecoveryVerification, PortError> {
        // The receipt snapshot is covered by the caller's CAS version; its
        // immutable recovery target must still match the authorized endpoints.
        if request.details.recovery_targets != self.targets {
            return Err(PortError::BackendUnavailable(
                "Recovery scope changed".into(),
            ));
        }
        // Endpoint reauthorization alone does not prove row effects. As with
        // the Server verifier, preserve unknown effects and require a fresh
        // comparison before any new write.
        Ok(JobRecoveryVerification {
            result: JobRecoveryResult {
                verdict: JobRecoveryVerdict::RequireManualReview,
                resume_through: None,
                reason_code: Some(REAUTHORIZED_REASON.into()),
            },
            confirmed_boundaries: Vec::new(),
            domain_results: Vec::new(),
        })
    }
}

#[cfg(test)]
#[path = "recovery/tests.rs"]
mod tests;
