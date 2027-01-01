use super::*;
use crate::filter_expression::types::FilterExpressionValue as ValueKind;
use crate::ParseFailure;

fn cond(column: &str, operator: FilterExpressionOperator, value: ValueKind) -> FilterExpression {
    FilterExpression::condition(column, operator, value)
}

fn cols(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_condition_becomes_one_condition_with_no_connector() {
    let tree = cond(
        "a",
        FilterExpressionOperator::Eq,
        ValueKind::Str("x".to_owned()),
    );
    assert_eq!(
        into_conditions(tree).unwrap(),
        vec![FilterCondition {
            column: "a".to_owned(),
            operator: FilterOperator::Eq,
            value: Some(serde_json::Value::String("x".to_owned())),
            connector: None,
        }]
    );
}

#[test]
fn logical_nodes_produce_final_connectors_without_an_intermediate_vector() {
    let tree = FilterExpression::logical(
        FilterExpressionLogic::And,
        cond("a", FilterExpressionOperator::Eq, ValueKind::Num(1.0)),
        cond("b", FilterExpressionOperator::Ne, ValueKind::Bool(true)),
    );
    let conditions = into_conditions(tree).unwrap();
    assert_eq!(conditions.len(), 2);
    assert_eq!(conditions[0].operator, FilterOperator::Eq);
    assert_eq!(conditions[1].operator, FilterOperator::Ne);
    assert_eq!(conditions[0].connector, None);
    assert_eq!(conditions[1].connector, Some(FilterExpressionLogic::And));
}

#[test]
fn null_value_is_present_not_absent() {
    let tree = cond("a", FilterExpressionOperator::Eq, ValueKind::Null);
    assert_eq!(
        into_conditions(tree).unwrap()[0].value,
        Some(serde_json::Value::Null)
    );
}

#[test]
fn every_operator_maps_to_the_shared_vocabulary() {
    for (operator, expected) in [
        (FilterExpressionOperator::Eq, FilterOperator::Eq),
        (FilterExpressionOperator::Ne, FilterOperator::Ne),
        (FilterExpressionOperator::Gt, FilterOperator::Gt),
        (FilterExpressionOperator::Gte, FilterOperator::Gte),
        (FilterExpressionOperator::Lt, FilterOperator::Lt),
        (FilterExpressionOperator::Lte, FilterOperator::Lte),
        (FilterExpressionOperator::IsNull, FilterOperator::IsNull),
        (
            FilterExpressionOperator::IsNotNull,
            FilterOperator::IsNotNull,
        ),
    ] {
        let tree = cond("a", operator, ValueKind::Null);
        assert_eq!(into_conditions(tree).unwrap()[0].operator, expected);
    }
}

#[test]
fn a_single_condition_flattens_without_a_connector() {
    let tree = cond("a", FilterExpressionOperator::Eq, ValueKind::Num(1.0));
    let conditions = into_conditions(tree).unwrap();
    assert_eq!(conditions.len(), 1);
    assert_eq!(conditions[0].connector, None);
}

#[test]
fn or_groups_of_and_conditions_flatten_with_the_right_connectors() {
    let conditions =
        parse_filter_for_apply("a = 1 AND b = 2 OR c = 3", &cols(&["a", "b", "c"])).unwrap();
    assert_eq!(conditions.len(), 3);
    assert_eq!(conditions[0].connector, None);
    assert_eq!(conditions[1].connector, Some(FilterExpressionLogic::And));
    assert_eq!(conditions[2].connector, Some(FilterExpressionLogic::Or));
}

#[test]
fn both_or_branches_keep_the_exact_condition_order() {
    let conditions = parse_filter_for_apply(
        "(a = 1 AND b = 2) OR (c = 3 AND d = 4)",
        &cols(&["a", "b", "c", "d"]),
    )
    .unwrap();
    assert_eq!(conditions.len(), 4);
    assert_eq!(
        conditions
            .iter()
            .map(|c| (c.column.as_str(), c.connector))
            .collect::<Vec<_>>(),
        vec![
            ("a", None),
            ("b", Some(FilterExpressionLogic::And)),
            ("c", Some(FilterExpressionLogic::Or)),
            ("d", Some(FilterExpressionLogic::And)),
        ],
    );
}

#[test]
fn an_or_group_under_and_is_refused_without_guessing() {
    assert_eq!(
        parse_filter_for_apply("a = 1 AND (b = 2 OR c = 3)", &cols(&["a", "b", "c"])),
        Err(FilterApplicationError::NestedLogic),
    );
}

#[test]
fn nested_or_groups_under_and_are_detected_recursively() {
    assert_eq!(
        parse_filter_for_apply(
            "a = 1 AND b = 2 AND (c = 3 OR d = 4)",
            &cols(&["a", "b", "c", "d"]),
        ),
        Err(FilterApplicationError::NestedLogic),
    );
}

#[test]
fn parse_for_apply_returns_only_the_final_typed_conditions() {
    let applied = parse_filter_for_apply("a = 1 AND b IS NULL", &cols(&["a", "b"])).unwrap();
    assert_eq!(applied.len(), 2);
    assert_eq!(applied[0].column, "a");
    assert_eq!(applied[0].connector, None);
    assert_eq!(applied[1].column, "b");
    assert_eq!(applied[1].operator, FilterOperator::IsNull);
    assert_eq!(applied[1].value, Some(serde_json::Value::Null));
    assert_eq!(applied[1].connector, Some(FilterExpressionLogic::And));
}

#[test]
fn parse_for_apply_passes_failures_through() {
    assert_eq!(
        parse_filter_for_apply("zz = 1", &cols(&["a"])),
        Err(FilterApplicationError::Parse(ParseFailure::new(
            "Unknown filter column: zz.",
            0
        ))),
    );
}
