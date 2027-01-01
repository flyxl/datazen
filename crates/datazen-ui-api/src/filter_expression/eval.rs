use crate::filter_expression::parse::parse_filter_expression;
use crate::filter_expression::types::{
    FilterApplicationError, FilterExpression, FilterExpressionLogic, FilterExpressionOperator,
    FilterExpressionValue,
};
use crate::{FilterCondition, FilterOperator};

fn to_filter_operator(operator: FilterExpressionOperator) -> FilterOperator {
    match operator {
        FilterExpressionOperator::Eq => FilterOperator::Eq,
        FilterExpressionOperator::Ne => FilterOperator::Ne,
        FilterExpressionOperator::Gt => FilterOperator::Gt,
        FilterExpressionOperator::Gte => FilterOperator::Gte,
        FilterExpressionOperator::Lt => FilterOperator::Lt,
        FilterExpressionOperator::Lte => FilterOperator::Lte,
        FilterExpressionOperator::IsNull => FilterOperator::IsNull,
        FilterExpressionOperator::IsNotNull => FilterOperator::IsNotNull,
    }
}

fn to_filter_value(value: FilterExpressionValue) -> serde_json::Value {
    match value {
        FilterExpressionValue::Str(text) => serde_json::Value::String(text),
        FilterExpressionValue::Num(number) => serde_json::json!(number),
        FilterExpressionValue::Bool(flag) => serde_json::Value::Bool(flag),
        FilterExpressionValue::Null => serde_json::Value::Null,
    }
}

/// A flat request can preserve AND groups within OR groups, not OR inside
/// AND. Move each condition into the one final result vector, carrying the
/// incoming connector only to the first condition in that subtree.
fn append_conditions(
    node: FilterExpression,
    connector: Option<FilterExpressionLogic>,
    under_and: bool,
    conditions: &mut Vec<FilterCondition>,
) -> Result<(), FilterApplicationError> {
    match node {
        FilterExpression::Condition {
            column,
            operator,
            value,
        } => conditions.push(FilterCondition {
            column,
            operator: to_filter_operator(operator),
            value: Some(to_filter_value(value)),
            connector,
        }),
        FilterExpression::Logical {
            operator,
            left,
            right,
        } => {
            if under_and && operator == FilterExpressionLogic::Or {
                return Err(FilterApplicationError::NestedLogic);
            }
            let under_and = under_and || operator == FilterExpressionLogic::And;
            append_conditions(*left, connector, under_and, conditions)?;
            append_conditions(*right, Some(operator), under_and, conditions)?;
        }
    }
    Ok(())
}

fn into_conditions(
    expression: FilterExpression,
) -> Result<Vec<FilterCondition>, FilterApplicationError> {
    let mut conditions = Vec::new();
    append_conditions(expression, None, false, &mut conditions)?;
    Ok(conditions)
}

/// Parse and consume the actual quick-filter request. Neither parse failure
/// nor unrepresentable nesting returns a partial list to the caller.
pub fn parse_filter_for_apply(
    input: &str,
    columns: &[String],
) -> Result<Vec<FilterCondition>, FilterApplicationError> {
    into_conditions(parse_filter_expression(input, columns).map_err(FilterApplicationError::Parse)?)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod allocation;
