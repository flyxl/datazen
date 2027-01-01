use super::*;

#[test]
fn operator_literals_and_the_comparison_split() {
    for (operator, literal) in [
        (FilterExpressionOperator::Eq, "eq"),
        (FilterExpressionOperator::Ne, "ne"),
        (FilterExpressionOperator::Gt, "gt"),
        (FilterExpressionOperator::Gte, "gte"),
        (FilterExpressionOperator::Lt, "lt"),
        (FilterExpressionOperator::Lte, "lte"),
        (FilterExpressionOperator::IsNull, "isNull"),
        (FilterExpressionOperator::IsNotNull, "isNotNull"),
    ] {
        assert_eq!(operator.as_str(), literal);
    }
    assert!(FilterExpressionOperator::Eq.is_comparison());
    assert!(!FilterExpressionOperator::IsNull.is_comparison());
    assert!(!FilterExpressionOperator::IsNotNull.is_comparison());
}

#[test]
fn logic_literals() {
    assert_eq!(FilterExpressionLogic::And.as_str(), "and");
    assert_eq!(FilterExpressionLogic::Or.as_str(), "or");
}

#[test]
fn expression_constructors_box_both_children() {
    let left = FilterExpression::condition(
        "a",
        FilterExpressionOperator::Eq,
        FilterExpressionValue::Null,
    );
    let right = FilterExpression::condition(
        "b",
        FilterExpressionOperator::IsNotNull,
        FilterExpressionValue::Null,
    );
    let tree = FilterExpression::logical(FilterExpressionLogic::And, left, right);
    match tree {
        FilterExpression::Logical { left, right, .. } => {
            assert!(matches!(*left, FilterExpression::Condition { .. }));
            assert!(matches!(*right, FilterExpression::Condition { .. }));
        }
        _ => panic!("expected a logical node"),
    }
}

#[test]
fn failures_carry_message_and_position() {
    let failure = ParseFailure::new("bad", 7);
    assert_eq!(failure.error, "bad");
    assert_eq!(failure.position, 7);
}
