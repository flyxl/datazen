use super::*;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};

fn mock_handle() -> ConnectionHandle {
    ConnectionHandle {
        id: "conn-1".into(),
        pool_id: "pool-1".into(),
    }
}

fn mock_driver(atomicity: DdlAtomicity) -> std::sync::Arc<MockDriver> {
    MockDriver::new(
        "postgres",
        MockDriverOptions {
            ddl_atomicity: Some(atomicity),
            ..Default::default()
        },
    )
}

#[tokio::test]
async fn test_tester_transactional_scope_begins_and_commits() {
    let driver = mock_driver(DdlAtomicity::Transactional);
    let handle = mock_handle();

    let scope = TransactionScope::begin(driver.as_ref(), &handle)
        .await
        .unwrap();
    assert_eq!(scope.atomicity(), DdlAtomicity::Transactional);
    assert!(scope.is_transactional());
    scope.commit().await.unwrap();
}

#[tokio::test]
async fn test_tester_auto_commit_scope_skips_begin() {
    let driver = mock_driver(DdlAtomicity::AutoCommitPerStatement);
    let handle = mock_handle();

    let scope = TransactionScope::begin(driver.as_ref(), &handle)
        .await
        .unwrap();
    assert_eq!(scope.atomicity(), DdlAtomicity::AutoCommitPerStatement);
    assert!(!scope.is_transactional());
    scope.commit().await.unwrap();
}

#[tokio::test]
async fn test_tester_unknown_atomicity_skips_begin() {
    let driver = mock_driver(DdlAtomicity::Unknown);
    let handle = mock_handle();

    let scope = TransactionScope::begin(driver.as_ref(), &handle)
        .await
        .unwrap();
    assert_eq!(scope.atomicity(), DdlAtomicity::Unknown);
    assert!(!scope.is_transactional());
    scope.rollback().await.unwrap();
}

/// The happy path stays happy: a driver that accepts the rollback still
/// yields `Ok`, so the fix cannot be satisfied by failing everything.
#[tokio::test]
async fn rollback_reports_ok_when_the_driver_accepts_it() {
    let driver = mock_driver(DdlAtomicity::Transactional);
    let handle = mock_handle();

    let scope = TransactionScope::begin(driver.as_ref(), &handle)
        .await
        .unwrap();
    scope.rollback().await.unwrap();
}

/// A rollback the driver could not perform leaves the transaction in an
/// unknown state. `commit` has always reported such a failure; `rollback`
/// used to swallow it and answer `Ok`, which told the caller — and
/// `schema_diff/deploy.rs`, which downgrades to `DeployStatus::Unknown` on
/// a rollback error — that the transaction was closed when it may not be.
#[tokio::test]
async fn rollback_reports_a_failed_rollback() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            ddl_atomicity: Some(DdlAtomicity::Transactional),
            rollback_error_on_call: Some(1),
            rollback_error: Some("rollback lost its acknowledgement".into()),
            ..Default::default()
        },
    );
    let handle = mock_handle();

    let scope = TransactionScope::begin(driver.as_ref(), &handle)
        .await
        .unwrap();
    let err = scope.rollback().await.unwrap_err();
    assert!(
        err.contains("rollback lost its acknowledgement"),
        "the driver failure must reach the caller verbatim, got: {err}"
    );
}

/// An auto-commit dialect never opens a transaction, so there is nothing to
/// roll back and nothing that can fail.
#[tokio::test]
async fn rollback_of_a_non_transactional_scope_is_unaffected() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            ddl_atomicity: Some(DdlAtomicity::AutoCommitPerStatement),
            rollback_error_on_call: Some(1),
            ..Default::default()
        },
    );
    let handle = mock_handle();

    let scope = TransactionScope::begin(driver.as_ref(), &handle)
        .await
        .unwrap();
    assert!(!scope.is_transactional());
    scope.rollback().await.unwrap();
}
