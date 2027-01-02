use super::*;
use crate::jobs::job::JobDetails;
use crate::jobs::{JobResult, JobRuntimeRepository, RecoveryVerdict};
use crate::migration::data_transfer::job::derive_evidence;

#[derive(Clone, Copy)]
enum Fault {
    TargetSecondCommitUnknown,
    TargetSecondCommitUnknownUnchanged,
    SourceCloseBeforeWrite,
    OffsetCheckpointInvalidatedAfterKnownRollback,
    SourceCloseUnknown,
    EmptyTruncateUnknown,
    ConfirmedTargetRollback,
    None,
}

struct Receipt {
    handler: Arc<DataTransferHandler>,
    result: JobResult,
    details: JobDetails,
    checkpoint: Option<Checkpoint>,
    target: Arc<FakeDb>,
    source: Arc<FakeDb>,
}

async fn run_case(fault: Fault) -> Receipt {
    let mut source_schema = schema_with_snapshot(&["id", "name"]);
    if matches!(fault, Fault::OffsetCheckpointInvalidatedAfterKnownRollback) {
        source_schema.columns[0].data_type = "TEXT".into();
    }
    let mut target_schema = source_schema.clone();
    let source = Arc::new(FakeDb {
        rows: if matches!(fault, Fault::EmptyTruncateUnknown | Fault::SourceCloseBeforeWrite) {
            vec![]
        } else if matches!(fault, Fault::OffsetCheckpointInvalidatedAfterKnownRollback) {
            (1..=6).map(|id| vec![Some(Value::String(id.to_string())), Some(Value::String(format!("v{id}")))]).collect()
        } else {
            six_rows()
        },
        schema: source_schema.clone(),
        state: Mutex::new(State {
            commit_error_on_call: matches!(fault, Fault::SourceCloseUnknown | Fault::SourceCloseBeforeWrite).then_some(1),
            ..Default::default()
        }),
        commit_error_after_effect: false,
        slow: None,
    });
    if matches!(fault, Fault::ConfirmedTargetRollback) {
        target_schema.columns[0].is_auto_increment = true;
    }
    let target = Arc::new(FakeDb {
        rows: vec![],
        schema: target_schema.clone(),
        state: Mutex::new(State {
            commit_error_on_call: match fault {
                Fault::TargetSecondCommitUnknown | Fault::TargetSecondCommitUnknownUnchanged => Some(2),
                Fault::EmptyTruncateUnknown => Some(1),
                _ => None,
            },
            commit_error_without_effect: matches!(fault, Fault::TargetSecondCommitUnknownUnchanged),
            insert_error_on_call: matches!(fault, Fault::OffsetCheckpointInvalidatedAfterKnownRollback).then_some(2),
            identity_error: matches!(fault, Fault::ConfirmedTargetRollback),
            ..Default::default()
        }),
        commit_error_after_effect: false,
        slow: None,
    });
    let mut job = job_for_pipeline(2);
    job.options.stop_on_error = false;
    if matches!(fault, Fault::EmptyTruncateUnknown) {
        job.write_mode = WriteMode::TruncateInsert;
        job.options.confirmed_destructive = true;
    }
    let names = if matches!(
        fault,
        Fault::TargetSecondCommitUnknown | Fault::TargetSecondCommitUnknownUnchanged | Fault::SourceCloseUnknown | Fault::OffsetCheckpointInvalidatedAfterKnownRollback
    ) {
        vec!["a_first", "z_later"]
    } else {
        vec!["t"]
    };
    let mut inspected = Vec::new();
    let mut source_schemas = HashMap::new();
    let mut target_schemas = HashMap::new();
    job.tables = names
        .iter()
        .map(|name| {
            let mut mapping = job.tables[0].clone();
            mapping.source_table = (*name).into();
            mapping.target_table = (*name).into();
            let mut table = inspected_for(&["id", "name"]);
            table.source_table = (*name).into();
            table.target_table = (*name).into();
            inspected.push(table);
            let mut actual_source = source_schema.clone();
            actual_source.table_name = (*name).into();
            source_schemas.insert((*name).into(), actual_source);
            let mut actual_target = target_schema.clone();
            actual_target.table_name = (*name).into();
            target_schemas.insert((*name).into(), actual_target);
            mapping
        })
        .collect();
    let handler = Arc::new(DataTransferHandler::apply(
        TransferFreezeBody {
            job,
            mapping_fingerprint: "fixture-real-handler-mapping".into(),
            recovery_policy: if matches!(fault, Fault::EmptyTruncateUnknown | Fault::OffsetCheckpointInvalidatedAfterKnownRollback) {
                "forbidAutoResume"
            } else {
                "resumeAfterVerify"
            }
            .into(),
            has_structure_ir: false,
            stable_key_columns: vec![vec!["id".into()]; names.len()],
            snapshot_proven: true,
        },
        inspected,
        source_schemas,
        target_schemas,
        TransferEndpoints::Database {
            source_driver: source.clone(),
            source_handle: src_handle(),
            target_driver: target.clone(),
            target_handle: tgt_handle(),
            source_type: "postgresql".into(),
            target_type: "postgresql".into(),
        },
        None,
    ));
    let job_id = JobId::new("transfer-recovery-receipt-fixture");
    let clock = Arc::new(SharedClock::at("2026-01-01T00:00:00Z"));
    let repo = Arc::new(InMemoryJobRepository::new(clock.clone(), 300));
    repo.accept(
        &ctx(),
        job_definition(&job_id),
        &IdempotencyKey::new("transfer-recovery-receipt-fixture"),
    )
    .await
    .expect("accept one controlled actual transfer job");
    let ledger = Arc::new(Mutex::new(BudgetLedger::new(budget())));
    ledger.lock().unwrap().ensure_service(&conn());
    let mut handlers = HandlerRegistry::new();
    handlers.register(handler.clone());
    let runtime = JobRuntime::new(repo.clone(), Arc::new(handlers), ledger, clock, 0);
    let result = runtime
        .run(
            &ctx(),
            &job_id,
            &WorkerId::new("actual-transfer-fixture"),
            &endpoints(),
        )
        .await
        .expect("actual runtime and handler persisted receipts");
    let details = JobRuntimeRepository::get_details(repo.as_ref(), &ctx(), job_id.clone())
        .await
        .expect("read actual persisted job details");
    let checkpoint = repo.latest_checkpoint(&ctx(), &job_id);
    Receipt {
        handler,
        result,
        details,
        checkpoint,
        target,
        source,
    }
}

