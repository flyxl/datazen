//! Read-only job/stage projections and row codecs. Keep the persisted column
//! order and conversion in one module shared by admissions, claims, and recovery.

use super::results::read_artifact_refs;
use super::{backend, lock, JobDbRow, JobRowCore, ServerJobs, CLAIM_COLUMNS, JOB_COLUMNS};
use datazen::execution::domain::EffectOutcome;
use datazen::jobs::domain::job::{
    JobDefinition, JobFilter, JobProgress, JobRecord, JobState, JobView, StageRecord,
};
use datazen::shared::context::{OwnerRef, RequestContext};
use datazen::shared::error::PortError;
use datazen::shared::id::{
    ArtifactId, ExecutionId, JobId, JobStateVersion, OrganizationId, StageId, Timestamp, WorkerId,
};
use rusqlite::{params, OptionalExtension, Row};

const STAGE_COLUMNS: &str =
    "stage_id, kind, claimed_by, execution_ids_json, started_at, finished_at";

impl ServerJobs {
    /// 按 `(organization_id, job_id)` 读一行（含阶段）。跨组织读取天然落空。
    pub(super) fn sync_get(
        conn: &rusqlite::Connection,
        organization_id: &str,
        job_id: &str,
        now: &str,
    ) -> Result<Option<JobRecord>, PortError> {
        match Self::sync_get_db_row(conn, organization_id, job_id)? {
            None => Ok(None),
            Some(mut row) => {
                row.record.stages = row.core.stages(conn)?;
                row.record.view.artifact_ids =
                    read_artifact_refs(conn, organization_id, job_id, now)?;
                Ok(Some(row.record))
            }
        }
    }

    pub(super) fn sync_get_db_row(
        conn: &rusqlite::Connection,
        organization_id: &str,
        job_id: &str,
    ) -> Result<Option<JobDbRow>, PortError> {
        conn.query_row(
            &format!(
                "SELECT {JOB_COLUMNS}, {CLAIM_COLUMNS} FROM jobs
                 WHERE organization_id = ?1 AND job_id = ?2"
            ),
            params![organization_id, job_id],
            db_row_from_row,
        )
        .optional()
        .map_err(backend)
    }

    pub(super) fn sync_list(
        &self,
        ctx: &RequestContext,
        filter: JobFilter,
    ) -> Result<Vec<JobRecord>, PortError> {
        // 列举必须按组织隔离：filter 与 ctx 的组织不一致 → 空（CM-05）。
        if filter.organization_id != ctx.organization_id {
            return Ok(vec![]);
        }
        let organization_id = ctx.organization_id.as_str().to_string();
        let conn = lock(&self.store)?;

        let mut sql =
            format!("SELECT {JOB_COLUMNS}, {CLAIM_COLUMNS} FROM jobs WHERE organization_id = ?1");
        let mut bind: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(organization_id.clone())];
        if !filter.states.is_empty() {
            let placeholders = (0..filter.states.len())
                .map(|index| format!("?{}", bind.len() + 1 + index))
                .collect::<Vec<_>>()
                .join(", ");
            sql.push_str(&format!(" AND state IN ({placeholders})"));
            for state in &filter.states {
                bind.push(Box::new(state_name(*state).to_string()));
            }
        }
        if let Some(owner) = &filter.owner {
            let owner_json =
                serde_json::to_string(owner).map_err(|_| backend("owner serialization failed"))?;
            let index = bind.len() + 1;
            sql.push_str(&format!(" AND owner_json = ?{index}"));
            bind.push(Box::new(owner_json));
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
}

impl JobRowCore {
    /// 该 job 的阶段列表（按插入序，`rowid` 承载内存实现的 `Vec` 顺序）。
    pub(super) fn stages(
        &self,
        conn: &rusqlite::Connection,
    ) -> Result<Vec<StageRecord>, PortError> {
        stages_from_db(conn, &self.organization_id, &self.job_id)
    }
}

pub(super) fn state_name(state: JobState) -> &'static str {
    match state {
        JobState::Queued => "queued",
        JobState::Running => "running",
        JobState::Succeeded => "succeeded",
        JobState::Failed => "failed",
        JobState::Cancelled => "cancelled",
    }
}

fn state_from_name(name: &str) -> Option<JobState> {
    match name {
        "queued" => Some(JobState::Queued),
        "running" => Some(JobState::Running),
        "succeeded" => Some(JobState::Succeeded),
        "failed" => Some(JobState::Failed),
        "cancelled" => Some(JobState::Cancelled),
        _ => None,
    }
}

