
use serde_json::Value;

pub use datazen_ui_api::{types::CountStrategy, FilterConnector as FilterLogic};

pub use crate::relation_metadata::ColumnSchema;

#[derive(Clone, Debug, PartialEq)]
pub struct FilterCondition {
    pub column: String,
    pub operator: String,
    pub value: Option<Value>,
    pub connector: Option<FilterLogic>,
}
