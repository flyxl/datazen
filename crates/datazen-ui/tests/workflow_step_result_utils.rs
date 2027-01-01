//! The canonical step contract and borrowed workflow result projections.

use serde_json::{json, Value};

use datazen_ui::views::{
    extract_step_column_names, step_rows, StepColumn, StepExecutionResult, WorkflowStepStatus,
};

/// The probe's step: a query step carrying the raw result JSON the host's
/// engine would send (React's `StepExecutionResult.result`), the step's own
/// clock, and nothing else.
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

// ---- extractStepColumnNames: the branch order --------------------------------

#[test]
fn extract_step_column_names_prefers_declared_columns_then_row_keys_then_nothing() {
    // Branch one: a non-empty columns array wins — dataType and all — even
    // when the rows carry more keys than the declaration names.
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
    // An empty columns array is not a declaration (React's `cols.length > 0`):
    // the first row object's keys take over.
    let undeclared = json!({ "columns": [], "rows": [{ "b": 2, "a": 1 }] });
    let cols = extract_step_column_names(&undeclared);
    assert_eq!(cols.len(), 2);
    assert!(cols.iter().any(|c| c.name == "a" && c.data_type.is_none()));
    assert!(cols.iter().any(|c| c.name == "b"));
    // Branch three: nothing to extract.
    assert!(extract_step_column_names(&json!({})).is_empty());
    assert!(extract_step_column_names(&json!({ "rows": [] })).is_empty());
    // Array-shaped rows have no object keys to fall back to.
    assert!(extract_step_column_names(&json!({ "rows": [[1, 2]] })).is_empty());
}

// ---- the actual borrowed projection ---------------------------------------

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

// ---- the preview the panel consumes -------------------------------------------

#[test]
fn the_preview_uses_the_hosts_row_count_without_materializing_rows() {
    // The loaded rows and the host's displayed count are distinct.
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
    // Without a host count the preview counts the rows it actually carries,
    // and an undeclared column arrives re-typed with React's 'text' default.
    let uncounted = step(Some(json!({ "columns": [{ "name": "a" }], "rows": [{ "a": 1 }] })));
    let preview = step_rows(&uncounted).expect("the preview converts");
    assert_eq!(preview.rows_count(), 1);
    assert_eq!(
        preview.headers().collect::<Vec<_>>(),
        vec![("a", "text")]
    );
}

// ---- T174 audit: the pins the mutation round added -------------------------
//
// The audit's mutation round found the chartability slice entirely unpinned
// (no probe above reached `StepRows::is_chartable`), plus three narrower gaps:
// the second null guard's rows-present leg, the nameless-column drop, and
// React's falsy `||` on the default column type. These pins close them.

#[test]
fn the_second_null_guard_holds_even_when_rows_are_present() {
    // React's second null: nothing extractable as columns converts to
    // nothing — even when the result carries rows. Array-shaped or scalar
    // rows have no object keys to extract, so no data preview can mount.
    assert!(step_rows(&step(Some(json!({ "rows": [[1, 2]] })))).is_none());
    assert!(step_rows(&step(Some(json!({ "rows": [5] })))).is_none());
}

