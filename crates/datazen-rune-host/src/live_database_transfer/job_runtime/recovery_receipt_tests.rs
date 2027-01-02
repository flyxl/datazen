use super::*;
use datazen::{
    execution::runtime::budget::{BudgetConfig, BudgetLedger},
    jobs::{JobClock, SystemJobClock},
    migration::data_transfer::model::{
        ColumnMapping, Endpoint, TableInspectResult, TableMapping, TableMappingStatus, TransferJob,
        TransferOptions, WriteMode,
    },
    shared::id::ConnectionId,
};
use datazen_driver_api::{
    mock_driver::{MockDriver, MockDriverOptions},
    ColumnSchema, ConnectionConfig, DatabaseDriver, IndexInfo, TableOptions, TableSchema, Value,
};
use std::{collections::HashMap, path::Path, sync::Mutex};

#[derive(Clone, Copy)]
enum Fault {
    UnknownTargetCommit,
    UnknownSourceClose,
    ConfirmedTargetRollback,
    ConfirmedSuccess,
    EmptyTruncateUnknown,
}

fn jobs_at(path: &Path) -> JobHost {
    let clock: Arc<dyn JobClock> = Arc::new(SystemJobClock);
    let repo = datazen_local_jobs::SqliteJobRepository::open(path, clock.clone(), 300).unwrap();
    JobHost::new(
        Arc::new(repo),
        Arc::new(Mutex::new(BudgetLedger::new(BudgetConfig::team_default()))),
        clock,
    )
}

fn fixture_config(id: &str) -> ConnectionConfig {
    serde_json::from_value(serde_json::json!({
        "id":id,"name":id,"databaseType":"postgresql","database":id
    }))
    .unwrap()
}

fn schema(table: &str) -> TableSchema {
    TableSchema {
        table_name: table.into(),
        columns: ["id", "name"]
            .iter()
            .map(|name| ColumnSchema {
                name: (*name).into(),
                data_type: if *name == "id" { "INTEGER" } else { "TEXT" }.into(),
                nullable: *name != "id",
                default_value: None,
                comment: None,
                is_primary_key: *name == "id",
                is_auto_increment: false,
            })
            .collect(),
        primary_keys: vec!["id".into()],
        indexes: vec![IndexInfo {
            name: "PRIMARY".into(),
            columns: vec!["id".into()],
            is_unique: true,
            is_primary: true,
            index_type: "BTREE".into(),
        }],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: TableOptions {
            supports_consistent_snapshot: Some(true),
            ..Default::default()
        },
    }
}

