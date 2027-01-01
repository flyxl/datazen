use super::{result_columns, result_rows, serialized_size};
use serde_json::json;

#[test]
fn bounded_serializer_stops_before_exceeding_budget() {
    assert_eq!(serialized_size(&json!("abc"), 5), Some(5));
    assert_eq!(serialized_size(&json!("abc"), 4), None);
}

#[test]
fn receipt_reads_driver_rows_and_columns_from_artifact_output() {
    let output = json!({
        "statementIndex": 0,
        "rows": [[42]],
        "columns": [{"name":"answer"}]
    });
    assert_eq!(
        result_columns(&json!([]), Some(&output)),
        Some(&output["columns"])
    );
    assert_eq!(result_rows(&[], Some(&output)), &[json!([42])]);
}
