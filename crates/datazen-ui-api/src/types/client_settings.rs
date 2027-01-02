
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::connection_types::Value;


wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ThemePreferenceMode {
        Light => "light",
        Dark => "dark",
        System => "system",
    }
}

impl ThemePreferenceMode {
    pub const MODES: [Self; 3] = [Self::Light, Self::Dark, Self::System];

    pub fn from_wire(value: &str) -> Option<Self> {
        Self::MODES.into_iter().find(|mode| mode.as_str() == value)
    }

    pub fn resolve_dark(self, system_dark: impl FnOnce() -> bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => system_dark(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsThemePreference {
    pub mode: ThemePreferenceMode,
    pub pack_id: Option<String>,
}

impl Default for SettingsThemePreference {
    fn default() -> Self {
        Self {
            mode: ThemePreferenceMode::Dark,
            pack_id: None,
        }
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum SettingsMcpPermissionMode {
        ReadOnly => "read_only",
        #[default]
        SafeWrite => "safe_write",
        HighRiskWrite => "high_risk_write",
    }
}

impl SettingsMcpPermissionMode {
    pub const ALL: [Self; 3] = [Self::ReadOnly, Self::SafeWrite, Self::HighRiskWrite];
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SqlKeywordCase {
        Upper => "upper",
        Lower => "lower",
        Preserve => "preserve",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SqlIndentStyle {
        #[serde(rename = "2spaces")]
        TwoSpaces => "2spaces",
        #[serde(rename = "4spaces")]
        FourSpaces => "4spaces",
        Tab => "tab",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSqlFormatOptions {
    pub keyword_case: SqlKeywordCase,
    pub indent_style: SqlIndentStyle,
    pub break_before_boolean_operators: bool,
    pub lines_between_queries: u32,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum SettingsSqlExecutionStrategy {
        CurrentStatement => "current_statement",
        EntireScript => "entire_script",
        LargestStatement => "largest_statement",
        Ask => "ask",
    }
}


wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum EditorCompletionQuotePolicy {
        Unquoted => "unquoted",
        Always => "always",
        Both => "both",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum KeymapPreset {
        Default => "default",
        Dbeaver => "dbeaver",
        Navicat => "navicat",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum WorkflowStepResultOrder {
        Asc => "asc",
        #[default]
        Desc => "desc",
    }
}

impl WorkflowStepResultOrder {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlSnippet {
    pub id: String,
    pub prefix: String,
    pub description_key: String,
    pub template: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPreferences {
    pub theme: SettingsThemePreference,
    pub language: String,
    pub editor_font_size: u32,
    pub editor_font_family: String,
    pub confirm_on_delete: bool,
    pub auto_commit: bool,
    pub confirm_dangerous_execution: bool,
    pub default_page_size: u32,
    pub auto_chart_on_query: bool,
    pub wapp_settings: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_completion_quote_policy: Option<EditorCompletionQuotePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_completion_include_table_prefix: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_fk_prediction: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keymap_preset: Option<KeymapPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_keymap: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_execution_strategy: Option<SettingsSqlExecutionStrategy>,
    pub sql_syntax_theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_format_options: Option<SettingsSqlFormatOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_snippets: Option<Vec<SqlSnippet>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_step_result_order: Option<WorkflowStepResultOrder>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionSettings {
    pub limit_select_results: bool,
    pub query_result_limit: u64,
    pub safe_mode: bool,
    pub connection_pool_size: u32,
    pub mcp_disabled_tools: Vec<String>,
    pub mcp_permission_mode: SettingsMcpPermissionMode,
    pub mcp_allowed_connection_ids: Vec<String>,
    pub mcp_allowed_databases: Vec<String>,
    pub mcp_allowed_namespaces: Vec<String>,
    pub driver_settings: BTreeMap<String, Value>,
    pub ai_strict_egress: bool,
}

#[cfg(test)]
mod tests;
