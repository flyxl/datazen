use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::migration_run::TransferRecoveryScope;
use datazen::history::{HistoryService, MigrationRunRecord};
use datazen::jobs::JobHost;
use datazen::migration::data_transfer::execute::TransferCommitJournal;
use datazen::migration::data_transfer::{
    column_ir_types_by_source, execute_transfer_data_with_progress,
    model::{TableExecutionOutcome as CoreOutcome, TableExecutionResult, TransferMode, WriteMode},
    source_schema_to_target_ir,
    structure::{execute_database_structure_plan, DatabaseStructurePhase},
    DropCreateContext, ValueFormatter,
};
use datazen_ui_api::{
    native_database_transfer::{Applied, Outcome, PlanRequest, TableResult, TransferProgress},
    native_transfer::MigrationOperation,
};

use super::{
    job_runtime,
    plan::{self, Handles, Prepared, Sides},
    recovery_target_digest, Approved,
};
use crate::history::UNCONFIRMED_TRANSFER_TARGET;

struct CommitJournal<'a> {
    history: &'a HistoryService,
    record: &'a mut MigrationRunRecord,
    ordinals: HashMap<String, usize>,
}

#[async_trait::async_trait]
impl TransferCommitJournal for CommitJournal<'_> {
    async fn record_before_commit(
        &mut self,
        source_table: &str,
        receipt: Option<String>,
    ) -> Result<(), String> {
        let failure = || "Could not record the transaction receipt before committing.".to_owned();
        let ordinal = self
            .ordinals
            .get(source_table)
            .copied()
            .ok_or_else(failure)?;
        if receipt.is_none()
            && self
                .record
                .transfer_recovery_scope
                .as_ref()
                .is_some_and(|scope| !scope.journals_all_commits)
        {
            return Ok(());
        }
        self.record
            .transfer_recovery_scope
            .as_mut()
            .ok_or_else(failure)?
            .receipts
            .push((ordinal, receipt));
        if self.history.save_migration_run(self.record).await.is_err() {
            if let Some(scope) = self.record.transfer_recovery_scope.as_mut() {
                scope.receipts.pop();
            }
            return Err(failure());
        }
        Ok(())
    }
}

pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    jobs: &JobHost,
    approved: Approved,
    cancelled: Arc<AtomicBool>,
) -> Result<Applied, String> {
    let sides = Sides::load(service, registry, &approved.request).await?;
    let source_type = sides.source_driver().driver_type();
    let target_type = sides.target_driver().driver_type();
    let can_run_durable_job = approved.recovery.is_none()
        && datazen::migration::data_transfer::resume::supports_chunk_driver(&source_type)
        && datazen::migration::data_transfer::resume::supports_chunk_driver(&target_type);
    if !can_run_durable_job {
        return run_legacy(service, registry, history, sides, approved, cancelled).await;
    }
    run_durable(service, registry, history, jobs, sides, approved, cancelled).await
}

