//! Filter rows used by the grid and the existing React-compatible wire shape.

pub use datazen_sql::filters::{
    FilterConnector, FilterOperator, DIALECT_FILTER_OPERATORS, EXISTING_FILTER_OPERATORS,
    SHARED_FILTER_OPERATORS,
};
use serde::{Deserialize, Serialize};

use crate::connection_types::Value;

/// React `FilterCondition` — one condition of the data grid's filter
/// list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterCondition {
    pub column: String,
    pub operator: FilterOperator,
    /// React `value?: Value` — the operand the condition carries; absent
    /// for the literal-less operators and wherever the caller leaves it
    /// unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// How this condition joins the condition before it.
    ///
    /// The first condition has no predecessor, so its own connector is
    /// meaningless and the backend ignores it. `undefined` falls back to
    /// the request-wide logical operator, which is how every filter list
    /// behaved before per-condition connectors existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<FilterConnector>,
}

#[cfg(test)]
mod tests;
