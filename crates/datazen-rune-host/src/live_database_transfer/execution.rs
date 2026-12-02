use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::{HistoryService, MigrationRunRecord};
use datazen::migration::data_transfer::{
    DropCreateContext, ValueFormatter, column_ir_types_by_source,
    execute_transfer_data_with_write_observer,
    model::{TableExecutionOutcome as CoreOutcome, TableExecutionResult, TransferMode, WriteMode},
    source_schema_to_target_ir,
    structure::{DatabaseStructurePhase, execute_database_structure_plan},
};
use datazen_ui_api::{
    native_database_transfer::{Applied, Outcome, PlanRequest, TableResult},
    native_transfer::MigrationOperation,
};

use super::{
    Approved,
    plan::{self, Handles, Prepared, Sides},
};

pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    approved: Approved,
    cancelled: Arc<AtomicBool>,
) -> Result<Applied, String> {
    let sides = Sides::load(service, registry, &approved.request).await?;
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
        let mut record = start_record(&approved.request);
        history.save_migration_run(&record).await
            .map_err(|_| "Could not record the transfer run before writing.")?;
        let mut result = apply(&sides, &handles, prepared, cancelled).await;
        finish_record(&mut record, &result);
        result.history_saved = history.save_migration_run(&record).await.is_ok();
        if !result.history_saved {
            tracing::warn!(run_id = %record.id, "Could not save terminal native database transfer history");
        }
        Ok(result)
    }.await;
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
        let result = execute_transfer_data_with_write_observer(
            source,
            &handles.source,
            target,
            &handles.target,
            job,
            &prepared.inspected,
            &prepared.schemas,
            &formatter,
            drop_create.as_ref(),
            false,
            Some(cancelled.clone()),
            None,
            Some(&write_started),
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
            }
        })
        .collect();
    let cancelled = cancelled.load(Ordering::SeqCst);
    Applied {
        tables,
        rows_inserted: rows,
        cancelled,
        history_saved: false,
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
}
