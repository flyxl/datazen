
use datazen_ui::components::filter::{FilterCondition, FilterConnector, FilterValue};
use datazen_ui::table_data_filter_utils::{
    filter_draft_equals_applied, is_complete_filter, value_input_for, FilterValueInputKind,
};

fn condition(column: &str, operator: &'static str, value: FilterValue) -> FilterCondition {
    FilterCondition::new(column, operator, value)
}

#[test]
fn audit_completeness_on_fresh_operators_and_edges() {
    assert!(is_complete_filter(&condition("age", "notBetween", FilterValue::Pair("10".into(), "20".into()))));
    assert!(!is_complete_filter(&condition("age", "notBetween", FilterValue::Pair("10".into(), "".into()))));
    assert!(is_complete_filter(&condition("city", "notIn", FilterValue::Tokens(vec!["berlin".into()]))));
    assert!(!is_complete_filter(&condition("city", "notIn", FilterValue::Tokens(vec![]))));
    assert!(is_complete_filter(&condition(
        "city",
        "in",
        FilterValue::Tokens(vec!["berlin".into(), " ".into(), "oslo".into()])
    )));
    assert!(is_complete_filter(&condition("flag", "isNotEmpty", FilterValue::None)));
    assert!(!is_complete_filter(&condition("", "isNotEmpty", FilterValue::None)));
    assert!(is_complete_filter(&condition(
        "age",
        "between",
        FilterValue::Tokens(vec!["1".into(), "9".into()])
    )));
    assert!(!is_complete_filter(&condition(
        "age",
        "between",
        FilterValue::Tokens(vec!["1".into(), "  ".into()])
    )));
    assert!(!is_complete_filter(&condition(
        "age",
        "between",
        FilterValue::Tokens(vec!["1".into(), "9".into(), "20".into()])
    )));
    assert_eq!(value_input_for("legacyOp"), FilterValueInputKind::Single);
    assert!(is_complete_filter(&condition("x", "legacyOp", FilterValue::Single("1".into()))));
    assert!(!is_complete_filter(&condition("x", "legacyOp", FilterValue::None)));
}

#[test]
fn audit_the_draft_comparison_through_a_connector_rewrite() {
    let plain = condition("name", "eq", FilterValue::Single("alice".into()));
    let with_or = condition("name", "eq", FilterValue::Single("alice".into()))
        .connector(Some(FilterConnector::Or));
    assert!(!filter_draft_equals_applied(
        &[plain.clone()],
        FilterConnector::And,
        &[with_or.clone()],
        FilterConnector::And
    ));
    assert!(filter_draft_equals_applied(
        &[plain.clone(), with_or.clone()],
        FilterConnector::And,
        &[plain, with_or],
        FilterConnector::And
    ));
    assert!(!filter_draft_equals_applied(&[], FilterConnector::And, &[condition("a", "eq", FilterValue::None)], FilterConnector::And));
    assert!(filter_draft_equals_applied(&[], FilterConnector::And, &[], FilterConnector::And));
}
