use super::*;

fn cols(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_simple_comparison_builds_a_condition_ast() {
    assert_eq!(
        parse_filter_expression("age >= 18", &cols(&["age"])),
        Ok(FilterExpression::condition(
            "age",
            FilterExpressionOperator::Gte,
            FilterExpressionValue::Num(18.0)
        ))
    );
}

#[test]
fn and_binds_tighter_than_or() {
    let tree = parse_filter_expression("a = 1 OR b = 2 AND c = 3", &cols(&["a", "b", "c"]));
    let expected = FilterExpression::logical(
        FilterExpressionLogic::Or,
        FilterExpression::condition(
            "a",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Num(1.0),
        ),
        FilterExpression::logical(
            FilterExpressionLogic::And,
            FilterExpression::condition(
                "b",
                FilterExpressionOperator::Eq,
                FilterExpressionValue::Num(2.0),
            ),
            FilterExpression::condition(
                "c",
                FilterExpressionOperator::Eq,
                FilterExpressionValue::Num(3.0),
            ),
        ),
    );
    assert_eq!(tree, Ok(expected));
}

#[test]
fn parentheses_override_precedence() {
    let tree = parse_filter_expression("(a = 1 OR b = 2) AND c = 3", &cols(&["a", "b", "c"]));
    assert!(matches!(
        tree,
        Ok(FilterExpression::Logical {
            operator: FilterExpressionLogic::And,
            ..
        })
    ));
}

#[test]
fn null_and_boolean_literals_are_data() {
    assert_eq!(
        parse_filter_expression("flag = TRUE", &cols(&["flag"])),
        Ok(FilterExpression::condition(
            "flag",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Bool(true)
        ))
    );
    assert_eq!(
        parse_filter_expression("flag = false", &cols(&["flag"])),
        Ok(FilterExpression::condition(
            "flag",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Bool(false)
        ))
    );
    assert_eq!(
        parse_filter_expression("flag = NULL", &cols(&["flag"])),
        Ok(FilterExpression::condition(
            "flag",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Null
        ))
    );
}

#[test]
fn is_null_and_is_not_null_need_no_literal() {
    for (text, operator) in [
        ("name IS NULL", FilterExpressionOperator::IsNull),
        ("name IS NOT NULL", FilterExpressionOperator::IsNotNull),
    ] {
        assert_eq!(
            parse_filter_expression(text, &cols(&["name"])),
            Ok(FilterExpression::condition(
                "name",
                operator,
                FilterExpressionValue::Null
            ))
        );
    }
}

#[test]
fn quoted_identifiers_and_escaped_strings() {
    assert_eq!(
        parse_filter_expression("\"order\"\"item\" = 'It''s'", &cols(&["order\"item"])),
        Ok(FilterExpression::condition(
            "order\"item",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Str("It's".to_owned())
        ))
    );
    assert_eq!(
        parse_filter_expression("name = 'a\\nb\\tc\\\\d\\'e'", &cols(&["name"])),
        Ok(FilterExpression::condition(
            "name",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Str("a\nb\tc\\d'e".to_owned())
        ))
    );
}

#[test]
fn numbers_accept_signs_decimals_and_exponents() {
    assert_eq!(
        parse_filter_expression("x = -12.5e+2", &cols(&["x"])),
        Ok(FilterExpression::condition(
            "x",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Num(-1250.0)
        ))
    );
    assert_eq!(
        parse_filter_expression("x = 0", &cols(&["x"])),
        Ok(FilterExpression::condition(
            "x",
            FilterExpressionOperator::Eq,
            FilterExpressionValue::Num(0.0)
        ))
    );
}

#[test]
fn unknown_columns_and_missing_operands_report_positions() {
    assert_eq!(
        parse_filter_expression("zz = 1", &cols(&["a"])),
        Err(ParseFailure::new("Unknown filter column: zz.", 0))
    );
    assert_eq!(
        parse_filter_expression("a = ", &cols(&["a"])),
        Err(ParseFailure::new(
            "Expected a string, number, boolean, or NULL value.",
            4
        ))
    );
    assert_eq!(
        parse_filter_expression("a IS 1", &cols(&["a"])),
        Err(ParseFailure::new("Expected NULL after IS or IS NOT.", 5))
    );
}

#[test]
fn unsupported_operators_and_tokens_fail_at_their_position() {
    assert_eq!(
        parse_filter_expression("a == 1", &cols(&["a"])),
        Err(ParseFailure::new("Only = is supported for equality.", 2))
    );
    assert!(parse_filter_expression("a != 1", &cols(&["a"])).is_ok());
    assert_eq!(
        parse_filter_expression("a ! 1", &cols(&["a"])),
        Err(ParseFailure::new("Only != is supported.", 2))
    );
    assert_eq!(
        parse_filter_expression("a <> 1", &cols(&["a"])),
        Err(ParseFailure::new(
            "Only the supported comparison operators are allowed.",
            2
        ))
    );
    assert_eq!(
        parse_filter_expression("a = 1 @", &cols(&["a"])),
        Err(ParseFailure::new(
            "Unsupported token in filter expression.",
            6
        ))
    );
}

#[test]
fn malformed_strings_and_identifiers_fail() {
    assert_eq!(
        parse_filter_expression("a = 'oops", &cols(&["a"])),
        Err(ParseFailure::new("Unclosed string literal.", 4))
    );
    assert_eq!(
        parse_filter_expression("a = 'x\\q'", &cols(&["a"])),
        Err(ParseFailure::new("Unsupported string escape.", 6))
    );
    assert_eq!(
        parse_filter_expression("\"oops = 1", &cols(&["a"])),
        Err(ParseFailure::new("Unclosed quoted column name.", 0))
    );
}

#[test]
fn trailing_tokens_and_unclosed_parentheses_fail() {
    assert_eq!(
        parse_filter_expression("a = 1 b = 2", &cols(&["a", "b"])),
        Err(ParseFailure::new(
            "Unexpected token after the filter expression.",
            6
        ))
    );
    assert_eq!(
        parse_filter_expression("(a = 1", &cols(&["a"])),
        Err(ParseFailure::new("Expected closing parenthesis.", 6))
    );
}

#[test]
fn token_positions_are_visible() {
    assert_eq!(token_positions("a = 1"), Ok(vec![0, 2, 4, 5]));
}

#[test]
fn empty_input_fails_at_eof() {
    assert_eq!(
        parse_filter_expression("", &cols(&["a"])),
        Err(ParseFailure::new("Expected an allowed column name.", 0))
    );
}
