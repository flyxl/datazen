use super::*;
use serde_json::json;

fn step(result: Value) -> StepExecutionResult {
    StepExecutionResult {
        step_id: "query".into(),
        step_type: "query".into(),
        status: WorkflowStepStatus::Success,
        result: Some(result),
        execution_time_ms: 6,
        error: None,
        connection_name: None,
        sql_executed: Some("SELECT 1".into()),
    }
}

#[test]
fn nested_named_rows_borrow_original_values_and_keep_declared_count() {
    let step = step(json!({ "rows": {
        "columns": [{"name": "id", "dataType": "bigint"}, {"name": "id"}, {"name":"missing"}, {"name":"null"}],
        "rows": [{"id": 9007199254740993_u64, "null": null}, ["not a named row"]],
        "rows_count": 2048, "execution_time_ms": 22
    }}));
    let rows = step_rows(&step).unwrap();
    let source = &step.result.as_ref().unwrap()["rows"];
    let raw = &source["rows"][0]["id"];
    for (index, header) in rows.columns.iter().enumerate() {
        let declared = &source["columns"][index];
        assert!(std::ptr::eq(
            header.name,
            declared["name"].as_str().unwrap()
        ));
        assert_eq!(header.data_type, declared["dataType"].as_str());
        if let (Some(kind), Some(original)) = (header.data_type, declared["dataType"].as_str()) {
            assert!(std::ptr::eq(kind, original));
        }
    }
    assert!(std::ptr::eq(raw, rows.cell(0, 0).unwrap()));
    assert!(std::ptr::eq(raw, rows.cell(0, 1).unwrap()));
    assert_eq!(rows.cell(0, 2), None);
    assert_eq!(rows.cell(0, 3), Some(&Value::Null));
    assert_eq!(rows.row(1).collect::<Vec<_>>(), vec![None; 4]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.rows_count(), 2048);
    assert!(rows.is_chartable());
    assert_eq!(
        rows.cell(0, 0).and_then(Value::as_u64),
        Some(9007199254740993)
    );
    assert_eq!(rows.headers().nth(1), Some(("id", "text")));
}

#[test]
fn fallback_column_aliases_borrow_the_original_named_row_keys() {
    let step = step(json!({"columns":[{"name":4}],"rows":[{"客户": "Ada", "count": 1}]}));
    let source = step.result.as_ref().unwrap()["rows"][0]
        .as_object()
        .unwrap();
    let rows = step_rows(&step).unwrap();
    assert_eq!(rows.columns.len(), 2);
    for (i, (name, value)) in source.iter().enumerate() {
        assert!(std::ptr::eq(name.as_str(), rows.columns[i].name));
        assert_eq!(rows.columns[i].data_type, None);
        assert!(std::ptr::eq(rows.cell(0, i).unwrap(), value));
    }
}

#[test]
fn positional_rows_keep_lengths_and_refuse_malformed_tails_after_the_chart_sample() {
    let mut step = step(json!({"columns": [{"name":"label"}, {"name":"value"}],
        "rows": [["客户", null, "beyond the displayed columns"], [""], []]}));
    let rows = step_rows(&step).unwrap();
    assert_eq!(rows.row(0).collect::<Vec<_>>().len(), 3);
    assert_eq!(rows.cell(0, 1), Some(&Value::Null));
    assert_eq!(rows.cell(1, 0).and_then(Value::as_str), Some(""));
    assert_eq!(rows.cell(1, 1), None);
    assert_eq!(rows.row(2).count(), 0);
    let raw = step.result.as_mut().unwrap()["rows"]
        .as_array_mut()
        .unwrap();
    raw.resize(1001, json!(["valid row", 1]));
    raw.push(Value::Bool(false));
    assert!(step_row_layout(&step).is_some());
    assert!(step_rows(&step).is_none());
}

#[test]
fn actual_preview_ignores_extra_object_keys_and_keeps_ragged_array_lengths() {
    let named = step(json!({"columns":[{"name":"a"},{"name":"b"}],
        "rows":[{"a":1,"b":"x","extra":9},{"a":2},[7,8]]}));
    let named = step_rows(&named).unwrap();
    assert_eq!(
        named.row(0).collect::<Vec<_>>(),
        [Some(&json!(1)), Some(&json!("x"))]
    );
    assert_eq!(named.row(1).collect::<Vec<_>>(), [Some(&json!(2)), None]);
    assert_eq!(named.row(2).collect::<Vec<_>>(), [None, None]);

    let array = step(json!({"columns":[{"name":"a"},{"name":"b"}],"rows":[[1,"x"],[2]]}));
    let array = step_rows(&array).unwrap();
    assert_eq!(
        array.row(0).collect::<Vec<_>>(),
        [Some(&json!(1)), Some(&json!("x"))]
    );
    assert_eq!(array.row(1).collect::<Vec<_>>(), [Some(&json!(2))]);
}

#[test]
fn chart_inference_on_borrowed_rows_takes_only_the_first_fifty() {
    let mut cells = vec![json!(["42"]); 50];
    cells.push(json!([{"do not sample": true}]));
    let step = step(json!({"columns":[{"name":"untyped"}],"rows":cells}));
    let rows = step_rows(&step).unwrap();
    assert_eq!(rows.len(), 51);
    assert!(rows.is_chartable());
}

#[test]
fn thousand_row_display_projection_retains_every_original_cell() {
    const N: usize = 1_000;
    let rows: Vec<_> = (0..N)
        .map(|id| {
            json!([
                9_007_199_254_740_993_u64 + id as u64,
                format!("客户-{id:04}-{}", "x".repeat(96)),
                null,
                {"nested": [id, false]}
            ])
        })
        .collect();
    let step = step(json!({"columns":[{"name":"id"}, {"name":"name"},
        {"name":"missing"}, {"name":"data"}], "rows":rows}));
    let source = step.result.as_ref().unwrap()["rows"].as_array().unwrap();
    let borrowed = step_rows(&step).unwrap();
    let mut borrowed_cells = 0;
    for (index, raw) in source.iter().enumerate() {
        for (column, source) in raw.as_array().unwrap().iter().enumerate() {
            let live = borrowed.cell(index, column).unwrap();
            borrowed_cells += usize::from(std::ptr::eq(source, live));
        }
    }
    assert_eq!(borrowed_cells, N * 4);
    assert_eq!(borrowed.len(), N);
}

#[test]
fn the_shared_status_presenter_uses_real_semantic_colors_in_both_themes() {
    for dark in [false, true] {
        let k = crate::ui::kit::kit(dark);
        for (status, ink) in [
            (WorkflowStepStatus::Success, k.c.success.fg),
            (WorkflowStepStatus::Skipped, k.c.warning.fg),
            (WorkflowStepStatus::Failed, k.c.danger.fg),
            (WorkflowStepStatus::TimedOut, k.c.danger.fg),
        ] {
            assert_eq!(step_status_ink(status, k), ink);
        }
        assert_ne!(k.c.success.fg, k.c.warning.fg);
        assert_ne!(k.c.success.fg, k.c.danger.fg);
        assert_ne!(k.c.warning.fg, k.c.danger.fg);
    }
}
