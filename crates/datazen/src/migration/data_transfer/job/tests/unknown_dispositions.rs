use super::super::pipeline::BoundedTableOutcome;
use super::*;
use crate::migration::data_transfer::recordset::SourceScope;
use crate::migration::data_transfer::resume::{ResumeTableProgress, TransferResumeCheckpoint};

struct TrackingCheckpoint {
    inner: InMemoryTransferCheckpoint,
    advances: usize,
    reject_identity_after_ack: Option<Arc<FakeDb>>,
}

impl TrackingCheckpoint {
    fn new() -> Self {
        Self {
            inner: InMemoryTransferCheckpoint::new(),
            advances: 0,
            reject_identity_after_ack: None,
        }
    }
}

impl TransferResumeCheckpoint for TrackingCheckpoint {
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
        self.inner
            .prepare_table(source, target, keys, chunk_size, fingerprint)
    }
    fn advance_table(
        &mut self,
        source: &str,
        cursor: Vec<Value>,
        rows_seen: u64,
    ) -> Result<(), TransferError> {
        self.inner.advance_table(source, cursor, rows_seen)?;
        self.advances += 1;
        if let Some(target) = self.reject_identity_after_ack.take() {
            let mut state = target.state.lock().unwrap();
            state.identity_error = true;
            state.rollback_error = true;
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

fn source(schema: &TableSchema) -> FakeDb {
    FakeDb {
        rows: (1..=6)
            .map(|id| {
                vec![
                    Some(Value::Integer(id)),
                    Some(Value::String(format!("v{id}"))),
                ]
            })
            .collect(),
        schema: schema.clone(),
        state: Mutex::new(State::default()),
        commit_error_after_effect: false,
        slow: None,
    }
}

fn target(schema: &TableSchema, state: State, slow: Option<Arc<SlowGate>>) -> Arc<FakeDb> {
    Arc::new(FakeDb {
        rows: vec![],
        schema: schema.clone(),
        state: Mutex::new(state),
        commit_error_after_effect: false,
        slow,
    })
}

async fn bounded(
    source: &FakeDb,
    target: &FakeDb,
    checkpoint: &mut TrackingCheckpoint,
    mode: WriteMode,
    cancelled: Option<Arc<AtomicBool>>,
) -> BoundedTableOutcome {
    let mut job = job_for_pipeline(2);
    job.write_mode = mode;
    job.options.confirmed_destructive = mode == WriteMode::TruncateInsert;
    let table = inspected_for(&["id", "name"]);
    let scope = SourceScope {
        where_sql: None,
        recordset_sql: None,
        params: vec![],
        count_params: vec![],
    };
    let mappings = columns(&["id", "name"]);
    let columns = mappings.iter().collect::<Vec<_>>();
    let source_handle = src_handle();
    let target_handle = tgt_handle();
    execute_bounded_table(&mut BoundedPipelineContext {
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
        columns: &columns,
        formatter: &ValueFormatter::SameFamily,
        cancelled,
        write_started: None,
        checkpoint,
        clock: &SystemClock,
    })
    .await
    .expect("actual bounded pipeline returns typed effect")
}

fn assert_unknown(
    actual: &BoundedTableOutcome,
    checkpoint: &TrackingCheckpoint,
    committed: u64,
    unknown_rows: u64,
    advances: usize,
) {
    assert_eq!(
        actual.result.result.outcome,
        Some(TableExecutionOutcome::Unknown)
    );
    assert_eq!(actual.result.result.rows_inserted, None);
    assert_eq!(actual.result.confirmed_rows, committed);
    assert_eq!(actual.progress.committed.get(), committed);
    assert_eq!(actual.progress.unknown.get(), unknown_rows);
    assert_eq!(actual.boundaries.len(), advances);
    assert_eq!(checkpoint.advances, advances);
    assert!(checkpoint.is_invalidated() && checkpoint.token().is_none());
}

#[tokio::test]
async fn same_confirmation_loss_fences_both_applied_and_unchanged_target() {
    let mut previous_error = None;
    for applied in [false, true] {
        let schema = schema_with_snapshot(&["id", "name"]);
        let source = source(&schema);
        let target = target(
            &schema,
            State {
                commit_error_on_call: Some(2),
                commit_error_without_effect: !applied,
                ..Default::default()
            },
            None,
        );
        let mut checkpoint = TrackingCheckpoint::new();
        let actual = bounded(&source, &target, &mut checkpoint, WriteMode::Insert, None).await;
        assert_unknown(&actual, &checkpoint, 2, 2, 1);
        assert_eq!(actual.progress.attempted.get(), 4);
        let error = actual.result.result.error.as_ref().unwrap();
        if let Some(first) = previous_error.replace(error.clone()) {
            assert_eq!(
                &first, error,
                "both true target dispositions are indistinguishable to the caller"
            );
        }
        assert_eq!(actual.boundaries[0].batch_id.as_deref(), Some("t#b0"));
        let observed = target.state.lock().unwrap();
        assert_eq!(
            (
                observed.execute_calls,
                observed.commit_calls,
                observed.rollback_calls
            ),
            (2, 2, 0)
        );
        assert_eq!(
            committed_two_column_rows(&observed.committed),
            (1..=if applied { 4 } else { 2 })
                .map(|id| vec![Value::Integer(id), Value::String(format!("v{id}"))])
                .collect::<Vec<_>>()
        );
        assert_eq!(source.state.lock().unwrap().rollback_calls, 1);
    }
}

#[tokio::test]
async fn unknown_identity_rollback_after_prior_ack_counts_only_the_uncertain_batch() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = source(&schema);
    let mut target_schema = schema;
    target_schema.columns[0].is_auto_increment = true;
    let target = target(&target_schema, State::default(), None);
    let mut checkpoint = TrackingCheckpoint::new();
    checkpoint.reject_identity_after_ack = Some(target.clone());
    let actual = bounded(&source, &target, &mut checkpoint, WriteMode::Insert, None).await;
    assert_unknown(&actual, &checkpoint, 2, 2, 1);
    assert_eq!(actual.progress.attempted.get(), 4);
    let observed = target.state.lock().unwrap();
    assert_eq!(
        (
            observed.execute_calls,
            observed.commit_calls,
            observed.rollback_calls
        ),
        (2, 1, 1)
    );
    assert_eq!(observed.pending.len(), 1);
    assert_eq!(
        committed_two_column_rows(&observed.committed),
        vec![
            vec![Value::Integer(1), Value::String("v1".into())],
            vec![Value::Integer(2), Value::String("v2".into())],
        ]
    );
}

#[tokio::test]
async fn unknown_rollback_before_insert_dispatch_does_not_invent_unknown_rows() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = source(&schema);
    let target = target(
        &schema,
        State {
            preamble_error: true,
            rollback_error: true,
            ..Default::default()
        },
        None,
    );
    let mut checkpoint = TrackingCheckpoint::new();
    let actual = bounded(
        &source,
        &target,
        &mut checkpoint,
        WriteMode::TruncateInsert,
        None,
    )
    .await;
    assert_unknown(&actual, &checkpoint, 0, 0, 0);
    assert_eq!(actual.progress.attempted.get(), 2);
    let observed = target.state.lock().unwrap();
    assert_eq!(
        (
            observed.execute_calls,
            observed.commit_calls,
            observed.rollback_calls
        ),
        (0, 0, 1)
    );
    assert_eq!(observed.write_sqls.len(), 1);
    assert!(observed.committed.is_empty());
}