async fn run(fault: Fault) -> (JobDetails, JobDetails, u32) {
    let first_schema = schema("a_first");
    let empty_truncate = matches!(fault, Fault::EmptyTruncateUnknown);
    let recovery_policy = if empty_truncate { "forbidAutoResume" } else { "resumeAfterVerify" };
    let source = MockDriver::new(
        "postgresql",
        MockDriverOptions {
            columns: first_schema.columns.clone(),
            primary_keys: first_schema.primary_keys.clone(),
            table_schema: Some(first_schema.clone()),
            query_rows: if empty_truncate {
                Vec::new()
            } else {
                vec![
                    vec![Some(Value::Integer(1)), Some(Value::String("one".into()))],
                    vec![Some(Value::Integer(2)), Some(Value::String("two".into()))],
                ]
            },
            empty_keyset_after_cursor: true,
            parameterized_writes: true,
            commit_error_on_call: matches!(fault, Fault::UnknownSourceClose).then_some(1),
            commit_error_after_effect: true,
            ..Default::default()
        },
    );
    let target = MockDriver::new(
        "postgresql",
        MockDriverOptions {
            columns: first_schema.columns.clone(),
            primary_keys: first_schema.primary_keys.clone(),
            table_schema: Some(first_schema.clone()),
            execute_rows_affected: 2,
            parameterized_writes: true,
            commit_error_on_call: match fault {
                Fault::EmptyTruncateUnknown => Some(1),
                Fault::UnknownTargetCommit => Some(2),
                _ => None,
            },
            commit_error_after_effect: true,
            execute_with_params_error: matches!(fault, Fault::ConfirmedTargetRollback)
                .then(|| "controlled write refusal".into()),
            ..Default::default()
        },
    );
    let source_handle = source
        .connect(&fixture_config("fixture-source"))
        .await
        .unwrap();
    let target_handle = target
        .connect(&fixture_config("fixture-target"))
        .await
        .unwrap();
    let names = if matches!(
        fault,
        Fault::ConfirmedTargetRollback | Fault::ConfirmedSuccess | Fault::EmptyTruncateUnknown
    ) {
        vec!["a_first"]
    } else {
        vec!["a_first", "b_second", "z_later"]
    };
    let columns: Vec<_> = ["id", "name"]
        .iter()
        .map(|name| ColumnMapping {
            source_column: (*name).into(),
            target_column: (*name).into(),
            skip: false,
            target_native_type: None,
        })
        .collect();
    let mut mappings = Vec::new();
    let mut inspected = Vec::new();
    let mut schemas = HashMap::new();
    for name in &names {
        mappings.push(TableMapping {
            source_table: (*name).into(),
            target_table: (*name).into(),
            create_new: false,
            enabled: true,
            column_mappings: columns.clone(),
            ddl_override: None,
            source_filter: None,
            recordset: None,
        });
        inspected.push(TableInspectResult {
            source_table: (*name).into(),
            target_table: (*name).into(),
            status: TableMappingStatus::Matched,
            create_new: false,
            enabled: true,
            column_mappings: columns.clone(),
            source_columns: vec!["id".into(), "name".into()],
            source_primary_keys: vec!["id".into()],
            target_columns: vec!["id".into(), "name".into()],
            source_column_types: HashMap::new(),
            target_column_types: HashMap::new(),
            incompatible_reason: None,
            source_row_count: Some(if empty_truncate { 0 } else { 2 }),
            recordset: None,
        });
        schemas.insert((*name).into(), schema(name));
    }
    let handler = Arc::new(DataTransferHandler::apply(
        TransferFreezeBody {
            job: TransferJob {
                source: Endpoint {
                    db_session_id: "fixture-source".into(),
                    database: "fixture-source".into(),
                    schema: None,
                },
                target: Some(Endpoint {
                    db_session_id: "fixture-target".into(),
                    database: "fixture-target".into(),
                    schema: None,
                }),
                sql_file_target: None,
                mode: TransferMode::Data,
                write_mode: if empty_truncate { WriteMode::TruncateInsert } else { WriteMode::Insert },
                tables: mappings,
                options: TransferOptions {
                    batch_size: 2,
                    stop_on_error: matches!(fault, Fault::ConfirmedTargetRollback),
                    confirmed_destructive: empty_truncate,
                    use_target_default_collation: false,
                },
            },
            mapping_fingerprint: "fixture-mapping".into(),
            recovery_policy: recovery_policy.into(),
            has_structure_ir: false,
            stable_key_columns: vec![vec!["id".into()]; names.len()],
            snapshot_proven: true,
        },
        inspected,
        schemas.clone(),
        schemas,
        TransferEndpoints::Database {
            source_driver: source.clone(),
            source_handle,
            target_driver: target.clone(),
            target_handle,
            source_type: "postgresql".into(),
            target_type: "postgresql".into(),
        },
        None,
    ));

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("jobs.sqlite");
    let jobs = jobs_at(&path);
    let ctx = crate::host_request_context();
    let job_id = JobId::new("controlled-transfer-recovery");
    let endpoints = vec![
        EndpointRef {
            connection_id: ConnectionId::new("fixture-source"),
            service_key: "fixture-source-service".into(),
            objects: names.iter().map(|n| (*n).into()).collect(),
            role: EndpointRole::SourceReader,
        },
        EndpointRef {
            connection_id: ConnectionId::new("fixture-target"),
            service_key: "fixture-target-service".into(),
            objects: names.iter().map(|n| (*n).into()).collect(),
            role: EndpointRole::TargetWriter,
        },
    ];
    jobs.ensure_endpoint_services(&endpoints).unwrap();
    jobs.accept(
        &ctx,
        JobDefinition {
            job_id: job_id.clone(),
            organization_id: ctx.organization_id.clone(),
            owner: OwnerRef::ClientSession {
                client_instance_id: ctx.client_instance_id.clone(),
                purpose: APPLY_KIND.into(),
            },
            kind: APPLY_KIND.into(),
            payload: serde_json::json!({
                "planVersion":PLAN_VERSION,
                "handlerVersion":HANDLER_VERSION,
                "checkpointVersion":CHECKPOINT_VERSION,
                "consumedPlanId":"fixture-plan",
                "selectionRevision":1,
                "recoveryPolicy": recovery_policy,
            }),
            created_at: jobs.now(),
        },
        &IdempotencyKey::new("controlled-transfer-recovery"),
    )
    .await
    .unwrap();
    let outcome = jobs
        .dispatch(
            &ctx,
            &job_id,
            &WorkerId::new("fixture-worker"),
            &endpoints,
            handler.clone(),
        )
        .await
        .unwrap();
    let state = jobs.get(&ctx, job_id.clone()).await.unwrap().view.state;
    assert_eq!(state, outcome.state);
    persist_recovery(&jobs, &ctx, &job_id).await.unwrap();
    let details = jobs.details(&ctx, job_id.clone()).await.unwrap();
    let writes = target.execute_with_params_calls();
    let empty_effect_calls = (target.execute_calls(), target.commit_calls());
    if empty_truncate {
        assert_eq!((writes, empty_effect_calls), (0, (1, 1)), "actual first truncate and commit dispatch, no row writes");
    }
    eprintln!("actual persisted owner: state={:?}, effect={:?}, committed={}, unknown={}, writes={}, boundaries={}, domain={:?}, recovery={:?}", details.job.state,details.job.effect_outcome,details.job.progress.committed.get(),details.job.progress.unknown.get(),writes,details.commit_boundaries.len(),details.domain_results,details.recovery);
    drop(jobs);
    let reopened = jobs_at(&path);
    let readback = reopened.details(&ctx, job_id).await.unwrap();
    assert_eq!(
        target.execute_with_params_calls(),
        writes,
        "reading persisted recovery cannot dispatch or replay"
    );
    if empty_truncate {
        assert_eq!((target.execute_calls(), target.commit_calls()), empty_effect_calls, "reopened recovery must not replay the uncertain truncate");
    }
    assert_eq!(details.recovery, readback.recovery);
    assert_eq!(details.commit_boundaries, readback.commit_boundaries);
    assert_eq!(details.domain_results, readback.domain_results);
    (details, readback, writes)
}