#[test]
fn nameless_column_entries_are_dropped_and_the_row_keys_take_over() {
    // A `columns` entry without a string `name` is dropped rather than kept
    // as a nameless column (React would hand `{ name: undefined }` on); when
    // that empties the set, the row-key fallback takes over exactly like
    // React's `cols.length > 0` check.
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
    // A non-string `name` is just as nameless.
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
    // React's `c.dataType || 'text'` is falsy semantics: an empty string
    // defaults exactly like an absent one in the actual preview headers.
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
    // The chartability slice of React's `inferFieldType`: the declared
    // keyword table first, the boolean and datetime families that outrank
    // the sample checks, then the sampled values themselves.
    let chartable = |step: StepExecutionResult| step_rows(&step).expect("the preview converts").is_chartable();
    // With categorical samples only the declaration can make the result numeric.
    let declared = |dt: &str| step(Some(json!({
        "columns": [{ "name": "a", "dataType": dt }],
        "rows": [{ "a": "x" }]
    })));
    // The declared numeric keywords — every subsumption-free word of
    // React's regex (`smallint`/`bigint` ride in on `int`'s substring).
    for dt in [
        "int", "serial", "double", "numeric", "decimal", "real", "float", "money", "bigint",
    ] {
        assert!(
            chartable(declared(dt)),
            "a declared `{dt}` column is numeric, so the result is chartable"
        );
    }
    // The boolean and datetime families outrank the sample checks — numeric
    // samples included, which is what distinguishes the family branch from
    // the sampled inference below.
    let declared_numeric = |dt: &str| step(Some(json!({
        "columns": [{ "name": "a", "dataType": dt }],
        "rows": [{ "a": 1 }]
    })));
    assert!(!chartable(declared_numeric("boolean")));
    assert!(!chartable(declared_numeric("timestamp")));
    assert!(!chartable(declared_numeric("date")));
    // `time` on its own: a keyword the family shares with `timestamp`'s
    // substring, pinned so its deletion cannot ride by unnoticed.
    assert!(!chartable(declared_numeric("time")));

    // Sampled inference (no declaration, so the row keys name the column
    // and React's 'text' default types it): numbers and numeric-like
    // strings are numeric...
    let sampled = |values: Vec<Value>| {
        let rows: Vec<Value> = values.into_iter().map(|v| json!({ "a": v })).collect();
        step(Some(json!({ "rows": rows })))
    };
    assert!(chartable(sampled(vec![json!(1), json!(2.5)])));
    assert!(chartable(sampled(vec![json!("3.5"), json!(" -7 ")])));
    // ...and the non-numeric families: categorical strings...
    assert!(!chartable(sampled(vec![json!("x"), json!("y")])));
    // ...booleans (React infers `boolean`)...
    assert!(!chartable(sampled(vec![json!(true), json!(false)])));
    // ...empty strings (React's `s !== ''` guard; `Number('')` would be 0)...
    assert!(!chartable(sampled(vec![json!("")])));
    // ...and `NaN` sentinels — React's `Number('NaN')` is NaN, so the
    // string is not numeric-like.
    assert!(!chartable(sampled(vec![json!("NaN")])));
    // Nulls are not samples: a nullable numeric column stays numeric, and
    // an all-null column is `unknown`, not vacuously numeric.
    assert!(chartable(sampled(vec![json!(null), json!(3)])));
    assert!(!chartable(sampled(vec![json!(null)])));
    // No rows at all: not chartable (React's rows.length === 0 gate), even
    // with a numeric declaration.
    let empty_rows = step(Some(json!({
        "columns": [{ "name": "a", "dataType": "integer" }],
        "rows": []
    })));
    let preview = step_rows(&empty_rows).expect("the preview converts");
    assert!(!preview.is_chartable(), "no rows → not chartable");
}

#[test]
fn chartability_samples_only_the_first_fifty_rows() {
    // React's sample window: `Math.min(result.rows.length, 50)` — row 50 is
    // inside it, row 51 is not.
    let rows = |numeric: usize| -> Vec<Value> {
        (1..=numeric).map(|i| json!({ "a": i })).collect()
    };
    // 50 numeric rows + the categorical 51st: the window never sees the
    // tail, so the column stays numeric and the result chartable.
    let mut beyond_rows = rows(50);
    beyond_rows.push(json!({ "a": "x" }));
    let beyond = step(Some(json!({ "rows": beyond_rows })));
    let preview = step_rows(&beyond).expect("the preview converts");
    assert!(
        preview.is_chartable(),
        "the 51st row is outside React's 50-row sample window"
    );
    // 49 numeric rows + the categorical 50th: the window sees it, so the
    // column is not numeric and the result not chartable.
    let mut inside_rows = rows(49);
    inside_rows.push(json!({ "a": "x" }));
    let inside = step(Some(json!({ "rows": inside_rows })));
    let preview = step_rows(&inside).expect("the preview converts");
    assert!(
        !preview.is_chartable(),
        "the 50th row is inside React's 50-row sample window"
    );
}
