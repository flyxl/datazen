use super::super::pipeline::BoundedTableOutcome;
use super::*;
use crate::execution::EffectOutcome;
use crate::jobs::{CancelToken, StageTerminal};
use crate::migration::data_transfer::recordset::SourceScope;
use crate::migration::data_transfer::resume::{ResumeTableProgress, TransferResumeCheckpoint};
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};

#[derive(Default)]
struct FaultCheckpoint {
    progress: Option<ResumeTableProgress>,
    fail_advance: bool,
    advance_calls: usize,
    invalidated: bool,
}

impl TransferResumeCheckpoint for FaultCheckpoint {
    fn renew(&mut self) -> Result<(), TransferError> {
        Ok(())
    }
    fn prepare_table(
        &mut self,
        source: &str,
        target: &str,
        keys: &[String],
        chunk_size: u32,
        fingerprint: &str,
    ) -> Result<ResumeTableProgress, TransferError> {
        Ok(self
            .progress
            .get_or_insert_with(|| ResumeTableProgress {
                source_table: source.into(),
                target_table: target.into(),
                key_columns: keys.to_vec(),
                chunk_size,
                source_fingerprint: fingerprint.into(),
                cursor: None,
                rows_seen: 0,
            })
            .clone())
    }
    fn advance_table(
        &mut self,
        source: &str,
        cursor: Vec<Value>,
        rows_seen: u64,
    ) -> Result<(), TransferError> {
        self.advance_calls += 1;
        if self.fail_advance {
            return Err(TransferError::validation(
                "controlled checkpoint advancement failure",
            ));
        }
        let progress = self
            .progress
            .as_mut()
            .filter(|p| p.source_table == source)
            .ok_or_else(|| TransferError::validation("missing checkpoint table"))?;
        progress.cursor = Some(cursor);
        progress.rows_seen = rows_seen;
        Ok(())
    }
    fn token(&self) -> Option<String> {
        (!self.invalidated).then(|| "private-fixture-token".into())
    }
    fn has_table_progress(&self, source: &str) -> bool {
        self.progress
            .as_ref()
            .is_some_and(|p| p.source_table == source)
    }
    fn table_has_committed_chunks(&self, source: &str) -> bool {
        self.progress
            .as_ref()
            .is_some_and(|p| p.source_table == source && p.rows_seen > 0)
    }
    fn is_invalidated(&self) -> bool {
        self.invalidated
    }
    fn invalidate(&mut self) {
        self.invalidated = true;
    }
}

fn seeded_checkpoint(cursor: Vec<Value>) -> FaultCheckpoint {
    FaultCheckpoint {
        progress: Some(ResumeTableProgress {
            source_table: "t".into(),
            target_table: "t".into(),
            key_columns: vec!["id".into()],
            chunk_size: 2,
            source_fingerprint: "fixture-prior-confirmed".into(),
            cursor: Some(cursor),
            rows_seen: 1,
        }),
        ..Default::default()
    }
}
fn fake(rows: Rows, schema: &TableSchema) -> Arc<FakeDb> {
    Arc::new(FakeDb {
        rows,
        schema: schema.clone(),
        state: Mutex::new(State::default()),
        commit_error_after_effect: false,
        slow: None,
    })
}
fn rows(n: i64, payload_bytes: usize) -> Rows {
    (1..=n)
        .map(|id| {
            vec![
                Some(Value::Integer(id)),
                Some(Value::String(if payload_bytes == 0 {
                    format!("v{id}")
                } else {
                    "w".repeat(payload_bytes)
                })),
            ]
        })
        .collect()
}
fn committed_prior(target: &FakeDb) {
    target.state.lock().unwrap().committed.push(vec![
        Value::Integer(1),
        Value::String("prior-confirmed".into()),
    ]);
}
async fn run_bounded(
    source: &dyn DatabaseDriver,
    target: &dyn DatabaseDriver,
    source_schema: &TableSchema,
    target_schema: &TableSchema,
    checkpoint: &mut FaultCheckpoint,
) -> Result<BoundedTableOutcome, TransferError> {
    let job = job_for_pipeline(2);
    let table = inspected_for(&["id", "name"]);
    let scope = SourceScope {
        where_sql: None,
        recordset_sql: None,
        params: vec![],
        count_params: vec![],
    };
    let columns = columns(&["id", "name"]);
    let column_refs = columns.iter().collect::<Vec<_>>();
    let source_handle = src_handle();
    let target_handle = tgt_handle();
    let mut context = BoundedPipelineContext {
        job: &job,
        table: &table,
        source_schema,
        target_schema,
        source_driver: source,
        source_handle: &source_handle,
        target_driver: target,
        target_handle: &target_handle,
        source_scope: &scope,
        source_table_ref: "t",
        target_table_ref: "t",
        source_quote: '"',
        target_type: "postgresql",
        columns: &column_refs,
        formatter: &ValueFormatter::SameFamily,
        cancelled: None,
        write_started: None,
        checkpoint,
        clock: &SystemClock,
    };
    execute_bounded_table(&mut context).await
}