async fn run_legacy(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    sides: Sides,
    approved: Approved,
    cancelled: Arc<AtomicBool>,
) -> Result<Applied, String> {
    let read_handles = sides.open(&approved.request, false).await?;
    let read_plan = plan::prepare(&sides, &read_handles, &approved.request).await;
    read_handles.close(&sides).await;
    verify(read_plan, &approved)?;
    if cancelled.load(Ordering::SeqCst) {
        return Err("The transfer was cancelled before any target write.".into());
    }

    let sides = Sides::load(service, registry, &approved.request).await?;
    let handles = sides.open(&approved.request, true).await?;
    let result = async {
        let prepared = verify(plan::prepare(&sides, &handles, &approved.request).await, &approved)?;
        if let Some((previous, expected)) = &approved.recovery {
            let (message, remaining) = super::recovery::inspect(&sides, &handles.target, previous).await;
            if remaining.as_ref() != Some(expected) || cancelled.load(Ordering::SeqCst) {
                return Err(message);
            }
        }
        let mut record = start_record(&approved.request);
        let endpoint = sides.target_endpoint(&handles.target);
        let insert_plan = super::recovery::insert_plan(&prepared, &approved.request)?;
        record.transfer_recovery_scope = Some(TransferRecoveryScope {
            database: endpoint.database,
            schema: endpoint.schema,
            unknown_tables: prepared.job.tables.iter().enumerate()
                .map(|(index, table)| (index + 1, table.target_table.clone()))
                .collect(),
            receipts: Vec::new(),
            journals_all_commits: cfg!(unix) && insert_plan.is_some()
                && prepared.local_transactional_targets
                && sides.target_driver().transfer_inserts_require_commit(),
            not_started: Vec::new(),
            writer_epoch: crate::profile_archive::process_writer_epoch().map(str::to_owned),
            insert_plan,
            recovery_of: approved.recovery.as_ref().map(|(previous, _)| previous.id.clone()),
        });
        let ordinals = prepared.job.tables.iter().enumerate()
            .map(|(index, table)| (table.source_table.clone(), index + 1))
            .collect();
        history.save_migration_run(&record).await
            .map_err(|error| {
                if error.message == UNCONFIRMED_TRANSFER_TARGET {
                    UNCONFIRMED_TRANSFER_TARGET
                } else {
                    "Could not record the transfer run before writing."
                }
            })?;
        let mut journal = CommitJournal { history, record: &mut record, ordinals };
        let mut result = apply(&sides, &handles, prepared, cancelled, &mut journal).await;
        finish_record(&mut record, &result);
        if record.outcome == "unknown" {
            if let Some(scope) = record.transfer_recovery_scope.as_mut() {
                if scope.insert_plan.is_some() {
                    scope.not_started = result.tables.iter().enumerate()
                        .filter_map(|(index, table)| (table.outcome == Outcome::NotStarted).then_some(index + 1))
                        .collect();
                }
                scope.unknown_tables.retain(|(ordinal, _)| result.tables.get(ordinal - 1)
                    .is_some_and(|table| table.outcome == Outcome::Unknown));
            }
        } else if approved.recovery.is_none() {
            record.transfer_recovery_scope = None;
        }
        if history.save_migration_run(&record).await.is_ok() {
            result.history_run_id = Some(record.id);
        } else {
            tracing::warn!(run_id = %record.id, "Could not save terminal native database transfer history");
        }
        Ok(result)
    }.await;
    handles.close(&sides).await;
    result
}

async fn run_durable(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    jobs: &JobHost,
    sides: Sides,
    approved: Approved,
    cancelled: Arc<AtomicBool>,
) -> Result<Applied, String> {
    let read_handles = sides.open(&approved.request, false).await?;
    let read_plan = plan::prepare(&sides, &read_handles, &approved.request).await;
    read_handles.close(&sides).await;
    verify(read_plan, &approved)?;
    if cancelled.load(Ordering::Acquire) {
        return Err("The transfer was cancelled before any target write.".into());
    }

    let sides = Sides::load(service, registry, &approved.request).await?;
    let handles = sides.open(&approved.request, true).await?;
    let result = async {
        let prepared = verify(plan::prepare(&sides, &handles, &approved.request).await, &approved)?;
        let (details, replayed) = job_runtime::apply(
            jobs,
            &sides,
            &handles,
            prepared,
            &approved.token,
            &cancelled,
        )
        .await?;
        let job = job_runtime::project(&details, replayed);
        let mut record = start_record(&approved.request);
        finish_job_record(&mut record, &job, &approved.request);
        let history_run_id = if history.save_migration_run(&record).await.is_ok() {
            Some(record.id)
        } else {
            tracing::warn!(run_id = %record.id, job_id = %job.job_id, "Could not save terminal Native Data Transfer history");
            None
        };
        let progress = job.progress.clone();
        Ok(Applied {
            tables: Vec::new(),
            rows_inserted: progress.committed,
            cancelled: job.state == datazen_ui_api::native_database_transfer::TransferJobState::Cancelled,
            history_run_id,
            progress,
            job: Some(job),
        })
    }
    .await;
    handles.close(&sides).await;
    result
}