/// 列 0..=16 是端口投影（`record_from_row`），列 17..=21 是 claim 核心列。
pub(super) fn db_row_from_row(row: &Row<'_>) -> rusqlite::Result<JobDbRow> {
    let record = record_from_row(row)?;
    let core = JobRowCore {
        organization_id: record.definition.organization_id.as_str().to_string(),
        job_id: record.view.job_id.as_str().to_string(),
        worker_id: row.get(17)?,
        claim_stage_id: row.get(18)?,
        claimed_at: row.get(19)?,
        claim_expires_at: row.get(20)?,
        claim_generation: row.get(21)?,
    };
    Ok(JobDbRow { record, core })
}

fn record_from_row(row: &Row<'_>) -> rusqlite::Result<JobRecord> {
    let organization_id: String = row.get(0)?;
    let job_id: String = row.get(1)?;
    let kind: String = row.get(2)?;
    let state_name: String = row.get(3)?;
    let state_version: i64 = row.get(4)?;
    let stage: Option<String> = row.get(5)?;
    let owner_json: String = row.get(6)?;
    let payload_json: String = row.get(7)?;
    let created_at: String = row.get(8)?;
    let updated_at: String = row.get(9)?;
    let execution_ids_json: String = row.get(10)?;
    let artifact_ids_json: String = row.get(11)?;
    let effect_outcome: Option<String> = row.get(12)?;
    let cancel_requested: i64 = row.get(13)?;
    let pending_verification_reason: Option<String> = row.get(14)?;
    let error: Option<String> = row.get(15)?;
    let progress_json: String = row.get(16)?;

    let invalid = |column: usize, name: &str| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                name.to_string(),
            )),
        )
    };

    let state = state_from_name(&state_name).ok_or_else(|| invalid(3, "job state"))?;
    let owner: OwnerRef =
        serde_json::from_str(&owner_json).map_err(|_| invalid(6, "owner json"))?;
    let payload: serde_json::Value =
        serde_json::from_str(&payload_json).map_err(|_| invalid(7, "payload json"))?;
    let execution_ids: Vec<ExecutionId> =
        serde_json::from_str(&execution_ids_json).map_err(|_| invalid(10, "execution ids"))?;
    let artifact_ids: Vec<ArtifactId> =
        serde_json::from_str(&artifact_ids_json).map_err(|_| invalid(11, "artifact ids"))?;
    // EffectOutcome 是 camelCase 单元枚举（"notStarted"/"completed"/…）：
    // 列存变体名，读取时按 JSON 字符串字面量还原。
    let effect_outcome = match effect_outcome.as_deref() {
        None => None,
        Some(name) => Some(
            serde_json::from_str::<EffectOutcome>(&format!("\"{name}\""))
                .map_err(|_| invalid(12, "effect outcome"))?,
        ),
    };
    let progress: JobProgress =
        serde_json::from_str(&progress_json).map_err(|_| invalid(16, "progress"))?;

    Ok(JobRecord {
        view: JobView {
            job_id: JobId::new(&job_id),
            kind: kind.clone(),
            state,
            stage,
            execution_ids,
            artifact_ids,
            created_at: Timestamp::new(&created_at),
            updated_at: Timestamp::new(&updated_at),
            effect_outcome,
            cancel_requested: cancel_requested != 0,
            pending_verification_reason,
            error,
            progress,
        },
        definition: JobDefinition {
            job_id: JobId::new(&job_id),
            organization_id: OrganizationId::new(&organization_id),
            kind,
            owner,
            payload,
            created_at: Timestamp::new(&created_at),
        },
        stages: Vec::new(),
        state_version: JobStateVersion::new(state_version as u64),
    })
}

fn stages_from_db(
    conn: &rusqlite::Connection,
    organization_id: &str,
    job_id: &str,
) -> Result<Vec<StageRecord>, PortError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {STAGE_COLUMNS} FROM job_stages
             WHERE organization_id = ?1 AND job_id = ?2 ORDER BY rowid"
        ))
        .map_err(backend)?;
    let rows = stmt
        .query_map(params![organization_id, job_id], |row| {
            let stage_id: String = row.get(0)?;
            let kind: String = row.get(1)?;
            let claimed_by: Option<String> = row.get(2)?;
            let execution_ids_json: String = row.get(3)?;
            let started_at: Option<String> = row.get(4)?;
            let finished_at: Option<String> = row.get(5)?;
            let execution_ids: Vec<ExecutionId> = serde_json::from_str(&execution_ids_json)
                .map_err(|_| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "stage execution ids",
                        )),
                    )
                })?;
            Ok(StageRecord {
                job_id: JobId::new(job_id),
                stage_id: StageId::new(&stage_id),
                kind,
                claimed_by: claimed_by.map(WorkerId::new),
                execution_ids,
                started_at: started_at.map(|ts| Timestamp::new(&ts)),
                finished_at: finished_at.map(|ts| Timestamp::new(&ts)),
            })
        })
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)?;
    Ok(rows)
}
