#[derive(Clone, Debug, PartialEq)]
pub enum FilterExpressionValue {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FilterExpressionOperator {
        Eq => "eq",
        Ne => "ne",
        Gt => "gt",
        Gte => "gte",
        Lt => "lt",
        Lte => "lte",
        IsNull => "isNull",
        IsNotNull => "isNotNull",
    }
}

impl FilterExpressionOperator {
    pub fn is_comparison(self) -> bool {
        !matches!(self, Self::IsNull | Self::IsNotNull)
    }
}

pub use crate::filter_types::FilterConnector as FilterExpressionLogic;

#[derive(Clone, Debug, PartialEq)]
pub enum FilterExpression {
    Condition {
        column: String,
        operator: FilterExpressionOperator,
        value: FilterExpressionValue,
    },
    Logical {
        operator: FilterExpressionLogic,
        left: Box<FilterExpression>,
        right: Box<FilterExpression>,
    },
}

impl FilterExpression {
    pub fn condition(
        column: &str,
        operator: FilterExpressionOperator,
        value: FilterExpressionValue,
    ) -> Self {
        Self::Condition {
            column: column.to_owned(),
            operator,
            value,
        }
    }

    pub fn logical(operator: FilterExpressionLogic, left: Self, right: Self) -> Self {
        Self::Logical {
            operator,
            left: Box::new(left),
            right: Box::new(right),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseFailure {
    pub error: String,
    pub position: usize,
}

impl ParseFailure {
    pub fn new(error: &str, position: usize) -> Self {
        Self {
            error: error.to_owned(),
            position,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlattenedFilterCondition {
    pub condition: FilterExpression,
    pub connector: Option<FilterExpressionLogic>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedFilterApplication {
    pub expression: FilterExpression,
    pub conditions: Vec<crate::FilterCondition>,
}

#[cfg(test)]
mod tests;
