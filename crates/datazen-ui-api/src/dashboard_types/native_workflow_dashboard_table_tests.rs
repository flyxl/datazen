use super::{NativeWorkflowDashboardOutputError as Error, NativeWorkflowDashboardTable};
use serde_json::json;

#[test]
fn preserves_final_query_order_declared_types_null_and_numbers() {
    let report = json!({
        "columns": [
            {"name":"z", "dataType":"INTEGER", "nullable":false},
            {"name":"a", "dataType":"REAL", "nullable":false},
            {"name":"label", "dataType":"TEXT", "nullable":true},
            {"name":"flag", "dataType":"BOOLEAN", "nullable":true}
        ],
        "rows": [{"a":-2.5,"z":-9,"label":null,"flag":false}],
        "rows_count": 1,
        "truncated": true,
    });
    let table =
        NativeWorkflowDashboardTable::from_completed_output(true, &report.to_string()).unwrap();
    assert_eq!(
        table
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["z", "a", "label", "flag"]
    );
    assert_eq!(table.columns[0].data_type, "INTEGER");
    assert_eq!(
        table.rows,
        vec![vec![json!(-9), json!(-2.5), json!(null), json!(false)]]
    );
    assert!(table.truncated);
}

#[test]
fn refuses_ambiguous_malformed_and_failed_results_without_lossy_fallback() {
    let columns = json!([
        {"name":"x", "dataType":"TEXT", "nullable":true},
        {"name":"x", "dataType":"INTEGER", "nullable":false}
    ]);
    let ambiguous = json!({"columns":columns,"rows":[{"x":12}]});
    assert_eq!(
        NativeWorkflowDashboardTable::from_completed_output(true, &ambiguous.to_string()),
        Err(Error::AmbiguousColumns)
    );
    let matrix = json!({"columns":columns,"rows":[["001",12]]});
    let table =
        NativeWorkflowDashboardTable::from_completed_output(true, &matrix.to_string()).unwrap();
    assert_eq!(table.rows, vec![vec![json!("001"), json!(12)]]);
    assert!(!table.truncated);
    assert_eq!(
        NativeWorkflowDashboardTable::from_completed_output(false, &matrix.to_string()),
        Err(Error::WorkflowFailed)
    );
    let malformed = json!({"columns":columns,"rows":[["short"]]});
    assert_eq!(
        NativeWorkflowDashboardTable::from_completed_output(true, &malformed.to_string()),
        Err(Error::InvalidTable)
    );
    assert_eq!(
        NativeWorkflowDashboardTable::from_completed_output(true, "plain output"),
        Err(Error::NotTabular)
    );
}

#[test]
fn distinguishes_valid_empty_table_and_cap_from_missing_table() {
    let columns = json!([{"name":"n", "dataType":"INTEGER", "nullable":false}]);
    let empty = json!({"columns":columns,"rows":[]});
    let table =
        NativeWorkflowDashboardTable::from_completed_output(true, &empty.to_string()).unwrap();
    assert!(table.rows.is_empty());
    assert!(!table.truncated);
    let rows = (0..501).map(|n| json!([n])).collect::<Vec<_>>();
    let capped = json!({"columns":columns,"rows":rows});
    let table =
        NativeWorkflowDashboardTable::from_completed_output(true, &capped.to_string()).unwrap();
    assert_eq!(table.rows.len(), 500);
    assert_eq!(table.rows.last().unwrap(), &[json!(499)]);
    assert!(table.truncated);
}
