use super::*;
use crate::migration::data_sync::changeset::ChangeSet;
use crate::migration::data_sync::model::{ComparisonResult, SyncOptions};

fn i(n: i64) -> Option<Value> {
    Some(Value::Integer(n))
}
fn s(v: &str) -> Option<Value> {
    Some(Value::String(v.into()))
}

#[test]
fn compare_apply_recompare_is_zero_with_deletes() {
    let mut options = SyncOptions::default();
    options.delete = true;
    let cols = vec!["id".into(), "name".into()];
    let pk = vec![0usize];
    let source = vec![vec![i(1), s("a")], vec![i(2), s("b2")], vec![i(3), s("c")]];
    let target = vec![vec![i(2), s("b")], vec![i(4), s("d")]];

    let first = compare_sorted_rows(&source, &target, &pk, &cols, &options).unwrap();
    assert!(first.iter().any(|r| r.operation == ChangeOperation::Insert));
    assert!(first.iter().any(|r| r.operation == ChangeOperation::Update));
    assert!(first.iter().any(|r| r.operation == ChangeOperation::Delete));

    let mut selected = first.clone();
    for row in &mut selected {
        if row.operation == ChangeOperation::Delete {
            row.selected = true;
        }
    }
    let table = TableResult::matched("users", "users", selected);
    let set = ChangeSet::from_comparison("t", &ComparisonResult::new(vec![table]), &options);
    assert!(!set.is_empty());

    let mut target_map = rows_to_map(&target, &pk).unwrap();
    let applied =
        apply_changeset_to_rows(&mut target_map, &set.tables[0].changes, &pk).unwrap();
    assert!(applied >= 3);

    let target_after = map_to_sorted_rows(&target_map, &pk);
    let second = recompare_table(&source, &target_after, &pk, &cols, &options).unwrap();
    assert_eq!(remaining_mutating_changes(&second), 0);
    assert_eq!(second.unchanged_row_count(), source.len());
}

#[test]
fn without_selecting_deletes_recompare_still_has_deletes() {
    let options = SyncOptions::default();
    let cols = vec!["id".into(), "name".into()];
    let pk = vec![0usize];
    let source = vec![vec![i(1), s("a")]];
    let target = vec![vec![i(1), s("a")], vec![i(9), s("gone")]];
    let first = compare_sorted_rows(&source, &target, &pk, &cols, &options).unwrap();
    let table = TableResult::matched("t", "t", first);
    let set = ChangeSet::from_comparison("t", &ComparisonResult::new(vec![table]), &options);
    let mut target_map = rows_to_map(&target, &pk).unwrap();
    apply_changeset_to_rows(
        &mut target_map,
        set.tables
            .get(0)
            .map(|t| t.changes.as_slice())
            .unwrap_or(&[]),
        &pk,
    )
    .unwrap();
    let second = recompare_table(
        &source,
        &map_to_sorted_rows(&target_map, &pk),
        &pk,
        &cols,
        &options,
    )
    .unwrap();
    assert_eq!(second.delete_count(), 1);
    assert_eq!(second.insert_count(), 0);
    assert_eq!(second.update_count(), 0);
}