#[tokio::test]
async fn earlier_ack_cannot_verify_later_unknown_rows_in_recovery() {
    let actual = run_case(Fault::TargetSecondCommitUnknown).await;
    assert_eq!(actual.result.state, JobState::Failed);
    assert_eq!(actual.result.effect_outcome, EffectOutcome::Unknown);
    assert_eq!(actual.result.progress.committed.get(), 2);
    assert_eq!(actual.details.commit_boundaries.len(), 1);
    assert_eq!(
        actual.details.commit_boundaries[0].batch_id.as_deref(),
        Some("a_first#b0")
    );
    {
        let target = actual.target.state.lock().unwrap();
        assert_eq!(target.commit_calls, 2);
        assert_eq!(target.committed.len(), 2);
        assert_eq!(
            committed_two_column_rows(&target.committed),
            (1..=4)
                .map(|id| vec![Value::Integer(id), Value::String(format!("v{id}"))])
                .collect::<Vec<_>>(),
            "controlled second commit did take effect, but acknowledgement was lost"
        );
        assert_eq!(target.execute_calls, 2);
        assert!(target.write_sqls.iter().all(|sql| !sql.contains("z_later")));
    }
    assert!(actual
        .source
        .state
        .lock()
        .unwrap()
        .source_queries
        .iter()
        .all(|(sql, _)| !sql.contains("z_later")));
    let mut checkpoint = actual
        .checkpoint
        .expect("runtime persisted only the earlier acknowledged boundary");
    assert_eq!(checkpoint.committed.len(), 1);
    checkpoint.verification_evidence = derive_evidence(
        actual.handler.recovery_policy(),
        actual.handler.snapshot_proven(),
        actual.result.progress.unknown.get(),
        &actual.details.commit_boundaries,
    );
    let verdict = actual.handler.verify_recovery(&checkpoint);
    eprintln!("actual scope: committed={}, unknown={}, boundaries={:?}, evidence={:?}, verdict={verdict:?}",actual.result.progress.committed.get(),actual.result.progress.unknown.get(),checkpoint.committed.iter().map(|b|b.batch_id.as_deref()).collect::<Vec<_>>(),checkpoint.verification_evidence);
    assert_eq!(
        (
            actual.result.progress.unknown.get(),
            checkpoint.verification_evidence.iter().any(|e| e == "target-verified"),
            matches!(verdict, RecoveryVerdict::RequireManualReview { .. }),
        ),
        (2, false, true),
        "both attempted unknown rows need review; an earlier target ACK is not evidence for the later uncertain batch"
    );
}

