//! Column sizing shared by all mounted result tables.
use datazen_ui::hooks::use_column_resize::{
    compute_initial_column_widths, ColumnWidthInput, SAMPLE_ROWS,
};
use serde_json::{json, Value};

#[test]
fn type_defaults_follow_the_react_table() {
    let w = |name: &str, ty: &str| {
        compute_initial_column_widths::<Value>(&[ColumnWidthInput::new(name, Some(ty))], &[])[0]
    };
    // Narrow: serial-family and booleans.
    assert!(w("id", "bigint") <= 90.0);
    assert!(w("ok", "boolean") <= 90.0);
    assert!(w("qty", "integer") <= 100.0);
    assert!(w("stock", "smallint") <= 100.0);
    // Medium: varchar-family, numeric-family.
    let varchar = w("name", "character varying");
    assert!((120.0..=200.0).contains(&varchar));
    let numeric = w("price", "numeric");
    assert!((100.0..=140.0).contains(&numeric));
    assert!(numeric <= 105.0, "numeric is not excessively wide");
    // Wide: json.
    assert!(w("metadata", "jsonb") >= 240.0);
    // Timestamps sit between.
    let ts = w("created_at", "timestamp with time zone");
    assert!((170.0..=200.0).contains(&ts));
    // Untyped falls back to the default.
    assert_eq!(w("x", ""), 150.0);
}

#[test]
fn data_rows_widen_a_column_past_the_type_default() {
    let cols = [ColumnWidthInput::new("name", Some("character varying"))];
    let rows = vec![vec![json!(
        "a very long product name that needs more space really"
    )]];
    assert!(compute_initial_column_widths(&cols, &rows)[0] > 150.0);
}

#[test]
fn header_reservation_makes_long_names_fit() {
    // "score_column" x 6.5 + 24 padding + 24 sort control + 8 gap = 134.
    let cols = [ColumnWidthInput::new("score_column", Some("integer"))];
    let rows = vec![vec![json!(0)]];
    assert_eq!(compute_initial_column_widths(&cols, &rows)[0], 134.0);
    // A long-named integer column stays compact against short data.
    let cols = [ColumnWidthInput::new("category_id", Some("integer"))];
    let rows = vec![vec![json!(2)], vec![json!(12)], vec![json!(32)]];
    assert!(compute_initial_column_widths(&cols, &rows)[0] <= 130.0);
}

#[test]
fn objects_stringify_and_the_max_clamps() {
    let cols = [ColumnWidthInput::new("data", Some("jsonb"))];
    let rows = vec![vec![
        json!({"a":1,"b":2,"c":3,"d":4,"e":"a very very long json field that could be unlimited"}),
    ]];
    assert!(compute_initial_column_widths(&cols, &rows)[0] <= 400.0);
    // Nulls skip (React's `cell == null`).
    let rows = vec![vec![serde_json::Value::Null]];
    assert!(compute_initial_column_widths(&cols, &rows)[0] >= 240.0);
    // Booleans stringify.
    let cols = [ColumnWidthInput::new("ok", Some("boolean"))];
    let rows = vec![vec![json!(true)]];
    assert!(compute_initial_column_widths(&cols, &rows)[0] <= 90.0 + 26.0);
}

#[test]
fn mixed_types_order_like_react() {
    let cols = [
        ColumnWidthInput::new("id", Some("bigint")),
        ColumnWidthInput::new("name", Some("character varying")),
        ColumnWidthInput::new("price", Some("numeric")),
        ColumnWidthInput::new("stock", Some("integer")),
        ColumnWidthInput::new("metadata", Some("jsonb")),
        ColumnWidthInput::new("created_at", Some("timestamp with time zone")),
    ];
    let widths = compute_initial_column_widths::<Value>(&cols, &[]);
    assert!(widths[0] < widths[4]);
    assert!(widths[3] <= widths[1]);
}

#[test]
fn table_query_and_workflow_share_the_sample_boundary_and_utf16_width() {
    let columns = [ColumnWidthInput::new("id", Some("INTEGER"))];
    let mut rows = vec![vec![String::new()]; SAMPLE_ROWS + 1];
    rows[SAMPLE_ROWS - 1][0] = "🚲".repeat(10);
    rows[SAMPLE_ROWS][0] = "x".repeat(500);
    let json_rows = rows.iter().map(|r| vec![json!(r[0])]).collect::<Vec<_>>();
    let steps = json_rows
        .iter()
        .map(|r| vec![Some(r[0].clone())])
        .collect::<Vec<_>>();
    let expected = vec![174.0];
    assert_eq!(compute_initial_column_widths(&columns, &rows), expected);
    assert_eq!(
        compute_initial_column_widths(&columns, &json_rows),
        expected
    );
    assert_eq!(compute_initial_column_widths(&columns, &steps), expected);
    assert_eq!(
        compute_initial_column_widths(&columns, &[vec![None], vec![Some(Value::Null)], vec![]]),
        vec![90.0]
    );
}
