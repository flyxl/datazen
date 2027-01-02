use super::super::super::pipeline::BoundedTableOutcome;
use super::super::resumed_cursor_prerequisites::ActualPrior;
use super::live_fixture::{rows, LiveFixture};
use super::*;
use crate::migration::data_transfer::resume::TransferResumeCheckpoint;

async fn bounded(
    fixture: &LiveFixture,
    job: &TransferJob,
    table: &TableInspectResult,
    source_schema: &TableSchema,
    target_schema: &TableSchema,
    checkpoint: &mut ActualPrior,
    cancelled: Arc<AtomicBool>,
) -> BoundedTableOutcome {
    let source_ref = fixture.table_ref(&table.source_table);
    let target_ref = fixture.table_ref(&table.target_table);
    let column_refs = table.column_mappings.iter().collect::<Vec<_>>();
    let scope = SourceScope {
        where_sql: None,
        recordset_sql: None,
        params: vec![],
        count_params: vec![],
    };
    execute_bounded_table(&mut BoundedPipelineContext {
        job,
        table,
        source_schema,
        target_schema,
        source_driver: fixture.driver.as_ref(),
        source_handle: &fixture.source,
        target_driver: fixture.driver.as_ref(),
        target_handle: &fixture.target,
        source_scope: &scope,
        source_table_ref: &source_ref,
        target_table_ref: &target_ref,
        source_quote: fixture.driver.quote_char(),
        target_type: &fixture.kind,
        columns: &column_refs,
        formatter: &ValueFormatter::SameFamily,
        cancelled: Some(cancelled),
        write_started: None,
        checkpoint,
        clock: &SystemClock,
    })
    .await
    .expect("real bounded transfer")
}

async fn prove_real_checkpoint(fixture: LiveFixture, raw_type_mismatch: bool) {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let source_name = format!("dz_transfer_cursor_source_{suffix}");
    fixture.create(&source_name, true).await;
    let source_schema = fixture.metadata(&fixture.source, &source_name).await;
    for valid in [true, false] {
        // Separate target and checkpoint: no retry of an invalidated token.
        let target_name = format!(
            "dz_transfer_cursor_target_{}",
            uuid::Uuid::new_v4().simple()
        );
        fixture.create(&target_name, false).await;
        assert!(fixture.read(&target_name).await.is_empty());
        let target_schema = fixture.metadata(&fixture.target, &target_name).await;
        let (job, tables) = fixture.job(&[(&source_name, &target_name)]);
        let table = &tables[0];
        let cancel = Arc::new(AtomicBool::new(false));
        let mut checkpoint = ActualPrior::cancel_after_ack(cancel.clone());
        let first = bounded(
            &fixture,
            &job,
            table,
            &source_schema,
            &target_schema,
            &mut checkpoint,
            cancel,
        )
        .await;
        assert!(first.result.cancelled);
        assert_eq!(first.result.confirmed_rows, 2);
        assert_eq!(first.progress.committed.get(), 2);
        assert_eq!(first.boundaries.len(), 1);
        assert!(!checkpoint.is_invalidated() && checkpoint.token().is_some());
        assert_eq!(
            fixture.read(&target_name).await,
            rows(2),
            "independent actual target read after first commit"
        );
        if !valid {
            if raw_type_mismatch {
                checkpoint.corrupt_raw_cursor_type();
            } else {
                checkpoint.corrupt_cursor_ordinal();
            }
        }
        let actual = bounded(
            &fixture,
            &job,
            table,
            &source_schema,
            &target_schema,
            &mut checkpoint,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        if valid {
            assert_eq!(
                actual.result.result.outcome,
                Some(TableExecutionOutcome::Committed)
            );
            assert_eq!(actual.result.confirmed_rows, 4);
            assert_eq!(actual.progress.attempted.get(), 4);
            assert_eq!(actual.progress.committed.get(), 4);
            assert_eq!(actual.boundaries.len(), 2);
            assert!(!checkpoint.is_invalidated());
            assert_eq!(fixture.read(&target_name).await, rows(6));
        } else {
            assert_eq!(
                actual.result.result.outcome,
                Some(TableExecutionOutcome::PartiallyApplied)
            );
            assert_eq!(actual.result.confirmed_rows, 0);
            assert_eq!(
                actual.progress.attempted.get(),
                0,
                "no duplicate writer attempt before the checkpoint fence"
            );
            assert_eq!(actual.progress.committed.get(), 0);
            assert!(actual.boundaries.is_empty());
            assert!(actual.result.stop_later_tables_reason.is_some());
            assert!(checkpoint.is_invalidated() && checkpoint.token().is_none());
            assert_eq!(
                fixture.read(&target_name).await,
                rows(2),
                "prior confirmed target rows remain exactly unchanged"
            );
        }
        assert_eq!(fixture.read(&source_name).await, rows(6));
        fixture.drop_table(&target_name).await;
    }
    fixture.drop_table(&source_name).await;
    fixture.close().await;
}

#[tokio::test]
#[ignore = "requires a fresh marked loopback PostgreSQL fixture; never use a user database"]
async fn postgres_real_saved_checkpoint_valid_continuation_and_wrong_ordinal_fence() {
    let fixture = LiveFixture::open(
        Arc::new(datazen_driver_postgres::PostgresDriver::new()),
        "TEST_PG_",
        Some("public"),
        "datazen-rune-disposable",
    )
    .await;
    prove_real_checkpoint(fixture, false).await;
}

#[tokio::test]
#[ignore = "requires a fresh marked loopback Oracle MySQL fixture; never use a user database"]
async fn mysql_real_saved_checkpoint_valid_continuation_and_wrong_raw_type_fence() {
    let marker = required("DATAZEN_MYSQL_E2E_MARKER");
    let fixture = LiveFixture::open(
        Arc::new(datazen_driver_mysql::MysqlDriver::new(false)),
        "TEST_MYSQL_",
        None,
        &marker,
    )
    .await;
    prove_real_checkpoint(fixture, true).await;
}
