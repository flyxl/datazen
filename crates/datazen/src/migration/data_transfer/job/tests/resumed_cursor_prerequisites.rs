use super::super::pipeline::BoundedTableOutcome;
use super::*;
use crate::migration::data_transfer::recordset::SourceScope;
use crate::migration::data_transfer::resume::{ResumeTableProgress, TransferResumeCheckpoint};

#[derive(Clone, Copy)]
enum Mutation {
    WrongRawType,
    WrongValue,
    WrongOrdinal,
    WrongFingerprint,
    WrongSource,
    WrongTarget,
    WrongKeyOrder,
    WrongChunkSize,
    MissingCursor,
    ZeroOrdinal,
    EraseProgress,
    PastEndOrdinal,
    BeyondScopeLimit,
    PrepareError,
    AlreadyInvalidated,
    DestructiveMode,
    FabricatedOffsetProgress,
}

pub(super) struct ActualPrior {
    inner: InMemoryTransferCheckpoint,
    first_ack_cancel: Option<Arc<AtomicBool>>,
    mutation: Option<Mutation>,
    prior_from_checkpoint: Option<ResumeTableProgress>,
}

impl ActualPrior {
    pub(super) fn cancel_after_ack(cancel: Arc<AtomicBool>) -> Self {
        Self {
            inner: InMemoryTransferCheckpoint::new(),
            first_ack_cancel: Some(cancel),
            mutation: None,
            prior_from_checkpoint: None,
        }
    }

    pub(super) fn corrupt_raw_cursor_type(&mut self) {
        self.mutation = Some(Mutation::WrongRawType);
    }

    pub(super) fn corrupt_cursor_ordinal(&mut self) {
        self.mutation = Some(Mutation::WrongOrdinal);
    }
}

impl TransferResumeCheckpoint for ActualPrior {
    fn renew(&mut self) -> Result<(), TransferError> {
        self.inner.renew()
    }

    fn prepare_table(
        &mut self,
        source: &str,
        target: &str,
        keys: &[String],
        chunk_size: u32,
        fingerprint: &str,
    ) -> Result<ResumeTableProgress, TransferError> {
        let mut actual = self
            .inner
            .prepare_table(source, target, keys, chunk_size, fingerprint)?;
        if actual.rows_seen == 0 && matches!(self.mutation, Some(Mutation::FabricatedOffsetProgress)) {
            actual.rows_seen = 1;
            actual.cursor = Some(vec![Value::String("1".into())]);
            return Ok(actual);
        }
        if actual.rows_seen > 0 {
            assert_eq!(actual.rows_seen, 2);
            assert_eq!(actual.cursor, Some(vec![Value::Integer(2)]));
            assert_eq!(actual.source_fingerprint, fingerprint);
            self.prior_from_checkpoint = Some(actual.clone());
            match self.mutation {
                Some(Mutation::WrongRawType) => {
                    actual.cursor = Some(vec![Value::String("2".into())])
                }
                Some(Mutation::WrongValue) => actual.cursor = Some(vec![Value::Integer(1)]),
                Some(Mutation::WrongOrdinal) => actual.rows_seen = 3,
                Some(Mutation::WrongFingerprint) => {
                    actual.source_fingerprint.push_str("-different")
                }
                Some(Mutation::WrongSource) => actual.source_table.push_str("-different"),
                Some(Mutation::WrongTarget) => actual.target_table.push_str("-different"),
                Some(Mutation::WrongKeyOrder) => actual.key_columns = vec!["name".into()],
                Some(Mutation::WrongChunkSize) => actual.chunk_size += 1,
                Some(Mutation::MissingCursor) => actual.cursor = None,
                Some(Mutation::ZeroOrdinal) => actual.rows_seen = 0,
                Some(Mutation::EraseProgress) => {
                    actual.rows_seen = 0;
                    actual.cursor = None;
                }
                Some(Mutation::PastEndOrdinal) => actual.rows_seen = 99,
                Some(Mutation::BeyondScopeLimit) => actual.rows_seen = 3,
                Some(Mutation::PrepareError) => return Err(TransferError::validation("controlled checkpoint ownership refusal")),
                Some(Mutation::AlreadyInvalidated | Mutation::DestructiveMode | Mutation::FabricatedOffsetProgress) | None => {}
            }
        }
        Ok(actual)
    }

