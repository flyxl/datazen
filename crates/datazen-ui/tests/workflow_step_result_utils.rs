
use serde_json::{json, Value};

use datazen_ui::views::{
    extract_step_column_names, step_rows, StepColumn, StepExecutionResult, WorkflowStepStatus,
};

fn step(result: Option<Value>) -> StepExecutionResult {
    StepExecutionResult {
        step_id: "step".to_owned(),
        step_type: "query".to_owned(),
        status: WorkflowStepStatus::Success,
        result,
        execution_time_ms: 7,
        error: None,
        connection_name: None,
        sql_executed: None,
    }
}

#[test]
fn views_use_the_original_api_report_and_its_typed_workflow_statuses() {
    for (wire, status) in [
        ("success", WorkflowStepStatus::Success),
        ("failed", WorkflowStepStatus::Failed),
        ("skipped", WorkflowStepStatus::Skipped),
        ("timed_out", WorkflowStepStatus::TimedOut),
    ] {
        let decoded = serde_json::from_value::<datazen_ui_api::StepStatus>(json!(wire)).unwrap();
        assert_eq!(decoded, status);
        assert_eq!(serde_json::to_value(decoded).unwrap(), json!(wire));
    }
    for invalid in ["bogus", ""] {
        assert!(serde_json::from_value::<WorkflowStepStatus>(json!(invalid)).is_err());
    }

    let report = datazen_ui_api::WorkflowExecutionResult {
        success: true,
        final_output: "finished".into(),
        steps: vec![step(Some(json!({"columns": [{"name": "id"}], "rows": [[9007199254740993_u64]]})))],
        total_time_ms: 42,
        error: None,
    };
    let steps = report.steps.as_ptr();
    let report: datazen_ui::views::WorkflowExecutionResult = report;
    assert_eq!(report.steps.as_ptr(), steps);
    assert_eq!(report.steps[0].step_type, "query");
    let rows = step_rows(&report.steps[0]).expect("the original values are present");
    assert!(rows.is_chartable());
    assert_eq!(
        report.steps[0].result.as_ref().unwrap()["rows"][0][0].as_u64(),
        Some(9007199254740993),
    );
}


#[test]
fn extract_step_column_names_prefers_declared_columns_then_row_keys_then_nothing() {
    let declared = json!({
        "columns": [
            { "name": "a", "dataType": "integer" },
            { "name": "b" }
        ],
        "rows": [{ "a": 1, "b": 2, "c": 3 }]
    });
    assert_eq!(
        extract_step_column_names(&declared),
        vec![
            StepColumn {
                name: "a",
                data_type: Some("integer")
            },
            StepColumn {
                name: "b",
                data_type: None
            },
        ]
    );
    let undeclared = json!({ "columns": [], "rows": [{ "b": 2, "a": 1 }] });
    let cols = extract_step_column_names(&undeclared);
    assert_eq!(cols.len(), 2);
    assert!(cols.iter().any(|c| c.name == "a" && c.data_type.is_none()));
    assert!(cols.iter().any(|c| c.name == "b"));
    assert!(extract_step_column_names(&json!({})).is_empty());
    assert!(extract_step_column_names(&json!({ "rows": [] })).is_empty());
    assert!(extract_step_column_names(&json!({ "rows": [[1, 2]] })).is_empty());
}


#[test]
fn step_rows_refuses_missing_rows_columns_or_scalar_rows() {
    assert!(step_rows(&step(None)).is_none());
    assert!(step_rows(&step(Some(json!({})))).is_none());
    assert!(step_rows(&step(Some(json!({ "columns": [{ "name": "a" }] })))).is_none());
    assert!(step_rows(&step(Some(json!({ "rows": [] })))).is_none());
    let scalar_row = json!({ "columns": [{ "name": "a" }], "rows": [5] });
    assert!(step_rows(&step(Some(scalar_row))).is_none());
}

#[test]
fn the_preview_keeps_declared_column_order_defaults_and_duplicate_aliases() {
    let declared = step(Some(json!({
        "columns": [ {"name":"客户"}, {"name":"value", "dataType":"integer"}, {"name":"客户"} ],
        "rows": [ {"客户":"Ada", "value":1, "ignored":"extra"} ]
    })));
    let preview = step_rows(&declared).expect("the displayed report accepts its object rows");
    assert_eq!(preview.headers().collect::<Vec<_>>(),
               [("客户", "text"), ("value", "integer"), ("客户", "text")]);
    assert_eq!(preview.len(), 1);
    assert!(preview.is_chartable());
}

#[test]
fn a_zero_row_report_keeps_declared_headers_but_has_no_chartable_data() {
    let empty = step(Some(json!({"columns":[{"name":"value","dataType":"integer"}],"rows":[]})));
    let preview = step_rows(&empty).expect("declared columns still describe a zero-row result");
    assert_eq!(preview.headers().collect::<Vec<_>>(), [("value", "integer")]);
    assert_eq!(preview.rows_count(), 0);
    assert!(preview.is_empty());
    assert!(!preview.is_chartable());
}


