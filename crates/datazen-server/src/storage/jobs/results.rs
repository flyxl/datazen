//! Persisted domain results and expiring artifact references. Job Details
//! assembles the same durable facts without replaying execution.

use super::recovery::read_boundaries;
use super::{backend, lock, safe_identifier, ServerJobs};
use datazen::jobs::domain::job::JobClaim;
use datazen::jobs::domain::time::after_seconds;
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{ArtifactId, JobId, Timestamp};
use rusqlite::{params, OptionalExtension};

impl ServerJobs {
    /// 产物引用 TTL（桌面 `JOB_ARTIFACT_REFERENCE_TTL_SECS` 同款：30 天）。
    const JOB_ARTIFACT_REFERENCE_TTL_SECS: i64 = 30 * 24 * 60 * 60;

    fn insert_artifact_refs(
        tx: &rusqlite::Transaction<'_>,
        organization_id: &str,
        job_id: &str,
        artifacts: &[ArtifactId],
        now: &Timestamp,
        expires: &Timestamp,
    ) -> Result<(), PortError> {
        for artifact in artifacts {
            tx.execute(
                "INSERT INTO job_artifact_refs \
                 (organization_id, job_id, artifact_id, created_at, expires_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT (organization_id, job_id, artifact_id) DO NOTHING",
                params![
                    organization_id,
                    job_id,
                    artifact.as_str(),
                    now.as_str(),
                    expires.as_str()
                ],
            )
            .map_err(backend)?;
        }
        tx.execute(
            "UPDATE jobs SET updated_at = ?1 WHERE organization_id = ?2 AND job_id = ?3",
            params![now.as_str(), organization_id, job_id],
        )
        .map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_record_artifacts(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        artifacts: &[ArtifactId],
    ) -> Result<(), PortError> {
        validate_artifacts(artifacts)?;
        let now = self.clock.now();
        let expires =
            after_seconds(&now, Self::JOB_ARTIFACT_REFERENCE_TTL_SECS).map_err(PortError::from)?;
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        prune_expired_artifacts(&tx, now.as_str())?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;
        Self::insert_artifact_refs(
            &tx,
            &organization_id,
            claim.job_id.as_str(),
            artifacts,
            &now,
            &expires,
        )?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_append_external_artifacts(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
        artifacts: &[ArtifactId],
    ) -> Result<(), PortError> {
        validate_artifacts(artifacts)?;
        let now = self.clock.now();
        let expires =
            after_seconds(&now, Self::JOB_ARTIFACT_REFERENCE_TTL_SECS).map_err(PortError::from)?;
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        prune_expired_artifacts(&tx, now.as_str())?;
        let state = tx
            .query_row(
                "SELECT state FROM jobs WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        if !matches!(state.as_str(), "succeeded" | "failed" | "cancelled") {
            return Err(PortError::CasConflict {
                entity: "job_artifact",
                id: job_id.as_str().into(),
            });
        }
        Self::insert_artifact_refs(
            &tx,
            &organization_id,
            job_id.as_str(),
            artifacts,
            &now,
            &expires,
        )?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_record_domain_result(
        &self,
        ctx: &RequestContext,
        claim: &JobClaim,
        result: datazen::jobs::domain::job::JobDomainResult,
    ) -> Result<(), PortError> {
        datazen::jobs::runtime_repository::validate_job_domain_result(&result)?;
        let serialized =
            serde_json::to_string(&result).map_err(|_| backend("domain result encode failed"))?;
        if serialized.len() > 512 * 1024 {
            return Err(PortError::QuotaExceeded(
                "job result exceeds the local size limit".into(),
            ));
        }
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        let tx = conn.unchecked_transaction().map_err(backend)?;
        Self::sync_check_claim(&tx, ctx, claim, now.as_str())?;
        let active_stage = tx
            .query_row(
                "SELECT stage FROM jobs WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, claim.job_id.as_str()],
                |row| row.get::<_, Option<String>>(0),
            )
            .map_err(backend)?;
        if active_stage.as_deref() != Some(result.stage_id.as_str()) {
            return Err(PortError::StaleClaim);
        }
        tx.execute(
            "INSERT INTO job_domain_results (organization_id, job_id, stage_id, result_json) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (organization_id, job_id, stage_id) DO UPDATE SET result_json = excluded.result_json",
            params![
                organization_id,
                claim.job_id.as_str(),
                result.stage_id.as_str(),
                serialized
            ],
        )
        .map_err(backend)?;
        tx.execute(
            "UPDATE jobs SET updated_at = ?1 WHERE organization_id = ?2 AND job_id = ?3",
            params![now.as_str(), organization_id, claim.job_id.as_str()],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(())
    }

    pub(super) fn sync_get_details(
        &self,
        ctx: &RequestContext,
        job_id: &JobId,
    ) -> Result<datazen::jobs::domain::job::JobDetails, PortError> {
        let now = self.clock.now();
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;
        prune_expired_artifacts(&conn, now.as_str())?;
        let record = Self::sync_get(&conn, &organization_id, job_id.as_str(), now.as_str())?
            .ok_or_else(|| PortError::NotFound(job_id.as_str().into()))?;
        let result_row = conn
            .query_row(
                "SELECT plan_id, plan_digest, selection_revision, recovery_json \
                 FROM job_result_details WHERE organization_id = ?1 AND job_id = ?2",
                params![organization_id, job_id.as_str()],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(backend)?;
        let (plan_id, plan_digest, selection_revision, recovery) =
            result_row.unwrap_or((None, None, None, None));
        let payload_plan_id = record
            .definition
            .payload
            .get("consumedPlanId")
            .or_else(|| record.definition.payload.get("planId"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let payload_digest = record
            .definition
            .payload
            .get("planDigest")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let payload_revision = record
            .definition
            .payload
            .get("selectionRevision")
            .and_then(serde_json::Value::as_u64);
        let committed = read_boundaries(&conn, &organization_id, job_id)?;
        let domain_results = read_domain_results(&conn, &organization_id, job_id)?;
        let recovery_targets = record
            .definition
            .payload
            .get("recoveryTargets")
            .cloned()
            .map(serde_json::from_value::<Vec<datazen::jobs::domain::job::JobRecoveryTarget>>)
            .transpose()
            .map_err(|_| backend("stored recovery targets are invalid"))?
            .unwrap_or_default();
        let target_before_fingerprint = record
            .definition
            .payload
            .get("targetBeforeFingerprint")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let recovery_policy = record
            .definition
            .payload
            .get("recoveryPolicy")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let recovery = recovery
            .map(|json| {
                serde_json::from_str::<datazen::jobs::domain::job::JobRecoveryResult>(&json)
                    .map_err(|_| backend("stored recovery is invalid"))
            })
            .transpose()?;
        let selection_revision = match selection_revision {
            Some(revision) => Some(
                u64::try_from(revision).map_err(|_| backend("stored plan revision is invalid"))?,
            ),
            None => payload_revision,
        };
        Ok(datazen::jobs::domain::job::JobDetails {
            job: record.view,
            state_version: record.state_version,
            plan_id: plan_id.or(payload_plan_id),
            plan_digest: plan_digest.or(payload_digest),
            selection_revision,
            commit_boundaries: committed,
            recovery,
            domain_results,
            recovery_targets,
            target_before_fingerprint,
            recovery_policy,
        })
    }
}

fn validate_artifacts(artifacts: &[ArtifactId]) -> Result<(), PortError> {
    if artifacts.len() <= 4096
        && artifacts
            .iter()
            .all(|artifact| safe_identifier(artifact.as_str()))
    {
        Ok(())
    } else {
        Err(PortError::BackendUnavailable(
            "job artifact reference is invalid".into(),
        ))
    }
}

/// 未过期的产物引用（桌面 codec `read_artifacts` 同款：refs 表按
/// created_at/artifact_id 有序；W8 刀3b 起合并进 `JobView.artifact_ids`——
/// 运行期登记的产物（如 `artifact:plan:{id}`）在读取面可见）。`now` 来自
/// 仓储时钟（与过期清理同一时刻口径）。
pub(super) fn read_artifact_refs(
    conn: &rusqlite::Connection,
    organization_id: &str,
    job_id: &str,
    now: &str,
) -> Result<Vec<ArtifactId>, PortError> {
    let mut stmt = conn
        .prepare(
            "SELECT artifact_id FROM job_artifact_refs \
             WHERE organization_id = ?1 AND job_id = ?2 AND expires_at > ?3 \
             ORDER BY created_at, artifact_id",
        )
        .map_err(backend)?;
    let rows = stmt
        .query_map(params![organization_id, job_id, now], |row| {
            row.get::<_, String>(0)
        })
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)?;
    Ok(rows.into_iter().map(ArtifactId::new).collect())
}

fn prune_expired_artifacts(conn: &rusqlite::Connection, now: &str) -> Result<(), PortError> {
    conn.execute(
        "DELETE FROM job_artifact_refs WHERE expires_at <= ?1",
        params![now],
    )
    .map(|_| ())
    .map_err(backend)
}

fn read_domain_results(
    conn: &rusqlite::Connection,
    organization_id: &str,
    job_id: &JobId,
) -> Result<Vec<datazen::jobs::domain::job::JobDomainResult>, PortError> {
    let mut stmt = conn
        .prepare(
            "SELECT result_json FROM job_domain_results \
             WHERE organization_id = ?1 AND job_id = ?2 ORDER BY stage_id",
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
        .map(|json| serde_json::from_str(&json).map_err(|_| backend("domain result decode failed")))
        .collect()
}