#[tokio::test]
async fn prior_confirmed_chunk_survives_unknown_source_snapshot_rollback() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = MockDriver::new(
        "postgresql",
        MockDriverOptions {
            columns: schema.columns.clone(),
            table_schema: Some(schema.clone()),
            parameterized_writes: true,
            query_error: Some("controlled source fingerprint query failure".into()),
            rollback_error_on_call: Some(1),
            rollback_error: Some("controlled source snapshot rollback failure".into()),
            ..Default::default()
        },
    );
    let target = fake(vec![], &schema);
    committed_prior(&target);
    let before = target.state.lock().unwrap().committed.clone();
    let mut checkpoint = seeded_checkpoint(vec![Value::Integer(1)]);
    let actual = run_bounded(
        source.as_ref(),
        target.as_ref(),
        &schema,
        &schema,
        &mut checkpoint,
    )
    .await
    .expect("typed fenced outcome");
    eprintln!("actual outcome={:?}, error={:?}, stop={:?}, confirmed_current={}, boundaries={}, prior_rows={}, invalidated={}, open_source_tx={}",actual.result.result.outcome,actual.result.result.error,actual.result.stop_later_tables_reason,actual.result.confirmed_rows,actual.boundaries.len(),checkpoint.progress.as_ref().unwrap().rows_seen,checkpoint.invalidated,source.open_transaction_count());
    let state = target.state.lock().unwrap();
    assert_eq!(
        state.committed, before,
        "prior witnessed effects stay intact"
    );
    assert_eq!(state.execute_calls, 0);
    assert_eq!(
        source.open_transaction_count(),
        1,
        "controlled rollback uncertainty retained"
    );
    assert!(checkpoint.invalidated && checkpoint.token().is_none());
    assert_eq!(checkpoint.progress.as_ref().unwrap().rows_seen, 1);
    assert!(actual.result.stop_later_tables_reason.is_some());
    assert_eq!(actual.result.result.rows_inserted, None);
    assert_eq!(actual.result.confirmed_rows, 0);
    assert!(actual
        .result
        .result
        .error
        .as_deref()
        .is_some_and(|e| e.contains("source snapshot rollback outcome is UNKNOWN")));
    assert_eq!(
        actual.result.result.outcome,
        Some(TableExecutionOutcome::PartiallyApplied),
        "prior confirmed chunks cannot become NotStarted"
    );
}

