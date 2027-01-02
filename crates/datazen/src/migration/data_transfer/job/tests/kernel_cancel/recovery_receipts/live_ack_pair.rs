use super::super::super::real_resume_snapshot_cursor::live_fixture::{rows, LiveFixture};
use super::super::super::{arm_bounded_test_ack_loss, clear_bounded_test_ack_loss};
use super::*;
use crate::jobs::{JobHandler as _, JobRuntimeRepository};

#[tokio::test]
#[ignore = "requires a fresh marked loopback PostgreSQL fixture; never use a user database"]
async fn postgres_real_ack_loss_same_observation_distinct_confirmed_target_dispositions() {
    let _guard = crate::migration::data_transfer::TEST_COMMIT_ACK_LOSS_TEST_LOCK
        .lock()
        .await;
    assert!(!clear_bounded_test_ack_loss());
    let fixture = LiveFixture::open(
        Arc::new(datazen_driver_postgres::PostgresDriver::new()),
        "TEST_PG_",
        Some("public"),
        "datazen-rune-disposable",
    )
    .await;
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let first_source = format!("dz_transfer_ack_a_source_{suffix}");
    let later_source = format!("dz_transfer_ack_z_source_{suffix}");
    fixture.create(&first_source, true).await;
    fixture.create(&later_source, true).await;
    let mut prior_observation = None;
    for applied in [false, true] {
        let case = uuid::Uuid::new_v4().simple().to_string();
        let first_target = format!("dz_transfer_ack_target_a_{case}");
        let later_target = format!("dz_transfer_ack_target_z_{case}");
        fixture.create(&first_target, false).await;
        fixture.create(&later_target, false).await;
        assert!(fixture.read(&first_target).await.is_empty());
        assert!(fixture.read(&later_target).await.is_empty());
        let (job, inspected) = fixture.job(&[
            (&first_source, &first_target),
            (&later_source, &later_target),
        ]);
        let source_schemas = HashMap::from([
            (
                first_source.clone(),
                fixture.metadata(&fixture.source, &first_source).await,
            ),
            (
                later_source.clone(),
                fixture.metadata(&fixture.source, &later_source).await,
            ),
        ]);
        let target_schemas = HashMap::from([
            (
                first_target.clone(),
                fixture.metadata(&fixture.target, &first_target).await,
            ),
            (
                later_target.clone(),
                fixture.metadata(&fixture.target, &later_target).await,
            ),
        ]);
        let handler = Arc::new(DataTransferHandler::apply(
            TransferFreezeBody {
                job,
                mapping_fingerprint: "marked-real-pg-transfer-pair".into(),
                recovery_policy: "resumeAfterVerify".into(),
                has_structure_ir: false,
                stable_key_columns: vec![vec!["id".into()], vec!["id".into()]],
                snapshot_proven: true,
            },
            inspected,
            source_schemas,
            target_schemas,
            TransferEndpoints::Database {
                source_driver: fixture.driver.clone(),
                source_handle: fixture.source.clone(),
                target_driver: fixture.driver.clone(),
                target_handle: fixture.target.clone(),
                source_type: fixture.kind.clone(),
                target_type: fixture.kind.clone(),
            },
            None,
        ));
        let job_id = JobId::new(format!("marked-real-pg-ack-{case}"));
        let clock = Arc::new(SharedClock::at("2026-01-01T00:00:00Z"));
        let repo = Arc::new(InMemoryJobRepository::new(clock.clone(), 300));
        repo.accept(
            &ctx(),
            job_definition(&job_id),
            &IdempotencyKey::new(format!("marked-ack-case-{case}")),
        )
        .await
        .unwrap();
        let endpoints = vec![
            EndpointRef {
                connection_id: ConnectionId::new(fixture.source_connection_id.clone()),
                service_key: fixture.service_key.clone(),
                objects: vec![first_source.clone(), later_source.clone()],
                role: EndpointRole::SourceReader,
            },
            EndpointRef {
                connection_id: ConnectionId::new(fixture.target_connection_id.clone()),
                service_key: fixture.service_key.clone(),
                objects: vec![first_target.clone(), later_target.clone()],
                role: EndpointRole::TargetWriter,
            },
        ];
        let ledger = Arc::new(Mutex::new(BudgetLedger::new(budget())));
        for endpoint in &endpoints {
            ledger
                .lock()
                .unwrap()
                .ensure_service(&endpoint.connection_id);
        }
        let mut handlers = HandlerRegistry::new();
        handlers.register(handler.clone());
        let runtime = JobRuntime::new(repo.clone(), Arc::new(handlers), ledger, clock, 0);
        let confirmed_physical_disposition = arm_bounded_test_ack_loss(&first_target, applied);
        let actual = runtime
            .run(
                &ctx(),
                &job_id,
                &WorkerId::new("marked-pg-ack-pair"),
                &endpoints,
            )
            .await
            .unwrap();
        assert!(
            !clear_bounded_test_ack_loss(),
            "observation loss must be consumed only at the exact second target batch"
        );
        assert!(confirmed_physical_disposition.load(Ordering::SeqCst), "actual fixture commit or rollback must itself be confirmed before hiding its acknowledgement");
        if let Some(previous) = prior_observation.replace(actual.clone()) {
            assert_eq!(
                actual, previous,
                "both physical dispositions must look identical to the bounded job"
            );
        }
        assert_eq!(actual.state, JobState::Failed);
        assert_eq!(actual.effect_outcome, EffectOutcome::Unknown);
        assert_eq!(actual.progress.attempted.get(), 4);
        assert_eq!(actual.progress.committed.get(), 2);
        assert_eq!(actual.progress.unknown.get(), 2);
        let details = JobRuntimeRepository::get_details(repo.as_ref(), &ctx(), job_id.clone())
            .await
            .unwrap();
        assert_eq!(details.commit_boundaries.len(), 1);
        assert_eq!(
            details.commit_boundaries[0].batch_id.as_deref(),
            Some(format!("{first_source}#b0").as_str())
        );
        assert!(details
            .domain_results
            .iter()
            .any(crate::migration::data_transfer::job::is_transfer_recovery_fenced));
        let mut checkpoint = repo
            .latest_checkpoint(&ctx(), &job_id)
            .expect("prior acknowledged batch checkpoint");
        assert_eq!(checkpoint.committed.len(), 1);
        checkpoint.verification_evidence = derive_evidence(
            handler.recovery_policy(),
            handler.snapshot_proven(),
            actual.progress.unknown.get(),
            &details.commit_boundaries,
        );
        assert!(matches!(
            handler.verify_recovery(&checkpoint),
            RecoveryVerdict::RequireManualReview { .. }
        ));
        // Independent physical target readback, never the executor's assumed result.
        assert_eq!(
            fixture.read(&first_target).await,
            rows(if applied { 4 } else { 2 })
        );
        assert!(
            fixture.read(&later_target).await.is_empty(),
            "later target must remain untouched"
        );
        assert_eq!(fixture.read(&first_source).await, rows(6));
        assert_eq!(fixture.read(&later_source).await, rows(6));
        fixture.drop_table(&first_target).await;
        fixture.drop_table(&later_target).await;
    }
    fixture.drop_table(&first_source).await;
    fixture.drop_table(&later_source).await;
    fixture.close().await;
}
