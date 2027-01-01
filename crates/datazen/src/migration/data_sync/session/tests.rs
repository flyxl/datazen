use datazen_driver_api::Value;

use super::*;
use crate::migration::data_sync::model::{
    Endpoint, RowChange, SyncOptions, SyncTask, TableMapping, TableResult,
};

fn task() -> SyncTask {
    SyncTask::new(
        "task-1",
        Endpoint::new("a", "db_a", None),
        Endpoint::new("b", "db_b", None),
        SyncOptions::default(),
        vec![TableMapping::auto("users")],
    )
    .unwrap()
}

fn diff_result() -> ComparisonResult {
    let opts = SyncOptions::default();
    ComparisonResult::new(vec![TableResult::matched(
        "users",
        "users",
        vec![RowChange::insert(
            vec![Value::Integer(1)],
            vec![Some(Value::Integer(1))],
            &opts,
        )],
    )])
}

#[test]
fn compare_review_execute_happy_path() {
    let mut session = SyncSession::new(task());
    assert_eq!(session.phase, SyncPhase::Draft);
    session.configure().unwrap();
    session.start_compare().unwrap();
    assert!(SyncSession::new(task())
        .start_compare()
        .unwrap_err()
        .to_string()
        .contains("DRAFT"));
    session.finish_compare(diff_result()).unwrap();
    session.begin_review().unwrap();
    let set = session.generate_change_set().unwrap();
    assert_eq!(set.insert_count(), 1);
    session.start_revalidate().unwrap();
    session.start_execute().unwrap();
    session.complete().unwrap();
    assert_eq!(session.phase, SyncPhase::Completed);
}

#[test]
fn cannot_review_without_comparison() {
    let mut session = SyncSession::new(task());
    session.configure().unwrap();
    session.start_compare().unwrap();
    session.finish_compare(ComparisonResult::default()).unwrap();
    session.comparison = None;
    assert!(session.begin_review().is_err());
}

#[test]
fn cannot_revalidate_empty_changeset() {
    let mut session = SyncSession::new(task());
    session.configure().unwrap();
    session.start_compare().unwrap();
    session.finish_compare(ComparisonResult::default()).unwrap();
    session.begin_review().unwrap();
    session.generate_change_set().unwrap();
    assert!(session.start_revalidate().is_err());
}

#[test]
fn comparing_cannot_execute() {
    let mut session = SyncSession::new(task());
    session.configure().unwrap();
    session.start_compare().unwrap();
    assert!(session.start_execute().is_err());
    assert!(session.start_revalidate().is_err());
    session.cancel().unwrap();
    session.reset_to_draft().unwrap();
    assert_eq!(session.phase, SyncPhase::Draft);
    assert!(session.comparison.is_none());
}

#[test]
fn failure_and_rollback_paths() {
    let mut session = SyncSession::new(task());
    session.configure().unwrap();
    session.start_compare().unwrap();
    session.fail_compare("timeout").unwrap();
    assert_eq!(session.phase, SyncPhase::CompareFailed);
    session.start_compare().unwrap();
    session.finish_compare(diff_result()).unwrap();
    session.begin_review().unwrap();
    session.generate_change_set().unwrap();
    session.fail_validation().unwrap();
    assert_eq!(session.phase, SyncPhase::ValidationFailed);
    session.go_ready_after_validation_fail();
    session.start_revalidate().unwrap();
    session.start_execute().unwrap();
    session.fail_execution().unwrap();
    session.rollback().unwrap();
    assert_eq!(session.phase, SyncPhase::RolledBack);
}
