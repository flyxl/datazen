//! Structured, read-only source selection for native Data Transfer.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{FilterConnector, FilterOperator};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceSelection {
    pub predicate: Option<Predicate>,
    pub recordset: Option<Recordset>,
}

impl SourceSelection {
    pub fn has_selection(&self) -> bool {
        self.predicate.is_some() || self.recordset.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Predicate {
    #[serde(default = "all_conditions")]
    pub logic: FilterConnector,
    #[serde(default)]
    pub filters: Vec<Condition>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Condition {
    pub column: String,
    pub operator: FilterOperator,
    #[serde(default)]
    pub value: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recordset {
    pub order_by: Option<String>,
    pub start: Option<Bound>,
    pub end: Option<Bound>,
    pub tuple_range: Option<TupleRange>,
    pub limit: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bound {
    pub value: Value,
    #[serde(default = "inclusive")]
    pub inclusive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TupleRange {
    pub columns: Vec<String>,
    pub start: Option<TupleBound>,
    pub end: Option<TupleBound>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TupleBound {
    pub values: Vec<Value>,
    #[serde(default = "inclusive")]
    pub inclusive: bool,
}

fn all_conditions() -> FilterConnector {
    FilterConnector::And
}

fn inclusive() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceSelectionReview {
    pub estimated_rows: Option<u64>,
    /// Driver placeholders retain their shape; the bound values stay private.
    pub predicate: Option<String>,
    pub recordset: Option<String>,
}
