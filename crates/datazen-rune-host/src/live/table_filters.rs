//! Adapt the Native editor's operands without rebuilding a JSON request.

use datazen_driver_api::filters::{FilterCondition, FilterOperator};
use datazen_driver_api::Value;
use datazen_ui_api::{ColumnFilter, FilterCondition as UiFilterCondition};

pub(super) fn structured_conditions(
    quick: Option<ColumnFilter>,
    structured: Vec<UiFilterCondition>,
) -> Result<Option<Vec<FilterCondition>>, String> {
    if structured.is_empty() {
        return Ok(quick.map(|filter| {
            vec![FilterCondition {
                column: filter.column,
                operator: FilterOperator::Contains,
                value: Value::String(filter.contains),
                connector: None,
            }]
        }));
    }

    // The editor's flexible operand retains the legacy untagged value rules.
    // Column strings, operators, and connectors move as their original types.
    structured
        .into_iter()
        .map(|condition| {
            Ok(FilterCondition {
                column: condition.column,
                operator: condition.operator,
                value: condition
                    .value
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|error| error.to_string())?
                    .unwrap_or_default(),
                connector: condition.connector,
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

#[cfg(test)]
mod tests;
