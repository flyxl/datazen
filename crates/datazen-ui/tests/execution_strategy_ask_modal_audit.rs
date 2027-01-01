//! Independent audit for T501: `ExecutionStrategyAskModal` port.
//!
//! Fill branch coverage the coder does not drive: preview boundaries, the
//! missing-current card, and zero statement counts.

use datazen_ui::i18n::t;
use datazen_ui::views::query::execution_strategy_ask_modal::{
    current_label, entire_label, preview, StatementTarget,
};

#[test]
fn preview_boundaries_match_the_react_slice_rule() {
    assert_eq!(preview(""), "", "empty SQL has no preview and no ellipsis");
    let exact = "x".repeat(120);
    assert_eq!(preview(&exact), exact, "exactly 120 chars is not truncated");
    let long = "y".repeat(121);
    assert_eq!(
        preview(&long),
        format!("{}…", "y".repeat(120)),
        "the 121st char becomes an ellipsis"
    );
}

#[test]
fn missing_current_statement_yields_an_empty_label() {
    assert_eq!(
        current_label(None),
        "",
        "React renders no current card/label"
    );
    assert_eq!(
        entire_label(0),
        t("query.executionStrategy.runEntire").replace("{count}", "0")
    );

    let current = StatementTarget {
        sql: "",
        from_line: 7,
        to_line: 9,
    };
    // An empty SQL preview is still a card; the label uses the line range.
    assert_eq!(
        current_label(Some(&current)),
        t("query.executionStrategy.runCurrent")
            .replace("{from}", "7")
            .replace("{to}", "9")
    );
    assert_eq!(preview(""), "");
}

#[test]
fn preview_truncates_at_the_existing_unicode_scalar_boundary_not_bytes() {
    let exact = "𐐷界é".repeat(40);
    assert_eq!(exact.chars().count(), 120);
    assert_eq!(preview(&exact), exact);
    assert_eq!(preview(&format!("{exact}ßlater")), format!("{exact}…"));
    assert_eq!(preview("e\u{0301}"), "e\u{0301}");
}