#[tokio::test]
async fn source_cleanup_fence_is_durable_without_inventing_unknown_target_rows() {
    let actual = run_case(Fault::SourceCloseUnknown).await;
    assert_eq!(actual.result.state, JobState::Failed);
    assert_eq!(
        actual.result.effect_outcome,
        EffectOutcome::PartiallyApplied
    );
    assert_eq!(actual.result.progress.committed.get(), 6);
    assert_eq!(actual.result.progress.unknown.get(), 0);
    assert_eq!(actual.details.commit_boundaries.len(), 3);
    {
        let target = actual.target.state.lock().unwrap();
        assert_eq!(target.committed.len(), 3);
        assert_eq!(
            committed_two_column_rows(&target.committed),
            (1..=6)
                .map(|id| vec![Value::Integer(id), Value::String(format!("v{id}"))])
                .collect::<Vec<_>>()
        );
        assert_eq!((target.commit_calls, target.execute_calls), (3, 3));
    }
    assert!(actual
        .target
        .state
        .lock()
        .unwrap()
        .write_sqls
        .iter()
        .all(|sql| !sql.contains("z_later")));
    assert!(actual
        .source
        .state
        .lock()
        .unwrap()
        .source_queries
        .iter()
        .all(|(sql, _)| !sql.contains("z_later")));
    let mut checkpoint = actual
        .checkpoint
        .expect("runtime did retain known ACK receipts");
    checkpoint.verification_evidence = derive_evidence(
        actual.handler.recovery_policy(),
        actual.handler.snapshot_proven(),
        actual.result.progress.unknown.get(),
        &actual.details.commit_boundaries,
    );
    eprintln!("actual cleanup-fenced result effect={:?}, unknown={}, domain_results={:?}, bare-boundary-verdict={:?}",actual.result.effect_outcome,actual.result.progress.unknown.get(),actual.details.domain_results,actual.handler.verify_recovery(&checkpoint));
    assert!(actual.details.domain_results.iter().any(|r|
        r.stage_id.as_str() == "data"
        && r.result_code == "transferRecoveryFenced"
        && r.outcome_code == "requireManualReview"
    ), "the actual stage must persist the explicit recovery fence independently of confirmed row counts");
}

#[tokio::test]
async fn empty_truncate_unknown_has_no_invented_unknown_rows() {
    let actual = run_case(Fault::EmptyTruncateUnknown).await;
    assert_eq!(actual.result.state, JobState::Failed);
    assert_eq!(actual.result.effect_outcome, EffectOutcome::Unknown);
    assert!(actual.details.commit_boundaries.is_empty());
    assert_eq!(actual.result.progress.committed.get(), 0);
    assert_eq!(actual.result.progress.attempted.get(), 0);
    let target = actual.target.state.lock().unwrap();
    assert_eq!(target.execute_calls, 0);
    assert_eq!(target.commit_calls, 1);
    assert_eq!(target.write_sqls.len(), 1);
    eprintln!(
        "actual empty truncate unknown effect {:?}, attempted {}, unknown {}",
        actual.result.effect_outcome,
        actual.result.progress.attempted.get(),
        actual.result.progress.unknown.get()
    );
    assert_eq!(actual.result.progress.unknown.get(), 0, "an uncertain destructive effect without any attempted source row cannot fabricate a row count");
}

#[tokio::test]
async fn ordinary_confirmed_success_and_rollback_do_not_create_recovery_fences() {
    let success = run_case(Fault::None).await;
    assert_eq!(success.result.state, JobState::Succeeded);
    assert_eq!(success.result.effect_outcome, EffectOutcome::Completed);
    assert_eq!(success.result.progress.committed.get(), 6);
    assert_eq!(success.result.progress.unknown.get(), 0);
    assert_eq!(success.details.commit_boundaries.len(), 3);
    assert!(!success
        .details
        .domain_results
        .iter()
        .any(|r| r.result_code == "transferRecoveryFenced"));
    let rolled_back = run_case(Fault::ConfirmedTargetRollback).await;
    assert_eq!(rolled_back.result.state, JobState::Failed);
    assert_eq!(rolled_back.result.effect_outcome, EffectOutcome::RolledBack);
    assert_eq!(rolled_back.result.progress.committed.get(), 0);
    assert_eq!(rolled_back.result.progress.unknown.get(), 0);
    assert!(rolled_back.details.commit_boundaries.is_empty());
    assert!(!rolled_back
        .details
        .domain_results
        .iter()
        .any(|r| r.result_code == "transferRecoveryFenced"));
    let target = rolled_back.target.state.lock().unwrap();
    assert!(target.pending.is_empty() && target.committed.is_empty());
    assert_eq!((target.commit_calls, target.rollback_calls), (0, 1));
}

