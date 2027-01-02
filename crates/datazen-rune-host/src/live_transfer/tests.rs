use super::*;
use crate::history::migration_run_support::TerminalTransfer;
use crate::live::host_registry;
use crate::store::test_support::{finish_sqlite_fixture, sqlite_config};
use datazen::migration::data_transfer::model::{TableExecutionOutcome, TransferExecutionResult};
use std::sync::atomic::Ordering;

#[test]
fn schema_retry_reuses_observed_file_and_refuses_a_replaced_saved_profile() {
    use crate::store::FileConnectionRepository;
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("schema-original.sqlite");
    let replacement = dir.path().join("schema-replacement.sqlite");
    let cfg =
        |path: &std::path::Path| sqlite_config("same-id", Some(path.to_str().unwrap().into()));
    let service = ConnectionService::new(std::sync::Arc::new(
        FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap(),
    ));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let registry = host_registry();
        let no_driver = DriverRegistry::with_factories(std::iter::empty()).unwrap();
        let adapter = driver(&registry).await.unwrap();
        for (path, column) in [
            (&original, "original_schema"),
            (&replacement, "replacement_schema"),
        ] {
            std::fs::File::create(path).unwrap();
            let handle = adapter.connect(&cfg(path)).await.unwrap();
            adapter
                .execute(
                    &handle,
                    &format!("CREATE TABLE \"same.table\" ({column} TEXT)"),
                )
                .await
                .unwrap();
            adapter
                .execute(
                    &handle,
                    &format!("CREATE VIEW \"view.table\" AS SELECT {column} FROM \"same.table\""),
                )
                .await
                .unwrap();
            finish_sqlite_fixture(adapter.as_ref(), handle).await;
        }
        let before = [
            std::fs::read(&original).unwrap(),
            std::fs::read(&replacement).unwrap(),
        ];
        let scope = crate::host_connection_scope();
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: "same-id".into(),
            table: None,
        };
        let missing = schema_catalog(&service, &registry, choice.clone(), None)
            .await
            .unwrap_err();
        assert_eq!(missing, schema_catalog_reselect());

        service.save(&scope, cfg(&original)).await.unwrap();
        let failed = schema_catalog(&service, &no_driver, choice.clone(), None)
            .await
            .unwrap_err();
        assert_eq!(failed.message, CatalogFailure::Driver.message());
        let original_file = failed.retry_file.expect("a verified file can be retried");
        let ok = schema_catalog(&service, &registry, choice.clone(), Some(&original_file))
            .await
            .unwrap();
        assert_eq!(ok.choice.table.as_deref(), Some("same.table"));
        assert_eq!(ok.tables, ["same.table"]);
        assert_eq!(ok.identity, original_file);
        assert_eq!(ok.columns, vec!["original_schema".to_owned()]);

        service.save(&scope, cfg(&replacement)).await.unwrap();
        let rejected = schema_catalog(&service, &no_driver, choice.clone(), Some(&original_file))
            .await
            .unwrap_err();
        assert_eq!(
            rejected,
            schema_catalog_reselect(),
            "identity must be checked before driver lookup"
        );
        let reselected = schema_catalog(&service, &registry, choice, None)
            .await
            .unwrap();
        assert_ne!(reselected.identity, original_file);
        assert_eq!(reselected.columns, vec!["replacement_schema".to_owned()]);
        assert_eq!(reselected.tables, ["same.table"]);
        assert_eq!(
            [
                std::fs::read(&original).unwrap(),
                std::fs::read(&replacement).unwrap()
            ],
            before
        );
    });
}

