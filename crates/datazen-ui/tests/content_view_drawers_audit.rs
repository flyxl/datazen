//! Remaining pure reference contracts for the legacy Drawer logic.
//! Rendering, owner and geometry assertions now use the live workspace test
//! and real DB E2E routes rather than the removed disconnected renderer.
use datazen_ui::views::content_view_drawers::{logic, PanelKind};
use serde_json::json;

#[test]
fn parse_reason_accepts_both_wire_cases_and_falls_back_to_unknown() {
    use logic::ReadOnlyReason as R;
    for (raw, expected) in [
        ("unknownOrigin", R::UnknownOrigin),
        ("ambiguous_origin", R::AmbiguousOrigin),
        ("multiTable", R::MultiTable),
        ("no_primary_key", R::NoPrimaryKey),
        ("keyValueNull", R::KeyValueNull),
        ("row_not_found", R::RowNotFound),
        ("somethingNew", R::UnknownOrigin),
    ] {
        assert_eq!(
            logic::parse_reason(Some(raw)),
            Some(expected),
            "reason {raw}"
        );
    }
    assert_eq!(logic::parse_reason(None), None);
    assert_eq!(R::MultiTable.message_key(), "query.gridReadOnly.multiTable");
}

#[test]
fn sidebar_width_is_clamped_to_the_react_bounds() {
    assert_eq!(logic::clamp_sidebar_width(100.0), 240.0);
    assert_eq!(logic::clamp_sidebar_width(800.0), 600.0);
    assert_eq!(logic::clamp_sidebar_width(320.0), 320.0);
}

#[test]
fn auto_context_falls_back_to_result_sql_and_ignores_non_query_panels() {
    let exec = logic::QueryExec {
        sql: "   ".to_owned(),
        results: vec![logic::StatementResult {
            sql: "SELECT 1".to_owned(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let ctx = logic::build_auto_context(PanelKind::Query, Some(&exec), "  ")
        .expect("a result SQL fact makes the context non-empty");
    assert_eq!(ctx.editor_sql.as_deref(), Some("SELECT 1"));
    assert_eq!(
        logic::build_auto_context(PanelKind::Table, Some(&exec), "x"),
        None,
        "a table panel never gets query auto-context"
    );
    assert_eq!(logic::build_auto_context(PanelKind::Query, None, "x"), None);
}

#[test]
fn a_complex_preview_cell_is_stringified_and_capped() {
    let value = json!({"k": "x".repeat(700)});
    let cut = logic::preview_cell(&value);
    assert_eq!(
        cut.as_str().map(str::len),
        Some(500),
        "objects become a 500-char JSON string"
    );
    assert!(cut.as_str().is_some_and(|s| s.starts_with('{')));
}
