
use serde::{Deserialize, Serialize};

pub const WAPP_API_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WappPermission {
    #[serde(rename = "context:connections")]
    ContextConnections,
    #[serde(rename = "command:invoke")]
    CommandInvoke,
    #[serde(rename = "session:stateful")]
    SessionStateful,
    #[serde(rename = "storage:local")]
    StorageLocal,
    #[serde(rename = "ui:notify")]
    UiNotify,
}

impl WappPermission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ContextConnections => "context:connections",
            Self::CommandInvoke => "command:invoke",
            Self::SessionStateful => "session:stateful",
            Self::StorageLocal => "storage:local",
            Self::UiNotify => "ui:notify",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappAiToolSummary {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub read_only: bool,
}

pub use datazen_domain_contracts::wapp::{WappPageSummary, WappThemeSummary};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub permissions: Vec<WappPermission>,
    #[serde(default)]
    pub pages: Vec<WappPageSummary>,
    #[serde(default)]
    pub themes: Vec<WappThemeSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_tools: Option<Vec<WappAiToolSummary>>,
}

#[cfg(test)]
mod tests;
