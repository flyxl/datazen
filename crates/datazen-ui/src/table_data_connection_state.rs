//! Column metadata for AI suggestions and editable transfer predicates.

use serde_json::Value;

pub use datazen_ui_api::{types::CountStrategy, FilterConnector as FilterLogic};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSchema {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub is_primary_key: bool,
    pub is_auto_increment: bool,
    pub comment: Option<String>,
}

/// Transfer drafts keep the operator ID as typed until the source is validated.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterCondition {
    pub column: String,
    pub operator: String,
    pub value: Option<Value>,
    pub connector: Option<FilterLogic>,
}
