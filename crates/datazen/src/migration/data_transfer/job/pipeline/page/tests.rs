use super::*;
use datazen_driver_api::Value;

#[test]
fn prepared_page_release_drops_the_source_rows_only() {
    let mut budget = PipelineBudget::new();
    assert!(budget.try_account(4096));
    let mut page = PreparedPage {
        rows: vec![vec![Some(Value::Null)]],
        projected: vec![vec![Some(Value::Null)]],
        requested_rows: 1,
        page_bytes: 4096,
        converted_bytes: 0,
    };
    page.release_source_rows(&mut budget);
    assert_eq!(budget.used(), 0);
    assert!(page.projected.len() == 1, "converted rows stay in flight");
}