    fn advance_table(
        &mut self,
        source: &str,
        cursor: Vec<Value>,
        rows_seen: u64,
    ) -> Result<(), TransferError> {
        self.inner.advance_table(source, cursor, rows_seen)?;
        if let Some(cancel) = self.first_ack_cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    fn token(&self) -> Option<String> {
        self.inner.token()
    }

    fn has_table_progress(&self, source: &str) -> bool {
        self.inner.has_table_progress(source)
    }

    fn table_has_committed_chunks(&self, source: &str) -> bool {
        self.inner.table_has_committed_chunks(source)
    }

    fn is_invalidated(&self) -> bool {
        self.inner.is_invalidated()
    }

    fn invalidate(&mut self) {
        self.inner.invalidate();
    }
}

async fn run(
    source: &FakeDb,
    target: &FakeDb,
    checkpoint: &mut ActualPrior,
    cancelled: Arc<AtomicBool>,
) -> Result<BoundedTableOutcome, TransferError> {
    run_for_job(source, target, checkpoint, cancelled, job_for_pipeline(2)).await
}

async fn run_for_job(
    source: &FakeDb,
    target: &FakeDb,
    checkpoint: &mut ActualPrior,
    cancelled: Arc<AtomicBool>,
    job: TransferJob,
) -> Result<BoundedTableOutcome, TransferError> {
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
        source_schema: &source.schema,
        target_schema: &target.schema,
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
        cancelled: Some(cancelled),
        write_started: None,
        checkpoint,
        clock: &SystemClock,
    };
    execute_bounded_table(&mut context).await
}

