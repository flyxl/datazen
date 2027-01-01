//! Adapt Native filter operands without serializing whole condition envelopes.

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

/// Move a completed Smart Filter response into the same conditions the table
/// editor accepts. Only a driver-only operand needs the legacy JSON encoding.
pub(super) fn into_ui_conditions(
    filters: Vec<FilterCondition>,
) -> Result<Vec<UiFilterCondition>, serde_json::Error> {
    filters
        .into_iter()
        .map(|filter| {
            let value = match filter.value {
                Value::Json(value) => value,
                Value::String(value) | Value::Timestamp(value) => value.into(),
                value => serde_json::to_value(value)?,
            };
            Ok(UiFilterCondition {
                column: filter.column,
                operator: filter.operator,
                // The old UI Option deserializer did not distinguish a null
                // operand from an omitted operand.
                value: (!value.is_null()).then_some(value),
                connector: filter.connector,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
