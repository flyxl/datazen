use super::*;

#[test]
fn changed_column_metadata_counts_rows_not_occurrences_and_bounds_output() {
    let first = vec!["note".to_owned(), "qty".to_owned(), "note".to_owned()];
    let second = vec!["note".to_owned(), "x".repeat(129), "bad\nname".to_owned()];
    assert_eq!(
        changed_column_summary([first.as_slice(), second.as_slice()].into_iter()),
        (vec![("note".to_owned(), 2), ("qty".to_owned(), 1)], 2)
    );
    let many: Vec<_> = (0..27).map(|i| format!("column_{i:02}")).collect();
    let (visible, omitted) = changed_column_summary([many.as_slice()].into_iter());
    assert_eq!(visible.len(), 24);
    assert_eq!(omitted, 3);
    assert_eq!(visible[0], ("column_00".to_owned(), 1));
}