#[test]
fn named_sqlite_catalog_rejects_same_id_replacement_before_connecting() {
    use crate::store::FileConnectionRepository;
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.sqlite");
    let different = dir.path().join("replacement.sqlite");
    let cfg =
        |path: &std::path::Path| sqlite_config("same-id", Some(path.to_str().unwrap().into()));
    let service = ConnectionService::new(std::sync::Arc::new(
        FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap(),
    ));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let registry = host_registry();
        let adapter = driver(&registry).await.unwrap();
        for (path, column) in [
            (&original, "original_only"),
            (&different, "replacement_only"),
        ] {
            std::fs::File::create(path).unwrap();
            let handle = adapter.connect(&cfg(path)).await.unwrap();
            adapter
                .execute(
                    &handle,
                    &format!("CREATE TABLE \"same.table\" ({column} TEXT)"),
                )
                .await
                .unwrap();
            finish_sqlite_fixture(adapter.as_ref(), handle).await;
        }
        let bytes = [
            std::fs::read(&original).unwrap(),
            std::fs::read(&different).unwrap(),
        ];
        let scope = crate::host_connection_scope();
        service.save(&scope, cfg(&original)).await.unwrap();
        let expected = datazen_driver_bundle::file::identity(&original).unwrap();
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: "same-id".into(),
            table: Some("same.table".into()),
        };
        let unchanged = named_file_catalog(&service, &registry, choice.clone(), &expected)
            .await
            .unwrap();
        assert_eq!(unchanged.identity, expected);
        assert_eq!(unchanged.columns, vec!["original_only".to_owned()]);
        service.save(&scope, cfg(&different)).await.unwrap();
        let empty = DriverRegistry::with_factories(std::iter::empty()).unwrap();
        let rejected = named_file_catalog(&service, &empty, choice, &expected)
            .await
            .unwrap_err();
        assert_eq!(rejected, NAMED_FILE_CHANGED);
        assert_eq!(
            [
                std::fs::read(&original).unwrap(),
                std::fs::read(&different).unwrap()
            ],
            bytes
        );
    });
}

#[test]
fn a_catalog_pick_must_still_name_the_same_kind_of_base_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite");
    std::fs::File::create(&path).unwrap();
    let config = sqlite_config("fixture", Some(path.to_str().unwrap().into()));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let registry = host_registry();
        let driver = driver(&registry).await.unwrap();
        let handle = driver.connect(&config).await.unwrap();
        driver
            .execute(&handle, "CREATE TABLE records (id INTEGER)")
            .await
            .unwrap();
        let selected = TransferEndpoint {
            explicit_scope: false,
            connection_id: config.id.clone(),
            identity: identity(driver.as_ref(), &handle).await.unwrap(),
            table: "records".into(),
            sql_scope: None,
        };
        assert!(
            selected_table(driver.as_ref(), &handle, &selected, "source")
                .await
                .is_ok()
        );
        driver.execute(&handle, "DROP TABLE records").await.unwrap();
        driver
            .execute(&handle, "CREATE VIEW records AS SELECT 1 AS id")
            .await
            .unwrap();
        assert!(
            matches!(selected_table(driver.as_ref(), &handle, &selected, "source").await,
            Err(error) if error == "Both selected base tables must still exist.")
        );
        driver.execute(&handle, "DROP VIEW records").await.unwrap();
        driver
            .execute(&handle, "CREATE TABLE RECORDS (id INTEGER)")
            .await
            .unwrap();
        assert!(
            selected_table(driver.as_ref(), &handle, &selected, "source")
                .await
                .is_err()
        );
        driver.disconnect(handle).await.unwrap();
    });
}

fn history_test_service(dir: &std::path::Path) -> HistoryService {
    use crate::history::{FileMigrationRuns, FileQueryHistory};
    HistoryService::new(
        Arc::new(FileQueryHistory::open(&dir.join("query-history.json")).unwrap()),
        Arc::new(FileMigrationRuns::open(&dir.join("migration-runs.json")).unwrap()),
    )
}

fn fixture_accepted_transfer(id: &str) -> AcceptedTransferRun {
    let started_at = chrono::DateTime::parse_from_rfc3339("2026-11-29T11:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    AcceptedTransferRun {
        id: id.into(),
        source_connection_id: "owned-source".into(),
        target_connection_id: "owned-target".into(),
        started_at,
        finished_at: started_at + chrono::Duration::seconds(1),
    }
}