#[tokio::test]
async fn unknown_rollback_after_insert_error_preserves_dispatched_row_count() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = source(&schema);
    let target = target(
        &schema,
        State {
            insert_error: true,
            rollback_error: true,
            ..Default::default()
        },
        None,
    );
    let mut checkpoint = TrackingCheckpoint::new();
    let actual = bounded(&source, &target, &mut checkpoint, WriteMode::Insert, None).await;
    assert_unknown(&actual, &checkpoint, 0, 2, 0);
    let observed = target.state.lock().unwrap();
    assert_eq!(
        (
            observed.execute_calls,
            observed.commit_calls,
            observed.rollback_calls
        ),
        (1, 0, 1)
    );
    assert!(observed.committed.is_empty());
}

#[tokio::test]
async fn unknown_rollback_after_cancel_preserves_dispatched_row_count() {
    let schema = schema_with_snapshot(&["id", "name"]);
    let source = source(&schema);
    let gate = Arc::new(SlowGate {
        entered: tokio::sync::Notify::new(),
        opened: tokio::sync::Notify::new(),
        first: AtomicBool::new(true),
    });
    let target = target(
        &schema,
        State {
            rollback_error: true,
            ..Default::default()
        },
        Some(gate.clone()),
    );
    let mut checkpoint = TrackingCheckpoint::new();
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancel = async {
        gate.entered.notified().await;
        cancelled.store(true, Ordering::SeqCst);
        gate.opened.notify_one();
    };
    let (actual, ()) = tokio::join!(
        bounded(
            &source,
            &target,
            &mut checkpoint,
            WriteMode::Insert,
            Some(cancelled.clone())
        ),
        cancel
    );
    assert_unknown(&actual, &checkpoint, 0, 2, 0);
    let observed = target.state.lock().unwrap();
    assert_eq!(
        (
            observed.execute_calls,
            observed.commit_calls,
            observed.rollback_calls
        ),
        (1, 0, 1)
    );
    assert!(observed.committed.is_empty());
}