fn verify(prepared: Result<Prepared, String>, approved: &Approved) -> Result<Prepared, String> {
    let prepared = prepared?;
    if prepared.fingerprint != approved.fingerprint {
        return Err("The source or target structure changed. Review the transfer again.".into());
    }
    Ok(prepared)
}

async fn apply(
    sides: &Sides,
    handles: &Handles,
    prepared: Prepared,
    cancelled: Arc<AtomicBool>,
    journal: &mut dyn TransferCommitJournal,
) -> Applied {
    let target = sides.target_driver();
    let source = sides.source_driver();
    let job = &prepared.job;
    let write_started = AtomicBool::new(false);
    let selected: HashSet<_> = job
        .tables
        .iter()
        .map(|table| table.source_table.clone())
        .collect();
    let mut results = execute_database_structure_plan(
        target,
        &handles.target,
        &prepared.preview.ddl,
        &selected,
        if job.mode == TransferMode::Structure {
            DatabaseStructurePhase::All
        } else {
            DatabaseStructurePhase::Prepare
        },
        Some(cancelled.clone()),
        Some(&write_started),
    )
    .await;

    let preparation_succeeded = results.iter().all(|result| result.success);
    let needs_data = job.mode != TransferMode::Structure;
    let mut rows = 0;
    let mut confirmed_data = HashMap::new();
    let mut progress = datazen::jobs::job::JobProgress::default();
    if needs_data && preparation_succeeded && !cancelled.load(Ordering::SeqCst) {
        let ir_types = if prepared.direct {
            HashMap::new()
        } else {
            prepared
                .schemas
                .iter()
                .map(|(table, schema)| {
                    let ir = source_schema_to_target_ir(
                        prepared.source_adapter.as_ref(),
                        schema,
                        None,
                        table,
                    );
                    (table.clone(), column_ir_types_by_source(&ir))
                })
                .collect()
        };
        let formatter = if prepared.direct {
            ValueFormatter::SameFamily
        } else {
            ValueFormatter::Ir {
                tgt_adapter: prepared.target_adapter.as_ref(),
                source_column_ir_types: &ir_types,
            }
        };
        let drop_create =
            (job.write_mode == WriteMode::DropCreateInsert).then_some(DropCreateContext {
                src_adapter: prepared.source_adapter.as_ref(),
                tgt_adapter: prepared.target_adapter.as_ref(),
                src_driver: source,
                src_handle: &handles.source,
                tgt_driver: target,
                tgt_handle: &handles.target,
                source_schemas: &prepared.schemas,
                structure_precreated: true,
            });
        let result = execute_transfer_data_with_progress(
            source,
            &handles.source,
            target,
            &handles.target,
            job,
            &prepared.inspected,
            &prepared.schemas,
            &formatter,
            drop_create.as_ref(),
            cancelled.clone(),
            &write_started,
            &mut progress,
            journal,
        )
        .await;
        match result {
            Ok(result) => {
                rows = result.rows_inserted;
                let all_data_committed = !result.cancelled
                    && !result.partial
                    && result.tables.len() == job.tables.len()
                    && result.tables.iter().all(|table| table.success);
                let returned: HashSet<_> = result
                    .tables
                    .iter()
                    .map(|table| table.source_table.clone())
                    .collect();
                confirmed_data.extend(result.tables.iter().filter_map(|table| {
                    if table.outcome == Some(CoreOutcome::Committed) {
                        table
                            .rows_inserted
                            .map(|rows| (table.source_table.clone(), rows))
                    } else {
                        None
                    }
                }));
                results.extend(result.tables);
                for table in job
                    .tables
                    .iter()
                    .filter(|table| !returned.contains(&table.source_table))
                {
                    results.push(TableExecutionResult::database(
                        &table.source_table,
                        &table.target_table,
                        Some(0),
                        CoreOutcome::NotStarted,
                        None,
                    ));
                }
                if all_data_committed {
                    results.extend(
                        execute_database_structure_plan(
                            target,
                            &handles.target,
                            &prepared.preview.ddl,
                            &selected,
                            DatabaseStructurePhase::ForeignKeys,
                            Some(cancelled.clone()),
                            Some(&write_started),
                        )
                        .await,
                    );
                }
            }
            Err(_) => {
                // A top-level worker error does not disclose per-write evidence.
                for table in &job.tables {
                    results.push(TableExecutionResult::database(
                        &table.source_table,
                        &table.target_table,
                        None,
                        if write_started.load(Ordering::SeqCst) {
                            CoreOutcome::Unknown
                        } else {
                            CoreOutcome::NotStarted
                        },
                        None,
                    ));
                }
            }
        }
    } else if needs_data {
        for table in &job.tables {
            results.push(TableExecutionResult::database(
                &table.source_table,
                &table.target_table,
                Some(0),
                CoreOutcome::NotStarted,
                None,
            ));
        }
    }

    let mut by_table = HashMap::<&str, Vec<&TableExecutionResult>>::new();
    for result in &results {
        by_table
            .entry(&result.source_table)
            .or_default()
            .push(result);
    }
    let tables = job
        .tables
        .iter()
        .map(|table| {
            let evidence = by_table
                .get(table.source_table.as_str())
                .map(Vec::as_slice)
                .unwrap_or_default();
            let deferred_fk = job.mode == TransferMode::StructureAndData
                && prepared.preview.ddl.iter().any(|item| {
                    item.source_table == table.source_table
                        && item.kind
                            == datazen::migration::data_transfer::DdlPreviewKind::ForeignKey
                });
            let full_plan = !deferred_fk
                || evidence.len()
                    == 1 + prepared
                        .preview
                        .ddl
                        .iter()
                        .filter(|item| item.source_table == table.source_table)
                        .count();
            let (outcome, rows_inserted) = merge(evidence, full_plan);
            TableResult {
                source: table.source_table.clone(),
                target: table.target_table.clone(),
                rows_inserted,
                outcome,
                confirmed_data_rows: confirmed_data.get(&table.source_table).copied(),
            }
        })
        .collect();
    let cancelled = cancelled.load(Ordering::SeqCst);
    Applied {
        tables,
        rows_inserted: rows,
        cancelled,
        history_run_id: None,
        progress: TransferProgress {
            read: progress.read.get(),
            converted: progress.converted.get(),
            attempted: progress.attempted.get(),
            committed: progress.committed.get(),
            unknown: progress.unknown.get(),
        },
        job: None,
    }
}