fn transfer_fixture_result(
    table_outcome: TableExecutionOutcome,
    partial: bool,
    cancelled: bool,
) -> TransferExecutionResult {
    use datazen::migration::data_transfer::model::TableExecutionResult;
    TransferExecutionResult {
        tables: vec![TableExecutionResult::database(
            "from",
            "to",
            Some(7),
            table_outcome,
            Some("do not expose raw driver data".into()),
        )],
        rows_inserted: 7,
        cancelled,
        partial,
        ..Default::default()
    }
}

#[test]
fn transfer_worker_observation_preserves_existing_committed_unknown_and_cancel_replies() {
    let mut observer = TransferObservation::default();
    assert_eq!(
        observer.observe(transfer_fixture_result(
            TableExecutionOutcome::Committed,
            false,
            false,
        )),
        Ok(7)
    );
    assert_eq!(
        observer
            .observe(transfer_fixture_result(
                TableExecutionOutcome::Unknown,
                true,
                false,
            ))
            .unwrap_err(),
        "The commit outcome is unknown. Check the target before retrying."
    );
    assert_eq!(
        observer
            .observe(transfer_fixture_result(
                TableExecutionOutcome::Committed,
                true,
                true,
            ))
            .unwrap_err(),
        "The transfer did not commit. Check the mappings and table constraints."
    );
    assert!(matches!(observer.terminal(), TerminalTransfer::Observed(r) if r.cancelled));
}

#[test]
fn transfer_worker_finish_persists_one_typed_attempt_including_uncertain_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration-runs.json");
    let service = history_test_service(dir.path());
    let mut observer = TransferObservation::default();
    let reply = observer.observe(transfer_fixture_result(
        TableExecutionOutcome::Committed,
        false,
        false,
    ));
    assert!(!path.exists(), "observation alone does not emit history");
    futures_executor::block_on(async {
        assert_eq!(
            finish_run(
                &service,
                fixture_accepted_transfer("completed"),
                &observer,
                reply
            )
            .await,
            Ok(7)
        );
        let failed = TransferObservation::default();
        failed.write_observer().store(true, Ordering::SeqCst);
        let expected: Result<u64, String> = Err("existing engine reply".into());
        assert_eq!(
            finish_run(
                &service,
                fixture_accepted_transfer("uncertain"),
                &failed,
                expected.clone()
            )
            .await,
            expected
        );
    });
    let reopened = history_test_service(dir.path());
    futures_executor::block_on(async {
        let completed = reopened
            .get_migration_run("completed")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (completed.status.as_str(), completed.outcome.as_str()),
            ("completed", "success")
        );
        assert_eq!(
            (completed.selected_count, completed.committed_count),
            (1, 1)
        );
        assert!(!serde_json::to_string(&completed)
            .unwrap()
            .contains("raw driver"));
        let uncertain = reopened
            .get_migration_run("uncertain")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                uncertain.status.as_str(),
                uncertain.outcome.as_str(),
                uncertain.rollback_outcome.as_str()
            ),
            ("failed", "unknown", "unknown")
        );
        assert_eq!(
            uncertain.source_connection_id.as_deref(),
            Some("owned-source")
        );
    });
}

#[test]
fn transfer_worker_history_write_failure_does_not_reclassify_commit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration-runs.json");
    let service = history_test_service(dir.path());
    let corrupt = b"[{synthetic invalid local history";
    std::fs::write(&path, corrupt).unwrap();
    let mut observer = TransferObservation::default();
    let reply = observer.observe(transfer_fixture_result(
        TableExecutionOutcome::Committed,
        false,
        false,
    ));
    assert_eq!(
        futures_executor::block_on(finish_run(
            &service,
            fixture_accepted_transfer("blocked-write"),
            &observer,
            reply,
        )),
        Ok(7),
        "a definite commit remains a definite commit"
    );
    assert_eq!(std::fs::read(path).unwrap(), corrupt);
}
