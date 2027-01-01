use super::{materialize, step_row_layout, validate_rows, Feedback, StepExecutionResult};
use datazen_ui_api::StepStatus;
use serde_json::{json, Value};

fn loaded(payload: Value) -> StepExecutionResult {
    StepExecutionResult {
        step_id: "selected-step".into(),
        step_type: "query".into(),
        status: StepStatus::Success,
        result: Some(payload),
        execution_time_ms: 7,
        error: None,
        connection_name: None,
        sql_executed: None,
    }
}

#[test]
fn the_real_csv_submit_projection_keeps_displayed_order_and_exact_original_cells() {
    let step = loaded(json!({"rows": {
        "columns": [{"name":"id"},{"name":"客户"},{"name":"id"},{"name":"missing"},{"name":"empty"}],
        "rows": [{"id":9007199254740993_u64,"客户":"甲,\"乙\"","empty":""},
                 {"id":1,"客户":null,"missing":false,"empty":null}]
    }}));
    assert!(validate_rows(&step).is_ok());
    let table = materialize(step_row_layout(&step).unwrap());
    assert_eq!(table.columns, ["id", "客户", "id", "missing", "empty"]);
    assert_eq!(
        table.rows,
        [
            [
                json!(9007199254740993_u64),
                json!("甲,\"乙\""),
                json!(9007199254740993_u64),
                Value::Null,
                json!("")
            ],
            [json!(1), Value::Null, json!(1), json!(false), Value::Null],
        ]
    );
}

#[test]
fn the_real_csv_guard_rejects_empty_and_malformed_trailing_rows() {
    let empty = loaded(json!({"columns":[{"name":"value"}],"rows":[]}));
    assert!(matches!(validate_rows(&empty), Err(Feedback::Unavailable)));
    let mut rows = vec![json!([1]); 1001];
    rows.push(json!({"value":"not a positional row"}));
    let malformed = loaded(json!({"columns":[{"name":"value"}],"rows":rows}));
    assert!(matches!(
        validate_rows(&malformed),
        Err(Feedback::Unavailable)
    ));
}
