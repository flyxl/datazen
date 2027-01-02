
use serde::{Deserialize, Serialize};

use crate::ai_store_types::McpServerConfig;
use crate::dashboard_types::MonitorSettings;
use crate::types::client_settings::{ExecutionSettings, UserPreferences};
use crate::types::table_settings::{DefaultTableSort, GridDensity, RowCountMode};
use crate::types::value_presentation::StoredValuePresentationSettings;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum LogLevel {
        Trace => "trace",
        Debug => "debug",
        Info => "info",
        Warn => "warn",
        Error => "error",
    }
}

impl LogLevel {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "trace" => Some(Self::Trace),
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    pub completed: bool,
    pub version: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(flatten)]
    pub preferences: UserPreferences,
    #[serde(flatten)]
    pub execution: ExecutionSettings,
    pub log_level: LogLevel,
    pub log_path: String,
    pub mcp_server_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_http_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_http_port: Option<u16>,
    pub context_dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorites_root: Option<String>,
    pub check_for_updates_on_startup: bool,
    pub monitor: MonitorSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_client_servers: Option<Vec<McpServerConfig>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_plugin_tool_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_workflow_tool_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding: Option<OnboardingState>,
    pub row_count_mode: RowCountMode,
    pub row_count_estimate_threshold: u64,
    pub default_table_sort: DefaultTableSort,
    pub grid_density: GridDensity,
    pub grid_alternating_rows: bool,
    pub grid_row_numbers: bool,
    pub grid_auto_hide_scrollbar: bool,
    pub value_presentation: StoredValuePresentationSettings,
}

#[cfg(test)]
mod tests;