fn merge(evidence: &[&TableExecutionResult], full_plan: bool) -> (Outcome, Option<u64>) {
    if evidence
        .iter()
        .any(|item| matches!(item.outcome, None | Some(CoreOutcome::Unknown)))
    {
        return (Outcome::Unknown, None);
    }
    let rows = evidence.iter().filter_map(|item| item.rows_inserted).sum();
    let committed = evidence
        .iter()
        .any(|item| item.outcome == Some(CoreOutcome::Committed));
    let outcome = if committed && full_plan && evidence.iter().all(|item| item.success) {
        Outcome::Committed
    } else if committed
        || evidence
            .iter()
            .any(|item| item.outcome == Some(CoreOutcome::PartiallyApplied))
    {
        Outcome::PartiallyApplied
    } else if evidence
        .iter()
        .any(|item| item.outcome == Some(CoreOutcome::RolledBack))
    {
        Outcome::RolledBack
    } else {
        Outcome::NotStarted
    };
    (outcome, Some(rows))
}

fn start_record(request: &PlanRequest) -> MigrationRunRecord {
    MigrationRunRecord {
        id: uuid::Uuid::new_v4().to_string(),
        operation: MigrationOperation::DataTransfer.as_str().into(),
        status: "running".into(),
        outcome: "pending".into(),
        phase: "execute".into(),
        profile_id: None,
        profile_revision: None,
        source_connection_id: Some(request.source.connection_id.clone()),
        target_connection_id: Some(request.target.connection_id.clone()),
        started_at: chrono::Utc::now().to_rfc3339(),
        finished_at: None,
        selected_count: request.tables.len() as u64,
        committed_count: 0,
        failed_count: 0,
        conflict_count: 0,
        cancelled: false,
        rollback_outcome: "notStarted".into(),
        error_summary: None,
        confirmed_data_rows: Vec::new(),
        recovery_target_digest: Some(recovery_target_digest(&request.target)),
        transfer_recovery_scope: None,
    }
}

