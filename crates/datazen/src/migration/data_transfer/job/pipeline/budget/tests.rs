use super::*;

#[test]
fn budget_refuses_an_overrun_without_accounting_it() {
    let mut budget = PipelineBudget::new();
    assert!(budget.try_account(budget.capacity()));
    assert!(!budget.try_account(1), "an overrun must be refused");
    assert_eq!(budget.used(), budget.capacity());
    assert_eq!(budget.max_used(), budget.capacity());
}

#[test]
fn budget_reservation_never_exceeds_capacity() {
    let mut budget = PipelineBudget::new();
    budget.observe_page(3 * 1024 * 1024, 2);
    let reserved = budget.reserve_page(4);
    assert!(
        budget.used() <= budget.capacity(),
        "a reservation may not push the account over capacity"
    );
    budget.release(reserved);
    assert_eq!(budget.used(), 0);
}

#[test]
fn affordable_rows_narrow_the_window_but_keep_one_row() {
    let mut budget = PipelineBudget::new();
    assert_eq!(budget.affordable_rows(500), 500);
    budget.observe_page(6 * 1024 * 1024, 2);
    assert_eq!(
        budget.affordable_rows(500),
        1,
        "3 MiB rows leave room for one row per page"
    );
    assert_eq!(budget.affordable_rows(0), 1, "never narrows to zero");
}

#[test]
fn row_estimate_decays_but_follows_the_latest_page() {
    let mut budget = PipelineBudget::new();
    budget.observe_page(4096, 2);
    assert_eq!(budget.row_bytes(), 4096);
    budget.observe_page(16, 2);
    assert_eq!(
        budget.row_bytes(),
        3584,
        "one tiny page cannot erase history"
    );
    budget.observe_page(1_000_000, 2);
    assert_eq!(budget.row_bytes(), 1_000_000, "the latest page wins upward");
}

#[test]
fn value_bytes_charges_the_encoded_size_of_every_value() {
    let payload = serde_json::json!({"payload": [1, 2, 3]});
    let json = Value::Json(payload.clone());
    assert_eq!(
        value_bytes(Some(&json)),
        payload.to_string().len(),
        "JSON must be charged its encoded size"
    );
    let text = "2026-07-01 00:00:00.000+00";
    assert_eq!(
        value_bytes(Some(&Value::Timestamp(text.to_string()))),
        text.len(),
        "a timestamp is charged its text length"
    );
    assert_eq!(value_bytes(Some(&Value::Integer(7))), 8);
    assert_eq!(value_bytes(Some(&Value::Bool(true))), 1);
    assert_eq!(value_bytes(Some(&Value::Null)), 0);
    assert_eq!(value_bytes(None), 0);
}
