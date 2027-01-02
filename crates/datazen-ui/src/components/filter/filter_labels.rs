
use crate::i18n::t;
use crate::support::formatters::format_cell;

use super::filter_operators::{value_input_for, FilterValueInputKind};
use super::filter_types::{FilterCondition, FilterValue};
use super::filter_values::{to_pair, to_tokens};

pub fn op_label(operator: &str) -> String {
    t(&format!("filter.{operator}")).to_owned()
}

pub fn condition_summary(filter: &FilterCondition) -> String {
    let op = op_label(filter.operator);
    match value_input_for(filter.operator) {
        FilterValueInputKind::None => format!("{} {}", filter.column, op),
        FilterValueInputKind::Pair => {
            let (lower, upper) = to_pair(&filter.value);
            format!("{} {} {}, {}", filter.column, op, lower, upper)
        }
        FilterValueInputKind::Tokens => {
            format!(
                "{} {} {}",
                filter.column,
                op,
                to_tokens(&filter.value).join(", ")
            )
        }
        FilterValueInputKind::Single => {
            let shown = match &filter.value {
                FilterValue::None => "…".to_owned(),
                FilterValue::Single(value) if value.is_empty() => "…".to_owned(),
                FilterValue::Single(value) => {
                    format_cell(&serde_json::Value::String(value.clone()))
                }
                FilterValue::Pair(lower, upper) => format_cell(&serde_json::Value::Array(vec![
                    serde_json::Value::String(lower.clone()),
                    serde_json::Value::String(upper.clone()),
                ])),
                FilterValue::Tokens(tokens) => format_cell(&serde_json::Value::Array(
                    tokens
                        .iter()
                        .cloned()
                        .map(serde_json::Value::String)
                        .collect(),
                )),
            };
            format!("{} {} {}", filter.column, op, shown)
        }
    }
}