async fn exercise(mutation: Option<Mutation>) {
    let schema = schema_with_snapshot(&["id", "name"]);
    let rows: Rows = (1..=6)
        .map(|id| {
            vec![
                Some(Value::Integer(id)),
                Some(Value::String(format!("v{id}"))),
            ]
        })
        .collect();
    let source = FakeDb {
        rows,
        schema: schema.clone(),
        state: Mutex::new(State::default()),
        commit_error_after_effect: false,
        slow: None,
    };
    let target = FakeDb {
        rows: vec![],
        schema,
        state: Mutex::new(State::default()),
        commit_error_after_effect: false,
        slow: None,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let mut checkpoint = ActualPrior {
        inner: InMemoryTransferCheckpoint::new(),
        first_ack_cancel: Some(cancel.clone()),
        mutation: None,
        prior_from_checkpoint: None,
    };
    let mut job = job_for_pipeline(2);
    if matches!(mutation, Some(Mutation::BeyondScopeLimit)) {
        job.tables[0].recordset = Some(TransferRecordset {
            order_by: Some("id".into()),
            start: None,
            end: None,
            tuple_range: None,
            limit: Some(2),
        });
    }
    let first = run_for_job(&source, &target, &mut checkpoint, cancel, job.clone())
        .await
        .unwrap();
    assert!(first.result.cancelled);
    assert_eq!(first.result.confirmed_rows, 2);
    assert_eq!(first.progress.committed.get(), 2);
    assert_eq!(first.boundaries.len(), 1);
    assert!(!checkpoint.is_invalidated());
    assert!(checkpoint.token().is_some());
    let prior = target.state.lock().unwrap().committed.clone();
    assert_eq!(prior.len(), 1);
    assert_eq!(
        committed_two_column_rows(&prior),
        vec![
            vec![Value::Integer(1), Value::String("v1".into())],
            vec![Value::Integer(2), Value::String("v2".into())],
        ]
    );
    assert_eq!(target.state.lock().unwrap().execute_calls, 1);

    let first_reads = {
        let state = source.state.lock().unwrap();
        assert!(state.source_queries.iter().all(|(sql, _)| !sql.contains("OFFSET ")),
            "fresh keyset transfer must not make the restored-ordinal query");
        state.source_queries.len()
    };
    checkpoint.mutation = mutation;
    if matches!(mutation, Some(Mutation::AlreadyInvalidated)) {
        checkpoint.invalidate();
    }
    if matches!(mutation, Some(Mutation::DestructiveMode)) {
        job.write_mode = WriteMode::TruncateInsert;
        job.options.confirmed_destructive = true;
    }
    let actual = run_for_job(
        &source,
        &target,
        &mut checkpoint,
        Arc::new(AtomicBool::new(false)),
        job,
    )
    .await;
    if matches!(mutation, Some(Mutation::AlreadyInvalidated)) {
        assert!(actual.is_err());
        assert_eq!(source.state.lock().unwrap().source_queries.len(), first_reads);
        let state = target.state.lock().unwrap();
        assert_eq!(state.committed, prior);
        assert_eq!(state.execute_calls, 1);
        assert!(checkpoint.is_invalidated() && checkpoint.token().is_none());
        return;
    }
    let probe_calls = source.state.lock().unwrap().source_queries[first_reads..]
        .iter().filter(|(sql, _)| sql.contains("OFFSET ")).count();
    let expected_probe = usize::from(matches!(mutation, None | Some(Mutation::WrongRawType | Mutation::WrongValue | Mutation::WrongOrdinal | Mutation::PastEndOrdinal)));
    assert_eq!(probe_calls, expected_probe, "only structurally valid restored progress reaches the raw ordinal probe");
    assert!(checkpoint.prior_from_checkpoint.is_some(), "the prior identity and source fingerprint came from the actual acknowledged first transfer, not a manufactured cursor");
    let state = target.state.lock().unwrap();
    eprintln!(
        "actual prior={}, after={}, execute_calls={}, invalidated={}, result={:?}",
        prior.len(),
        state.committed.len(),
        state.execute_calls,
        checkpoint.is_invalidated(),
        actual.as_ref().map(|a| (
            &a.result.result.outcome,
            &a.result.result.error,
            a.result.stop_later_tables_reason
        ))
    );
    if mutation.is_some() {
        assert_eq!(
            state.committed, prior,
            "a mismatched cursor identity must not replay or skip target writes"
        );
        assert_eq!(state.execute_calls, 1);
        assert_eq!(state.write_sqls.len(), 1, "invalid restored progress cannot issue a destructive preamble either");
        assert!(checkpoint.is_invalidated() && checkpoint.token().is_none());
        let actual = actual.expect("typed fenced current result");
        assert_eq!(
            actual.result.result.outcome,
            Some(TableExecutionOutcome::PartiallyApplied)
        );
        assert_eq!(actual.result.confirmed_rows, 0);
        assert!(actual.boundaries.is_empty());
        assert!(actual.result.stop_later_tables_reason.is_some());
    } else {
        let actual = actual.expect("valid actual checkpoint resumes");
        assert_eq!(actual.result.confirmed_rows, 4);
        assert_eq!(actual.progress.committed.get(), 4);
        assert_eq!(actual.boundaries.len(), 2);
        assert_eq!(
            actual.result.result.outcome,
            Some(TableExecutionOutcome::Committed)
        );
        assert_eq!(state.committed.len(), 3);
        assert_eq!(
            committed_two_column_rows(&state.committed),
            (1..=6)
                .map(|id| vec![Value::Integer(id), Value::String(format!("v{id}"))])
                .collect::<Vec<_>>()
        );
        assert_eq!(state.execute_calls, 3);
        assert!(!checkpoint.is_invalidated());
    }
}

#[tokio::test]
async fn actual_prior_cursor_resumes_only_unwritten_rows() {
    exercise(None).await;
}

#[tokio::test]
async fn same_arity_wrong_raw_cursor_type_cannot_resume() {
    exercise(Some(Mutation::WrongRawType)).await;
}

#[tokio::test]
async fn same_arity_wrong_cursor_value_cannot_replay_a_confirmed_row() {
    exercise(Some(Mutation::WrongValue)).await;
}

#[tokio::test]
async fn same_cursor_wrong_saved_ordinal_cannot_resume() {
    exercise(Some(Mutation::WrongOrdinal)).await;
}

#[tokio::test]
async fn saved_fingerprint_identity_mismatch_cannot_resume() {
    exercise(Some(Mutation::WrongFingerprint)).await;
}

#[tokio::test]
async fn exact_saved_table_mapping_key_and_chunk_metadata_must_match() {
    for mutation in [Mutation::WrongSource, Mutation::WrongTarget, Mutation::WrongKeyOrder, Mutation::WrongChunkSize] {
        exercise(Some(mutation)).await;
    }
}

#[tokio::test]
async fn missing_zero_erased_or_out_of_scope_saved_ordinal_cannot_resume() {
    for mutation in [Mutation::MissingCursor, Mutation::ZeroOrdinal, Mutation::EraseProgress, Mutation::PastEndOrdinal, Mutation::BeyondScopeLimit] {
        exercise(Some(mutation)).await;
    }
}

#[tokio::test]
async fn rejected_or_invalidated_checkpoint_and_destructive_restore_never_write() {
    for mutation in [Mutation::PrepareError, Mutation::AlreadyInvalidated, Mutation::DestructiveMode] {
        exercise(Some(mutation)).await;
    }
}

#[tokio::test]
async fn offset_only_source_refuses_restored_progress_even_if_hook_claims_it_is_fresh() {
    let mut schema = schema_with_snapshot(&["id", "name"]);
    schema.columns[0].data_type = "TEXT".into();
    let source = FakeDb {
        rows: (1..=3).map(|id| vec![Some(Value::String(id.to_string())), Some(Value::String(format!("v{id}")))]).collect(),
        schema: schema.clone(),
        state: Mutex::new(State::default()),
        commit_error_after_effect: false,
        slow: None,
    };
    let target = FakeDb {
        rows: vec![], schema,
        state: Mutex::new(State::default()),
        commit_error_after_effect: false,
        slow: None,
    };
    let mut checkpoint = ActualPrior {
        inner: InMemoryTransferCheckpoint::new(),
        first_ack_cancel: None,
        mutation: Some(Mutation::FabricatedOffsetProgress),
        prior_from_checkpoint: None,
    };
    assert!(!checkpoint.has_table_progress("t"));
    let actual = run(&source, &target, &mut checkpoint, Arc::new(AtomicBool::new(false))).await.expect("typed fenced outcome");
    assert!(checkpoint.is_invalidated() && checkpoint.token().is_none());
    assert_eq!(actual.result.result.outcome, Some(TableExecutionOutcome::NotStarted));
    assert_eq!(actual.progress.attempted.get(), 0);
    assert_eq!(actual.result.confirmed_rows, 0);
    assert!(actual.boundaries.is_empty());
    assert!(actual.result.stop_later_tables_reason.is_some());
    assert_eq!(target.state.lock().unwrap().execute_calls, 0);
    assert!(target.state.lock().unwrap().write_sqls.is_empty());
}