#[tokio::test]
async fn stale_saved_cursor_is_fenced_before_any_target_write() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = fake(rows(3, 0), &schema);
    let target = fake(vec![], &schema);
    committed_prior(&target);
    let prior = target.state.lock().unwrap().committed.clone();
    // One declared key, two saved cursor cells: the old actual executor fences before writing.
    let mut checkpoint = seeded_checkpoint(vec![Value::Integer(1), Value::Integer(8)]);
    let result = run_bounded(
        source.as_ref(),
        target.as_ref(),
        &schema,
        &schema,
        &mut checkpoint,
    )
    .await;
    match result {
        Ok(actual) => {
            eprintln!(
                "actual outcome={:?}, error={:?}, stop={:?}",
                actual.result.result.outcome,
                actual.result.result.error,
                actual.result.stop_later_tables_reason
            );
            assert_eq!(
                actual.result.result.outcome,
                Some(TableExecutionOutcome::PartiallyApplied)
            );
            assert!(actual
                .result
                .result
                .error
                .as_deref()
                .is_some_and(|e| e.contains("cursor")));
        }
        Err(error) => {
            eprintln!("actual error={error}");
            assert!(error.to_string().contains("cursor"));
        }
    }
    assert_eq!(
        source.state.lock().unwrap().rollback_calls,
        1,
        "snapshot closes with confirmed rollback"
    );
    let state = target.state.lock().unwrap();
    assert_eq!(state.execute_calls, 0);
    assert_eq!(state.committed, prior);
    eprintln!(
        "checkpoint invalidated={}, prior_rows={}",
        checkpoint.invalidated,
        checkpoint.progress.as_ref().unwrap().rows_seen
    );
    assert!(
        checkpoint.invalidated && checkpoint.token().is_none(),
        "malformed saved cursor cannot be retried"
    );
    assert_eq!(checkpoint.progress.as_ref().unwrap().rows_seen, 1);
}

fn assert_confirmed_boundary(actual: &BoundedTableOutcome, rows: u64) {
    assert_eq!(
        actual.progress.committed.get(),
        rows,
        "acknowledged target rows belong in JobProgress before checkpoint advance"
    );
    assert_eq!(
        actual.boundaries.len(),
        1,
        "exact acknowledged batch needs a persistent boundary even when checkpoint advance fails"
    );
    let boundary = &actual.boundaries[0];
    assert_eq!(boundary.batch_id.as_deref(), Some("t#b0"));
    assert!(boundary.evidence.contains(&format!("rows={rows}")));
    assert!(boundary
        .evidence
        .contains(&"confirmed=target-commit-ack".to_string()));
    assert!(boundary
        .payload_digest
        .as_deref()
        .is_some_and(|digest| !digest.is_empty()));
}

#[tokio::test]
async fn confirmed_target_commit_survives_failed_checkpoint_with_job_boundary() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = fake(rows(1, 0), &schema);
    let target = fake(vec![], &schema);
    let mut checkpoint = FaultCheckpoint {
        fail_advance: true,
        ..Default::default()
    };
    let actual = run_bounded(
        source.as_ref(),
        target.as_ref(),
        &schema,
        &schema,
        &mut checkpoint,
    )
    .await
    .expect("typed confirmed result");
    eprintln!("actual outcome={:?}, rows={:?}, confirmed={}, progress.committed={}, boundaries={}, stop={:?}, checkpoint.invalidated={} advance_calls={}",actual.result.result.outcome,actual.result.result.rows_inserted,actual.result.confirmed_rows,actual.progress.committed.get(),actual.boundaries.len(),actual.result.stop_later_tables_reason,checkpoint.invalidated,checkpoint.advance_calls);
    let state = target.state.lock().unwrap();
    assert_eq!(
        state.committed,
        vec![vec![Value::Integer(1), Value::String("v1".into())]]
    );
    assert_eq!(state.commit_calls, 1);
    assert!(state.pending.is_empty());
    assert_eq!(checkpoint.advance_calls, 1);
    assert!(checkpoint.invalidated && checkpoint.token().is_none());
    assert_eq!(
        actual.result.result.outcome,
        Some(TableExecutionOutcome::Committed)
    );
    assert_eq!(actual.result.result.rows_inserted, Some(1));
    assert_eq!(actual.result.confirmed_rows, 1);
    assert!(actual.result.stop_later_tables_reason.is_some());
    assert_confirmed_boundary(&actual, 1);
}

