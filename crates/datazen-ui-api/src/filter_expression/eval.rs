use crate::filter_expression::parse::parse_filter_expression;
use crate::filter_expression::types::{
    FilterExpression, FilterExpressionLogic, FilterExpressionOperator, FilterExpressionValue,
    FlattenedFilterCondition, ParseFailure, ParsedFilterApplication,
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

fn to_filter_value(value: FilterExpressionValue) -> Option<serde_json::Value> {
    match value {
        FilterExpressionValue::Str(text) => Some(serde_json::Value::String(text)),
        FilterExpressionValue::Num(number) => Some(serde_json::json!(number)),
        FilterExpressionValue::Bool(flag) => Some(serde_json::Value::Bool(flag)),
        FilterExpressionValue::Null => Some(serde_json::Value::Null),
    }
}

pub fn filter_expression_to_conditions(expression: &FilterExpression) -> Vec<FilterCondition> {
    match expression {
        FilterExpression::Condition {
            column,
            operator,
            value,
        } => vec![FilterCondition {
            column: column.clone(),
            operator: to_filter_operator(*operator),
            value: to_filter_value(value.clone()),
            connector: None,
        }],
        FilterExpression::Logical { left, right, .. } => {
            let mut out = filter_expression_to_conditions(left);
            out.extend(filter_expression_to_conditions(right));
            out
        }
    }
}

pub fn has_or_group_under_and(node: &FilterExpression) -> bool {
    let FilterExpression::Logical {
        operator,
        left,
        right,
    } = node
    else {
        return false;
    };
    if *operator == FilterExpressionLogic::And {
        let left_is_or = matches!(
            &**left,
            FilterExpression::Logical {
                operator: FilterExpressionLogic::Or,
                ..
            }
        );
        let right_is_or = matches!(
            &**right,
            FilterExpression::Logical {
                operator: FilterExpressionLogic::Or,
                ..
            }
        );
        if left_is_or || right_is_or {
            return true;
        }
    }
    has_or_group_under_and(left) || has_or_group_under_and(right)
}

pub fn flatten_parts(node: &FilterExpression) -> Vec<FlattenedFilterCondition> {
    match node {
        FilterExpression::Condition { .. } => {
            vec![FlattenedFilterCondition {
                condition: node.clone(),
                connector: None,
            }]
        }
        FilterExpression::Logical {
            operator,
            left,
            right,
        } => {
            let mut parts = flatten_parts(left);
            let mut right_parts = flatten_parts(right).into_iter();
            if let Some(first) = right_parts.next() {
                parts.push(FlattenedFilterCondition {
                    condition: first.condition,
                    connector: Some(*operator),
                });
                parts.extend(right_parts);
            }
            parts
        }
    }
}

pub fn flatten_to_connectors(node: &FilterExpression) -> Option<Vec<FlattenedFilterCondition>> {
    if has_or_group_under_and(node) {
        return None;
    }
    Some(flatten_parts(node))
}

pub fn parse_filter_for_apply(
    input: &str,
    columns: &[String],
) -> Result<ParsedFilterApplication, ParseFailure> {
    let expression = parse_filter_expression(input, columns)?;
    Ok(ParsedFilterApplication {
        conditions: filter_expression_to_conditions(&expression),
        expression,
    })
}

#[cfg(test)]
mod tests;
