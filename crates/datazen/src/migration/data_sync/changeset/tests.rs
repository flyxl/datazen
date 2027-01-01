use datazen_driver_api::Value;

use super::*;
use crate::migration::data_sync::model::{RowChange, SyncOptions, TableResult};

fn key(n: i64) -> Vec<Value> {
    vec![Value::Integer(n)]
}

fn row(n: i64) -> Vec<Option<Value>> {
    vec![Some(Value::Integer(n))]
}

#[test]
fn changeset_excludes_unselected_deletes_and_unchanged() {
    let opts = SyncOptions::default();
    let users = TableResult::matched(
        "users",
        "users",
        vec![
            RowChange::insert(key(1), row(1), &opts),
            RowChange::update(key(2), row(2), row(20), vec!["n".into()], &opts),
            RowChange::delete(key(3), row(3), &opts),
            RowChange::unchanged(key(4), row(4), row(4)),
        ],
    );
    let skip = TableResult::incompatible("logs", "logs", "no pk");
    let cmp = ComparisonResult::new(vec![users, skip]);
    let set = ChangeSet::from_comparison("task-1", &cmp, &opts);
    assert_eq!(set.insert_count(), 1);
    assert_eq!(set.update_count(), 1);
    assert_eq!(set.delete_count(), 0);
    assert_eq!(set.total_changes(), 2);
    assert!(!set.requires_delete_confirmation());
    set.validate_executable().unwrap();
}

#[test]
fn selected_delete_enters_changeset_only_when_option_on() {
    let mut opts = SyncOptions::default();
    opts.delete = true;
    let mut del = RowChange::delete(key(3), row(3), &opts);
    assert!(!del.selected);
    del.selected = true;
    let table = TableResult::matched("users", "clients", vec![del]);
    let set = ChangeSet::from_comparison("t", &ComparisonResult::new(vec![table]), &opts);
    assert_eq!(set.delete_count(), 1);
    assert!(set.requires_delete_confirmation());
    assert_eq!(set.tables[0].target_table, "clients");
}

#[test]
fn empty_changeset_is_not_executable() {
    let set = ChangeSet::empty("t");
    assert!(set.is_empty());
    assert!(set.validate_executable().is_err());
    let opts = SyncOptions::default();
    let table = TableResult::matched(
        "users",
        "users",
        vec![RowChange::unchanged(key(1), row(1), row(1))],
    );
    let set = ChangeSet::from_comparison("t", &ComparisonResult::new(vec![table]), &opts);
    assert!(set.is_empty());
    assert!(set.validate_executable().is_err());
}

#[test]
fn unselected_insert_is_dropped() {
    let opts = SyncOptions::default();
    let mut ins = RowChange::insert(key(1), row(1), &opts);
    ins.selected = false;
    let table = TableResult::matched("users", "users", vec![ins]);
    let set = ChangeSet::from_comparison("t", &ComparisonResult::new(vec![table]), &opts);
    assert!(set.is_empty());
}