#[tokio::test]
async fn adaptive_window_commit_failure_is_partial_not_false_source_exhaustion() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = fake(rows(4, 3 * 1024 * 1024), &schema);
    let target = fake(vec![], &schema);
    let mut checkpoint = FaultCheckpoint {
        fail_advance: true,
        ..Default::default()
    };
    let actual = run_bounded(
        source.as_ref(),
        target.as_ref(),
        &schema,
        &schema,
        &mut checkpoint,
    )
    .await
    .expect("typed bounded result");
    let state = target.state.lock().unwrap();
    let queries = source.state.lock().unwrap();
    eprintln!("actual outcome={:?}, confirmed={}, progress.committed={}, boundaries={}, target_batches={}, adaptive_limits={:?}, checkpoint.invalidated={}",actual.result.result.outcome,actual.result.confirmed_rows,actual.progress.committed.get(),actual.boundaries.len(),state.committed.len(),queries.source_queries.iter().map(|(sql,_)|parse_limit(sql)).collect::<Vec<_>>(),checkpoint.invalidated);
    assert!(
        queries
            .source_queries
            .iter()
            .any(|(sql, _)| parse_limit(sql) == 1),
        "real bounded path reduced the effective window"
    );
    assert_eq!(state.commit_calls, 1);
    assert_eq!(state.committed.len(), 1);
    assert_eq!(state.committed[0].len(), 2);
    assert_eq!(state.committed[0][0], Value::Integer(1));
    assert!(matches!(&state.committed[0][1],Value::String(s) if s.len()==3*1024*1024));
    assert_eq!(actual.result.confirmed_rows, 1);
    assert!(checkpoint.invalidated && checkpoint.token().is_none());
    assert_eq!(checkpoint.advance_calls, 1);
    assert_eq!(
        actual.result.result.outcome,
        Some(TableExecutionOutcome::PartiallyApplied),
        "one filled reduced window does not establish source exhaustion over four rows"
    );
    assert_confirmed_boundary(&actual, 1);
}

#[tokio::test]
async fn identity_advance_failure_with_unknown_target_rollback_fences_replay() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let mut target_schema = schema.clone();
    target_schema.columns[0].is_auto_increment = true;
    let source = fake(rows(1, 0), &schema);
    let target = fake(vec![], &target_schema);
    {
        let mut state = target.state.lock().unwrap();
        state.identity_error = true;
        state.rollback_error = true;
    }
    let mut checkpoint = FaultCheckpoint::default();
    let actual = run_bounded(
        source.as_ref(),
        target.as_ref(),
        &schema,
        &target_schema,
        &mut checkpoint,
    )
    .await
    .expect("typed unknown outcome");
    let state = target.state.lock().unwrap();
    eprintln!("actual outcome={:?}, error={:?}, confirmed={}, progress={}, boundaries={}, target_execute={}, target_commit={}, target_rollback={}, identity_calls={:?}, pending_batches={}, invalidated={}",actual.result.result.outcome,actual.result.result.error,actual.result.confirmed_rows,actual.progress.committed.get(),actual.boundaries.len(),state.execute_calls,state.commit_calls,state.rollback_calls,state.identity_calls,state.pending.len(),checkpoint.invalidated);
    assert_eq!(state.execute_calls, 1);
    assert_eq!(state.identity_calls, vec![vec!["id".to_owned()]]);
    assert_eq!(state.rollback_calls, 1);
    assert_eq!(state.commit_calls, 0);
    assert_eq!(
        state.pending.len(),
        1,
        "controlled uncertain rollback leaves unconfirmed pending effect"
    );
    assert!(state.committed.is_empty());
    assert!(actual.boundaries.is_empty());
    assert_eq!(actual.progress.committed.get(), 0);
    assert_eq!(actual.result.confirmed_rows, 0);
    assert_eq!(
        actual.result.result.outcome,
        Some(TableExecutionOutcome::Unknown)
    );
    assert_eq!(actual.result.result.rows_inserted, None);
    assert!(checkpoint.invalidated && checkpoint.token().is_none());
    assert!(actual
        .result
        .result
        .error
        .as_deref()
        .is_some_and(|e| e.contains("rollback outcome is UNKNOWN")));
}