#[test]
fn the_preview_uses_the_hosts_row_count_without_materializing_rows() {
    let counted = step(Some(json!({
        "columns": [{ "name": "a", "dataType": "integer" }],
        "rows": [{ "a": 1 }, { "a": 2 }],
        "rows_count": 57
    })));
    let preview = step_rows(&counted).expect("the preview converts");
    assert_eq!(preview.rows_count(), 57);
    assert_eq!(preview.len(), 2);
    assert_eq!(
        preview.headers().collect::<Vec<_>>(),
        vec![("a", "integer")]
    );
    let uncounted = step(Some(json!({ "columns": [{ "name": "a" }], "rows": [{ "a": 1 }] })));
    let preview = step_rows(&uncounted).expect("the preview converts");
    assert_eq!(preview.rows_count(), 1);
    assert_eq!(
        preview.headers().collect::<Vec<_>>(),
        vec![("a", "text")]
    );
}


#[test]
fn the_second_null_guard_holds_even_when_rows_are_present() {
    assert!(step_rows(&step(Some(json!({ "rows": [[1, 2]] })))).is_none());
    assert!(step_rows(&step(Some(json!({ "rows": [5] })))).is_none());
}

#[test]
fn nameless_column_entries_are_dropped_and_the_row_keys_take_over() {
    let nameless = json!({
        "columns": [{ "dataType": "integer" }],
        "rows": [{ "a": 1 }]
    });
    assert_eq!(
        extract_step_column_names(&nameless),
        vec![StepColumn {
            name: "a",
            data_type: None
        }]
    );
    let mixed = json!({
        "columns": [{ "name": "a" }, { "name": 5 }],
        "rows": [{ "a": 1 }]
    });
    assert_eq!(
        extract_step_column_names(&mixed),
        vec![StepColumn {
            name: "a",
            data_type: None
        }]
    );
}

#[test]
fn an_empty_data_type_string_defaults_like_reacts_falsy_or() {
    let declared_empty = step(Some(json!({
        "columns": [{ "name": "a", "dataType": "" }],
        "rows": [{ "a": 1 }]
    })));
    let preview = step_rows(&declared_empty).expect("the preview converts");
    assert_eq!(
        preview.headers().collect::<Vec<_>>(),
        vec![("a", "text")]
    );
}

#[test]
fn chartability_infers_the_declared_and_sampled_ladder() {
    let chartable = |step: StepExecutionResult| step_rows(&step).expect("the preview converts").is_chartable();
    let declared = |dt: &str| step(Some(json!({
        "columns": [{ "name": "a", "dataType": dt }],
        "rows": [{ "a": "x" }]
    })));
    for dt in [
        "int", "serial", "double", "numeric", "decimal", "real", "float", "money", "bigint",
    ] {
        assert!(
            chartable(declared(dt)),
            "a declared `{dt}` column is numeric, so the result is chartable"
        );
    }
    let declared_numeric = |dt: &str| step(Some(json!({
        "columns": [{ "name": "a", "dataType": dt }],
        "rows": [{ "a": 1 }]
    })));
    assert!(!chartable(declared_numeric("boolean")));
    assert!(!chartable(declared_numeric("timestamp")));
    assert!(!chartable(declared_numeric("date")));
    assert!(!chartable(declared_numeric("time")));

    let sampled = |values: Vec<Value>| {
        let rows: Vec<Value> = values.into_iter().map(|v| json!({ "a": v })).collect();
        step(Some(json!({ "rows": rows })))
    };
    assert!(chartable(sampled(vec![json!(1), json!(2.5)])));
    assert!(chartable(sampled(vec![json!("3.5"), json!(" -7 ")])));
    assert!(!chartable(sampled(vec![json!("x"), json!("y")])));
    assert!(!chartable(sampled(vec![json!(true), json!(false)])));
    assert!(!chartable(sampled(vec![json!("")])));
    assert!(!chartable(sampled(vec![json!("NaN")])));
    assert!(chartable(sampled(vec![json!(null), json!(3)])));
    assert!(!chartable(sampled(vec![json!(null)])));
    let empty_rows = step(Some(json!({
        "columns": [{ "name": "a", "dataType": "integer" }],
        "rows": []
    })));
    let preview = step_rows(&empty_rows).expect("the preview converts");
    assert!(!preview.is_chartable(), "no rows → not chartable");
}

#[test]
fn chartability_samples_only_the_first_fifty_rows() {
    let rows = |numeric: usize| -> Vec<Value> {
        (1..=numeric).map(|i| json!({ "a": i })).collect()
    };
    let mut beyond_rows = rows(50);
    beyond_rows.push(json!({ "a": "x" }));
    let beyond = step(Some(json!({ "rows": beyond_rows })));
    let preview = step_rows(&beyond).expect("the preview converts");
    assert!(
        preview.is_chartable(),
        "the 51st row is outside React's 50-row sample window"
    );
    let mut inside_rows = rows(49);
    inside_rows.push(json!({ "a": "x" }));
    let inside = step(Some(json!({ "rows": inside_rows })));
    let preview = step_rows(&inside).expect("the preview converts");
    assert!(
        !preview.is_chartable(),
        "the 50th row is inside React's 50-row sample window"
    );
}
