//! CSV escaping for retained table pages and query results.
use datazen_ui::platform::export_format::csv_cell;
use datazen_ui_api::escape_csv_field;
use serde_json::json;

#[test]
fn audit_csv_cell_negative_number_is_guarded_like_react() {
    // React `applyCsvFormulaGuard` quotes `-5` deliberately (see the
    // exportFormat.ts comment); the guard does not special-case numbers.
    assert_eq!(csv_cell(&json!(-5)), "\"-5\"");
    assert_eq!(csv_cell(&json!(-5.5)), "\"-5.5\"");
}

#[test]
fn audit_csv_cell_tab_does_not_trigger_quoting() {
    // RFC 4180 quoting fires on delimiter / quote / line break only;
    // a tab is inert text.
    assert_eq!(csv_cell(&json!("a\tb")), "a\tb");
    assert_eq!(csv_cell(&json!("a b")), "a b");
}

#[test]
fn audit_csv_cell_float_rendering_diverges_from_js_and_is_pinned() {
    // Divergence, pinned: JS `String(1)` is `"1"`, serde_json renders
    // the float `1.0` as `"1.0"`. Exponents, on the other hand, match
    // JS exactly (`String(1e21)` is `"1e+21"` in JS, and serde_json
    // renders `"1e+21"` too) — the module docs over-claim here, see the
    // audit report; only integral floats diverge.
    assert_eq!(csv_cell(&json!(1.0)), "1.0");
    assert_eq!(csv_cell(&json!(1.5)), "1.5");
    assert_eq!(csv_cell(&json!(1e21)), "1e+21");
    assert_eq!(escape_csv_field(&json!(2.0)), "2.0");
}

#[test]
fn audit_csv_cell_nested_json_is_quoted_once() {
    // An object serialises to JSON containing quotes, so the field is
    // quoted and the inner quotes doubled — exactly once.
    assert_eq!(
        csv_cell(&json!({"a": "b,c"})),
        "\"{\"\"a\"\":\"\"b,c\"\"}\""
    );
}
