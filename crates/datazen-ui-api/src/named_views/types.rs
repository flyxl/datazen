use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{FilterCondition, FilterConnector, SortCondition};

pub const NAMED_VIEW_EXPORT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedViewScope {
    pub connection_id: String,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub table: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedView<F = FilterCondition, L = String> {
    pub id: String,
    pub name: String,
    pub scope: NamedViewScope,
    pub filters: Vec<F>,
    pub filter_logic: L,
    pub raw_where: Option<String>,
    pub sorts: Vec<SortCondition>,
    pub visible_columns: Option<Vec<String>>,
    pub column_order: Option<Vec<String>>,
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: Option<String>,
}

impl<F, L> NamedView<F, L> {
    /// The menu can preserve unknown operator identifiers. The saved form
    /// requires typed operators. The rest of the record passes through intact.
    pub fn with_filters<T, U>(self, filters: Vec<T>, filter_logic: U) -> NamedView<T, U> {
        NamedView {
            id: self.id,
            name: self.name,
            scope: self.scope,
            filters,
            filter_logic,
            raw_where: self.raw_where,
            sorts: self.sorts,
            visible_columns: self.visible_columns,
            column_order: self.column_order,
            is_default: self.is_default,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedViewExportFile {
    pub version: u32,
    pub exported_at: String,
    pub views: Vec<NamedView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableStateForView {
    pub scope: NamedViewScope,
    pub filters: Vec<FilterCondition>,
    pub filter_logic: String,
    pub raw_where: Option<String>,
    pub sorts: Vec<SortCondition>,
    pub visible_columns: Option<Vec<String>>,
    pub column_order: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortFilterCondition {
    pub column: String,
    pub operator: String,
    pub value: Option<Value>,
    pub connector: Option<FilterConnector>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewFilterReadout {
    pub filters: Vec<FilterCondition>,
    pub unknown_operators: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackendClientCapabilities {
    pub list_named_views_unsupported: bool,
}

pub fn named_views_available(client: Option<&BackendClientCapabilities>) -> bool {
    client.is_some_and(|capabilities| !capabilities.list_named_views_unsupported)
}
