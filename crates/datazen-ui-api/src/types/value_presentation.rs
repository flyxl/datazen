
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::connection_types::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredRendererSettings {
    pub enabled: bool,
    pub options: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredValuePresentationSettings {
    pub version: u32,
    pub renderers: BTreeMap<String, StoredRendererSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_overrides: Option<BTreeMap<String, Value>>,
}

#[cfg(test)]
mod tests;