fn finish_record(record: &mut MigrationRunRecord, result: &Applied) {
    let count = |outcome| {
        result
            .tables
            .iter()
            .filter(|table| table.outcome == outcome)
            .count() as u64
    };
    let committed = count(Outcome::Committed);
    let unknown = count(Outcome::Unknown);
    let partial = count(Outcome::PartiallyApplied);
    let rolled_back = count(Outcome::RolledBack);
    let not_started = count(Outcome::NotStarted);
    let (outcome, rollback) = if unknown != 0 {
        record.error_summary = Some(
            "Transfer outcome could not be confirmed. Check the target before trying again.".into(),
        );
        ("unknown", "unknown")
    } else if partial != 0 || (committed != 0 && committed < record.selected_count) {
        ("partially_applied", "partiallyApplied")
    } else if committed == record.selected_count {
        ("success", "notRequired")
    } else if rolled_back != 0 {
        ("rolled_back", "rolledBack")
    } else {
        ("not_started", "notStarted")
    };
    record.status = match (outcome, result.cancelled) {
        ("success", _) => "completed",
        ("unknown", _) => "failed",
        (_, true) => "cancelled",
        _ => "failed",
    }
    .into();
    record.outcome = outcome.into();
    record.rollback_outcome = rollback.into();
    record.phase = "finished".into();
    record.finished_at = Some(chrono::Utc::now().to_rfc3339());
    record.cancelled = result.cancelled && outcome != "success";
    record.committed_count = committed;
    record.failed_count = partial + rolled_back + not_started;
    if result
        .tables
        .iter()
        .any(|table| table.confirmed_data_rows.is_some())
    {
        record.confirmed_data_rows = result
            .tables
            .iter()
            .map(|table| table.confirmed_data_rows)
            .collect();
    }
}

fn finish_job_record(
    record: &mut MigrationRunRecord,
    job: &datazen_ui_api::native_database_transfer::TransferJobDetails,
    request: &PlanRequest,
) {
    use datazen_ui_api::native_database_transfer::TransferJobState;

    let selected = request.tables.len() as u64;
    let committed_sources = request
        .tables
        .iter()
        .filter(|table| {
            job.commit_boundaries.iter().any(|boundary| {
                boundary.batch_id.as_deref().is_some_and(|batch| {
                    batch
                        .strip_prefix(&table.source_table)
                        .is_some_and(|suffix| suffix.starts_with('#'))
                })
            })
        })
        .count() as u64;
    let confirmed = committed_sources.min(selected);
    let (outcome, rollback) = match job.effect_outcome.as_str() {
        "completed" => ("success", "notRequired"),
        "partiallyApplied" => ("partially_applied", "partiallyApplied"),
        "rolledBack" => ("rolled_back", "rolledBack"),
        "notStarted" => ("not_started", "notStarted"),
        _ => ("unknown", "unknown"),
    };
    record.status = match job.state {
        TransferJobState::Succeeded => "completed",
        TransferJobState::Failed => "failed",
        TransferJobState::Cancelled => "cancelled",
        TransferJobState::Queued | TransferJobState::Running => "pending",
    }
    .into();
    record.outcome = outcome.into();
    record.phase = "finished".into();
    record.finished_at = Some(chrono::Utc::now().to_rfc3339());
    record.cancelled = job.state == TransferJobState::Cancelled;
    record.committed_count = if outcome == "success" {
        selected
    } else {
        confirmed
    };
    record.failed_count = if outcome == "success" {
        0
    } else {
        selected.saturating_sub(confirmed)
    };
    record.rollback_outcome = rollback.into();
    record.error_summary = job.error.clone().or_else(|| {
        (outcome == "unknown").then(|| {
            "Transfer outcome could not be confirmed. Check the target before trying again.".into()
        })
    });
    record.transfer_recovery_scope = None;
}