#[tokio::test]
async fn persisted_unknown_later_batch_without_current_proof_requires_manual_review() {
    let (details, reopened, writes) = run(Fault::UnknownTargetCommit).await;
    assert_eq!(writes, 2);
    assert_eq!(details.job.state, JobState::Failed);
    assert_eq!(details.job.effect_outcome, Some(EffectOutcome::Unknown));
    assert_eq!(details.job.progress.committed.get(), 2);
    assert_eq!(details.commit_boundaries.len(), 1);
    let recovery = reopened.recovery.unwrap();
    assert_eq!(
        (
            details.job.progress.unknown.get(),
            recovery.verdict,
            recovery.resume_through
        ),
        (2, JobRecoveryVerdict::RequireManualReview, None),
        "an earlier actual ACK cannot establish the later uncertain write"
    );
}

#[tokio::test]
async fn persisted_source_cleanup_fence_requires_manual_review_with_confirmed_target_rows() {
    let (details, reopened, writes) = run(Fault::UnknownSourceClose).await;
    assert_eq!(writes, 1);
    assert_eq!(details.job.state, JobState::Failed);
    assert_eq!(
        details.job.effect_outcome,
        Some(EffectOutcome::PartiallyApplied)
    );
    assert_eq!(details.job.progress.committed.get(), 2);
    assert_eq!(details.job.progress.unknown.get(), 0);
    assert_eq!(details.commit_boundaries.len(), 1);
    let recovery = reopened.recovery.unwrap();
    assert_eq!(
        (recovery.verdict, recovery.resume_through),
        (JobRecoveryVerdict::RequireManualReview, None)
    );
    assert!(reopened
        .domain_results
        .iter()
        .any(|r| r.stage_id.as_str() == "data"
            && r.result_code == "transferRecoveryFenced"
            && r.outcome_code == "requireManualReview"));
}

#[tokio::test]
async fn persisted_confirmed_rollback_without_ack_remains_not_executed() {
    let (details, reopened, writes) = run(Fault::ConfirmedTargetRollback).await;
    assert_eq!(writes, 1);
    assert_eq!(details.job.state, JobState::Failed);
    assert_eq!(details.job.effect_outcome, Some(EffectOutcome::RolledBack));
    assert_eq!(details.job.progress.committed.get(), 0);
    assert_eq!(details.job.progress.unknown.get(), 0);
    assert!(details.commit_boundaries.is_empty());
    let recovery = reopened.recovery.unwrap();
    assert_eq!(
        (recovery.verdict, recovery.resume_through),
        (JobRecoveryVerdict::NotExecuted, None)
    );
    assert!(!reopened
        .domain_results
        .iter()
        .any(|r| r.result_code == "transferRecoveryFenced"));
}

#[tokio::test]
async fn persisted_completed_insert_does_not_manufacture_recovery_offer() {
    let (details, reopened, writes) = run(Fault::ConfirmedSuccess).await;
    assert_eq!(writes, 1);
    assert_eq!(details.job.state, JobState::Succeeded);
    assert_eq!(details.job.effect_outcome, Some(EffectOutcome::Completed));
    assert_eq!(details.job.progress.committed.get(), 2);
    assert_eq!(details.job.progress.unknown.get(), 0);
    assert_eq!(details.commit_boundaries.len(), 1);
    assert!(reopened.recovery.is_none());
    assert!(
        !reopened
            .domain_results
            .iter()
            .any(is_transfer_recovery_fenced)
    );
}

#[tokio::test]
async fn persisted_empty_truncate_unknown_requires_manual_review_without_invented_rows() {
    let (details, reopened, writes) = run(Fault::EmptyTruncateUnknown).await;
    assert_eq!(writes, 0);
    assert_eq!(details.job.state, JobState::Failed);
    assert_eq!(details.job.effect_outcome, Some(EffectOutcome::Unknown));
    assert_eq!(details.job.progress.attempted.get(), 0);
    assert_eq!(details.job.progress.committed.get(), 0);
    assert_eq!(details.job.progress.unknown.get(), 0);
    assert!(details.commit_boundaries.is_empty());
    assert_eq!(reopened.job.effect_outcome, Some(EffectOutcome::Unknown));
    assert!(reopened.domain_results.iter().any(is_transfer_recovery_fenced));
    let recovery = reopened.recovery.unwrap();
    assert_eq!((recovery.verdict, recovery.resume_through), (JobRecoveryVerdict::RequireManualReview, None));
}
