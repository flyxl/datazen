//! CSV escaping for retained table pages and query results.
use datazen_ui::platform::export_format::csv_cell;
use datazen_ui_api::{apply_csv_formula_guard, escape_csv_field};
use serde_json::{json, Value};

#[test]
fn csv_cell_plain_values_pass_through() {
    assert_eq!(csv_cell(&json!("hello")), "hello");
    assert_eq!(csv_cell(&json!(42)), "42");
    assert_eq!(csv_cell(&json!(true)), "true");
    assert_eq!(csv_cell(&Value::Null), "");
}

#[test]
fn csv_cell_quotes_fields_with_delimiter_quote_or_line_break() {
    assert_eq!(csv_cell(&json!("a,b")), "\"a,b\"");
    assert_eq!(csv_cell(&json!("say \"hi\"")), "\"say \"\"hi\"\"\"");
    assert_eq!(csv_cell(&json!("a\nb")), "\"a\nb\"");
    assert_eq!(csv_cell(&json!("a\rb")), "\"a\rb\"");
}

#[test]
fn csv_cell_renders_objects_and_arrays_as_json() {
    assert_eq!(csv_cell(&json!({ "a": 1 })), "\"{\"\"a\"\":1}\"");
    assert_eq!(csv_cell(&json!([1, 2])), "\"[1,2]\"");
}

#[test]
fn csv_cell_guards_every_formula_prefix() {
    assert_eq!(csv_cell(&json!("=1+1")), "\"=1+1\"");
    assert_eq!(csv_cell(&json!("+1")), "\"+1\"");
    assert_eq!(csv_cell(&json!("-x")), "\"-x\"");
    assert_eq!(csv_cell(&json!("@x")), "\"@x\"");
    // A value that does not start with a prefix is untouched.
    assert_eq!(csv_cell(&json!("x=1")), "x=1");
    assert_eq!(csv_cell(&json!("")), "");
}

#[test]
fn csv_cell_does_not_double_guard_an_already_quoted_field() {
    // `=a,b` is quoted by escaping (it contains a comma), so the guard
    // sees the leading `"` and leaves it alone.
    assert_eq!(csv_cell(&json!("=a,b")), "\"=a,b\"");
}

#[test]
fn escape_csv_field_is_the_kernel_face_without_the_guard() {
    // The guard lives in the CSV export layer only: the bare escaping
    // kernel does NOT quote a formula prefix.
    assert_eq!(escape_csv_field(&json!("=1+1")), "=1+1");
    assert_eq!(escape_csv_field(&Value::Null), "");
    assert_eq!(escape_csv_field(&json!({ "a": 1 })), "\"{\"\"a\"\":1}\"");
}

#[test]
fn apply_csv_formula_guard_wraps_unquoted_prefixes_only() {
    assert_eq!(apply_csv_formula_guard("=x"), "\"=x\"");
    assert_eq!(apply_csv_formula_guard("+x"), "\"+x\"");
    assert_eq!(apply_csv_formula_guard("-x"), "\"-x\"");
    assert_eq!(apply_csv_formula_guard("@x"), "\"@x\"");
    assert_eq!(apply_csv_formula_guard("\"=x\""), "\"=x\"");
    assert_eq!(apply_csv_formula_guard("x"), "x");
    assert_eq!(apply_csv_formula_guard(""), "");
}
