use datazen_ui::platform::export_format::csv_cell;
use datazen_ui_api::escape_csv_field;
use serde_json::json;

#[test]
fn audit_csv_cell_negative_number_is_guarded_like_react() {
    assert_eq!(csv_cell(&json!(-5)), "\"-5\"");
    assert_eq!(csv_cell(&json!(-5.5)), "\"-5.5\"");
}

#[test]
fn audit_csv_cell_tab_does_not_trigger_quoting() {
    assert_eq!(csv_cell(&json!("a\tb")), "a\tb");
    assert_eq!(csv_cell(&json!("a b")), "a b");
}

#[test]
fn audit_csv_cell_float_rendering_diverges_from_js_and_is_pinned() {
    assert_eq!(csv_cell(&json!(1.0)), "1.0");
    assert_eq!(csv_cell(&json!(1.5)), "1.5");
    assert_eq!(csv_cell(&json!(1e21)), "1e+21");
    assert_eq!(escape_csv_field(&json!(2.0)), "2.0");
}

#[test]
fn audit_csv_cell_nested_json_is_quoted_once() {
    assert_eq!(
        csv_cell(&json!({"a": "b,c"})),
        "\"{\"\"a\"\":\"\"b,c\"\"}\""
    );
}