#[tokio::test]
async fn actual_job_stage_stops_later_tables_when_source_close_is_unknown() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = fake(rows(1, 0), &schema);
    let target = fake(vec![], &schema);
    source.state.lock().unwrap().commit_error_on_call = Some(1);
    let mut job = job_for_pipeline(2);
    job.options.stop_on_error = false;
    let mut first = job.tables[0].clone();
    first.source_table = "a_first".into();
    first.target_table = "a_first".into();
    let mut second = job.tables[0].clone();
    second.source_table = "z_later".into();
    second.target_table = "z_later".into();
    job.tables = vec![first, second];
    let mut first = inspected_for(&["id", "name"]);
    first.source_table = "a_first".into();
    first.target_table = "a_first".into();
    let mut second = inspected_for(&["id", "name"]);
    second.source_table = "z_later".into();
    second.target_table = "z_later".into();
    let mut s1 = schema.clone();
    s1.table_name = "a_first".into();
    let mut s2 = schema.clone();
    s2.table_name = "z_later".into();
    let schemas = HashMap::from([("a_first".into(), s1), ("z_later".into(), s2)]);
    let handler = DataTransferHandler::apply(
        TransferFreezeBody {
            job,
            mapping_fingerprint: "fixture-map".into(),
            recovery_policy: "forbidAutoResume".into(),
            has_structure_ir: false,
            stable_key_columns: vec![],
            snapshot_proven: false,
        },
        vec![first, second],
        schemas.clone(),
        schemas,
        TransferEndpoints::Database {
            source_driver: source.clone(),
            source_handle: src_handle(),
            target_driver: target.clone(),
            target_handle: tgt_handle(),
            source_type: "postgresql".into(),
            target_type: "postgresql".into(),
        },
        None,
    );
    let stages = handler.validate_plan(&frozen_plan_for_apply()).unwrap();
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0].kind, "data");
    let actual = handler
        .run_stage(&stages[0], &CancelToken::new())
        .await
        .unwrap();
    let state = target.state.lock().unwrap();
    let reads = source.state.lock().unwrap();
    eprintln!("actual stage={:?}, effect={:?}, committed={}, boundaries={:?}, target_sqls={:?}, source_queries={:?}, source_commit_calls={}",actual.terminal,actual.effect_outcome,actual.progress.committed.get(),actual.commit_boundaries.iter().map(|b|b.batch_id.as_deref()).collect::<Vec<_>>(),state.write_sqls,reads.source_queries.iter().map(|(sql,_)|sql).collect::<Vec<_>>(),reads.commit_calls);
    assert!(
        state.write_sqls.iter().any(|sql| sql.contains("a_first")),
        "first actual target chunk was written"
    );
    assert!(
        !state.write_sqls.iter().any(|sql| sql.contains("z_later")),
        "cleanup uncertainty must stop later target writes even when stop_on_error=false"
    );
    assert!(
        !reads
            .source_queries
            .iter()
            .any(|(sql, _)| sql.contains("z_later")),
        "no later source read on unresolved cleanup"
    );
    assert_eq!(state.commit_calls, 1);
    assert_eq!(
        state.committed,
        vec![vec![Value::Integer(1), Value::String("v1".into())]]
    );
    assert_eq!(actual.progress.committed.get(), 1);
    assert_eq!(actual.commit_boundaries.len(), 1);
    assert_eq!(
        actual.commit_boundaries[0].batch_id.as_deref(),
        Some("a_first#b0")
    );
    assert_eq!(actual.terminal, StageTerminal::Failed);
    assert_eq!(actual.effect_outcome, EffectOutcome::PartiallyApplied);
}
