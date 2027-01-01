use super::*;
use serde_json::json;

#[test]
fn names_values_alias_order_and_missing_cells_match_the_workflow_json_contract() {
    let columns: Vec<_> = [
        ("picked", "integer"),
        ("exact", "bigint"),
        ("exact_min", "bigint"),
        ("decimal", "decimal"),
        ("blob", "blob"),
        ("array", "json"),
        ("object", "json"),
        ("picked", "integer"),
        ("tail", "text"),
    ]
    .into_iter()
    .map(|(name, kind)| json!({ "name": name, "dataType": kind, "nullable": true }))
    .collect();
    let rows = json!([
        [10, i64::MAX, i64::MIN, "12345678901234567890.1200", [0, 255], [0, 255],
            {"label": "原样", "details": [null, false, 7]}, 84, "", "ignored extra cell"],
        [13, null],
        []
    ]);
    let first = json!({
        "sql": "fixture", "columns": columns, "rows": rows, "rowsAffected": null,
        "executionTimeMs": 123, "truncated": true
    });
    let discarded = json!({
        "sql": "later", "columns": [], "rows": [], "rowsAffected": null,
        "executionTimeMs": 456
    });
    let report =
        normalize_query_result(json!({ "results": [first, discarded], "totalTimeMs": 579 }))
            .expect("the legacy dynamic envelope is still accepted");
    assert_eq!(
        report,
        json!({
            "rows": [
                {"picked": 84, "exact": i64::MAX, "exact_min": i64::MIN,
                 "decimal": "12345678901234567890.1200", "blob": [0, 255], "array": [0, 255],
                 "object": {"label": "原样", "details": [null, false, 7]}, "tail": ""},
                {"picked": null, "exact": null, "exact_min": null, "decimal": null, "blob": null,
                 "array": null, "object": null, "tail": null},
                {"picked": null, "exact": null, "exact_min": null, "decimal": null, "blob": null,
                 "array": null, "object": null, "tail": null},
            ],
            "rows_count": 3,
            "columns": columns,
            "execution_time_ms": 123,
            "truncated": true,
        })
    );
}

#[test]
fn empty_statement_and_invalid_envelope_remain_distinct() {
    let empty = normalize_query_result(json!({
        "results": [{
            "sql": "SELECT 1 WHERE 0", "columns": [], "rows": [],
            "rowsAffected": null, "executionTimeMs": 0
        }],
        "totalTimeMs": 0,
    }))
    .unwrap();
    assert_eq!(empty["rows"], json!([]));
    assert_eq!(empty["rows_count"], json!(0));
    assert_eq!(empty["truncated"], json!(false));
    assert_eq!(
        normalize_query_result(json!({"results": [], "totalTimeMs": 0})).unwrap_err(),
        "Query command returned no statement result"
    );
    let error = normalize_query_result(json!({"results": 44, "totalTimeMs": 0})).unwrap_err();
    assert!(error.starts_with("failed to decode query command result:"));
}
