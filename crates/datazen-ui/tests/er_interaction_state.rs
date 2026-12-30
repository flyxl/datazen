use datazen_ui::views::er::edge_labels::{fit_edge_label, label_fits};

#[test]
fn edge_labels_keep_a_single_column_label_when_it_fits() {
    // A 110px gap holds about 16 characters — every plain foreign key.
    let columns = vec!["user_id".to_owned()];
    assert_eq!(fit_edge_label(&columns, 110.0), "user_id");
}

#[test]
fn edge_labels_summarise_a_composite_label_that_would_not_fit() {
    // `tenant_id, account_id` needs 138px and would overlap the nodes.
    let columns = vec!["tenant_id".to_owned(), "account_id".to_owned()];
    assert_eq!(fit_edge_label(&columns, 110.0), "tenant_id +1");
}

#[test]
fn edge_labels_keep_a_composite_label_that_does_fit() {
    let columns = vec!["a".to_owned(), "b".to_owned()];
    assert_eq!(fit_edge_label(&columns, 110.0), "a, b");
}

#[test]
fn edge_labels_truncate_when_even_the_summary_is_too_wide() {
    let columns = vec!["a_very_long_column_name".to_owned(), "another".to_owned()];
    let label = fit_edge_label(&columns, 60.0);
    assert!(label_fits(Some(&label), 60.0));
    assert!(label.ends_with('…'));
}

#[test]
fn edge_labels_always_produce_a_label_that_fits_the_gap() {
    let columns = vec![
        "tenant_identifier".to_owned(),
        "account_identifier".to_owned(),
        "region_identifier".to_owned(),
    ];
    for gap in [20.0, 40.0, 60.0, 110.0, 200.0] {
        let label = fit_edge_label(&columns, gap);
        assert!(
            label_fits(Some(&label), gap),
            "label {label:?} must fit gap {gap}"
        );
    }
}

#[test]
fn edge_labels_return_nothing_for_a_relationship_with_no_columns() {
    assert_eq!(fit_edge_label(&[], 110.0), "");
}

#[test]
fn edge_labels_absent_labels_never_fit() {
    assert!(!label_fits(None, 110.0));
    assert!(!label_fits(Some(""), 110.0));
    assert!(label_fits(Some("user_id"), 110.0));
}
