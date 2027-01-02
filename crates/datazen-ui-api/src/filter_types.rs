
pub use datazen_sql::filters::{
    FilterConnector, FilterOperator, DIALECT_FILTER_OPERATORS, EXISTING_FILTER_OPERATORS,
    SHARED_FILTER_OPERATORS,
};
use serde::{Deserialize, Serialize};

use crate::connection_types::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterCondition {
    pub column: String,
    pub operator: FilterOperator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<FilterConnector>,
}

#[cfg(test)]
mod tests;