#[tokio::test]
async fn same_ack_loss_without_target_effect_preserves_only_the_prior_confirmed_batch() {
    let actual = run_case(Fault::TargetSecondCommitUnknownUnchanged).await;
    assert_eq!(actual.result.state, JobState::Failed);
    assert_eq!(actual.result.effect_outcome, EffectOutcome::Unknown);
    assert_eq!(actual.result.progress.attempted.get(), 4);
    assert_eq!(actual.result.progress.committed.get(), 2);
    assert_eq!(actual.result.progress.unknown.get(), 2);
    assert_eq!(actual.details.commit_boundaries.len(), 1);
    assert_eq!(actual.checkpoint.as_ref().unwrap().committed.len(), 1);
    assert!(actual.details.domain_results.iter().any(crate::migration::data_transfer::job::is_transfer_recovery_fenced));
    let target = actual.target.state.lock().unwrap();
    assert_eq!((target.execute_calls, target.commit_calls, target.rollback_calls), (2,2,0));
    assert_eq!(committed_two_column_rows(&target.committed), vec![
        vec![Value::Integer(1),Value::String("v1".into())],
        vec![Value::Integer(2),Value::String("v2".into())],
    ]);
    assert!(target.write_sqls.iter().all(|sql| !sql.contains("z_later")));
    assert!(actual.source.state.lock().unwrap().source_queries.iter().all(|(sql,_)| !sql.contains("z_later")));
}

#[tokio::test]
async fn zero_target_writes_with_unconfirmed_source_cleanup_still_persist_a_fence() {
    let actual = run_case(Fault::SourceCloseBeforeWrite).await;
    assert_eq!(actual.result.state, JobState::Failed);
    assert_eq!(actual.result.progress.attempted.get(), 0);
    assert_eq!(actual.result.progress.committed.get(), 0);
    assert_eq!(actual.result.progress.unknown.get(), 0);
    assert!(actual.details.commit_boundaries.is_empty());
    assert!(actual.details.domain_results.iter().any(crate::migration::data_transfer::job::is_transfer_recovery_fenced));
    assert_eq!(actual.target.state.lock().unwrap().execute_calls, 0);
}

#[tokio::test]
async fn eligible_handler_never_upgrades_restrictive_persisted_policy() {
    let actual = run_case(Fault::None).await;
    assert_eq!(actual.handler.recovery_policy(), "resumeAfterVerify");
    let mut checkpoint = actual.checkpoint.expect("known actual successful boundaries");
    checkpoint.verification_evidence = vec!["snapshot-proven".into()];
    for policy in ["requireManualReview", "unrecognized-policy", "forbidAutoResume"] {
        checkpoint.recovery_policy = policy.into();
        assert!(matches!(actual.handler.verify_recovery(&checkpoint),
            RecoveryVerdict::RequireManualReview {..} | RecoveryVerdict::Reject {..}));
    }
    checkpoint.recovery_policy = "resumeAfterVerify".into();
    assert!(matches!(actual.handler.verify_recovery(&checkpoint), RecoveryVerdict::ResumeAfterVerify {..}));
    checkpoint.verification_evidence.extend(["unknown-commit".into(), "target-verified".into(), "cleanup-unconfirmed".into()]);
    assert!(matches!(actual.handler.verify_recovery(&checkpoint), RecoveryVerdict::RequireManualReview {..}));
}

#[tokio::test]
async fn later_invalidated_checkpoint_rejection_retains_actual_prior_ack_and_fence() {
    let actual = run_case(Fault::OffsetCheckpointInvalidatedAfterKnownRollback).await;
    assert_eq!(actual.result.state, JobState::Failed);
    assert_eq!(actual.result.effect_outcome, EffectOutcome::PartiallyApplied);
    assert_eq!(actual.result.progress.attempted.get(), 4);
    assert_eq!(actual.result.progress.committed.get(), 2);
    assert_eq!(actual.result.progress.unknown.get(), 0);
    assert_eq!(actual.details.commit_boundaries.len(), 1);
    assert_eq!(actual.details.commit_boundaries[0].batch_id.as_deref(), Some("a_first#b0"));
    assert_eq!(actual.checkpoint.as_ref().unwrap().committed.len(), 1);
    assert!(actual.details.domain_results.iter().any(crate::migration::data_transfer::job::is_transfer_recovery_fenced));
    let target = actual.target.state.lock().unwrap();
    assert_eq!((target.execute_calls, target.commit_calls, target.rollback_calls), (2, 1, 1));
    assert_eq!(committed_two_column_rows(&target.committed), vec![
        vec![Value::String("1".into()), Value::String("v1".into())],
        vec![Value::String("2".into()), Value::String("v2".into())],
    ]);
    assert!(target.pending.is_empty());
    assert!(target.write_sqls.iter().all(|sql| !sql.contains("z_later")));
    let source = actual.source.state.lock().unwrap();
    assert!(source.source_queries.iter().all(|(sql, _)| sql.contains("OFFSET ") && !sql.contains("z_later")));
}

mod live_ack_pair;
