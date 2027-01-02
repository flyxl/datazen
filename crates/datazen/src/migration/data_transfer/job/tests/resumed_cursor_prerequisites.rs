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
}

struct ActualPrior {
    inner: InMemoryTransferCheckpoint,
    first_ack_cancel: Option<Arc<AtomicBool>>,
    mutation: Option<Mutation>,
    prior_from_checkpoint: Option<ResumeTableProgress>,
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
                None => {}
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
    let first = run(&source, &target, &mut checkpoint, cancel)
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

    checkpoint.mutation = mutation;
    let actual = run(
        &source,
        &target,
        &mut checkpoint,
        Arc::new(AtomicBool::new(false)),
    )
    .await;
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
