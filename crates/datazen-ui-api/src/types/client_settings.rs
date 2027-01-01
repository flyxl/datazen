//! The settings-DTO re-exports the aggregate still owed — ported from React
//! `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` pulls four things out of
//! `@datazen/backend-client`'s `src/settings.ts`:
//!
//! * the three renamed re-exports — `SettingsMcpPermissionMode as
//!   McpPermissionMode`, `SettingsSqlFormatOptions as SqlFormatOptions`,
//!   `SettingsSqlExecutionStrategy as SqlExecutionStrategy` (the aggregate
//!   re-exports them under the frontend names, exactly the aliasing React
//!   does);
//! * and, import-only, `UserPreferences` + `ExecutionSettings` — the two
//!   interfaces `AppSettings` **extends** ([`crate::types::app_settings`]
//!   flattens them; they are legs, not aggregate-surface names).
//!
//! Source of truth: `packages/backend-client/src/settings.ts` — the
//! transport-neutral settings whitelist; native paths, launch configs and
//! credentials stay with the host. No Rust home existed (the kernel's
//! shared-settings structs are the backend's own layer, not this mirror),
//! so this module is the frontend-facing mirror.
//!
//! Pure contracts — no IO, no state — so the module compiles for wasm32
//! exactly like its `chart_types` sibling.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::connection_types::Value;

// ── The enum/struct vocabulary the three aliases carry ─────────────────────

wire_enum! {
    /// React `SettingsThemePreference.mode`'s inline union `'light' | 'dark' |
    /// 'system'` — how the UI resolves its theme. React declares it inline
    /// with no exported name; the mirror gives it one.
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

    /// Forced modes do not query the window environment.
    pub fn resolve_dark(self, system_dark: impl FnOnce() -> bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => system_dark(),
        }
    }
}

/// React `SettingsThemePreference` — the theme the app shows. `packId` is
/// required-but-nullable (`string | null`): `None` serializes as an
/// explicit `null`, absent also accepted.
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
    /// React `SettingsMcpPermissionMode = 'read_only' | 'safe_write' |
    /// 'high_risk_write'` — how much MCP tool execution is allowed without an
    /// approval gate.
    ///
    /// The aggregate re-exports this under the frontend's alias
    /// `McpPermissionMode` (see `types/mod.rs`).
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
    /// Stable settings-card order; the SafeWrite default matches the persisted policy.
    pub const ALL: [Self; 3] = [Self::ReadOnly, Self::SafeWrite, Self::HighRiskWrite];
}

wire_enum! {
    /// React `SettingsSqlFormatOptions.keywordCase`'s inline union `'upper' |
    /// 'lower' | 'preserve'`. React declares it inline with no exported name;
    /// the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SqlKeywordCase {
        Upper => "upper",
        Lower => "lower",
        Preserve => "preserve",
    }
}

wire_enum! {
    /// React `SettingsSqlFormatOptions.indentStyle`'s inline union `'2spaces' |
    /// '4spaces' | 'tab'`. React declares it inline with no exported name; the
    /// mirror gives it one (`2spaces` starts with a digit, so the variant needs
    /// an explicit rename).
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

/// React `SettingsSqlFormatOptions` — the SQL formatter's options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSqlFormatOptions {
    pub keyword_case: SqlKeywordCase,
    pub indent_style: SqlIndentStyle,
    pub break_before_boolean_operators: bool,
    /// Blank lines between formatted queries (a small count).
    pub lines_between_queries: u32,
}

wire_enum! {
    /// React `SettingsSqlExecutionStrategy = 'current_statement' |
    /// 'entire_script' | 'largest_statement' | 'ask'` — what a run button
    /// executes.
    ///
    /// The aggregate re-exports this under the frontend's alias
    /// `SqlExecutionStrategy` (see `types/mod.rs`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum SettingsSqlExecutionStrategy {
        CurrentStatement => "current_statement",
        EntireScript => "entire_script",
        LargestStatement => "largest_statement",
        Ask => "ask",
    }
}

// ── The two interfaces `AppSettings` extends ────────────────────────────────

wire_enum! {
    /// React `UserPreferences.editorCompletionQuotePolicy`'s inline union
    /// `'unquoted' | 'always' | 'both'` — how the SQL editor quotes identifiers
    /// in completions. React declares it inline with no exported name; the
    /// mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum EditorCompletionQuotePolicy {
        Unquoted => "unquoted",
        Always => "always",
        Both => "both",
    }
}

wire_enum! {
    /// React `UserPreferences.keymapPreset`'s inline union `'default' |
    /// 'dbeaver' | 'navicat'` — the editor keymap family. React declares it
    /// inline with no exported name; the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum KeymapPreset {
        Default => "default",
        Dbeaver => "dbeaver",
        Navicat => "navicat",
    }
}

wire_enum! {
    /// React `UserPreferences.workflowStepResultOrder`'s inline union `'asc' |
    /// 'desc'`. React declares it inline with no exported name; the mirror
    /// gives it one.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum WorkflowStepResultOrder {
        Asc => "asc",
        #[default]
        Desc => "desc",
    }
}

impl WorkflowStepResultOrder {
    /// Check the persisted spelling; unknown or malformed values are not orders.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }
}

/// React `UserPreferences.sqlSnippets`'s inline array element `{ id,
/// prefix, descriptionKey, template }` — one editor snippet. React declares
/// it inline with no exported name; the mirror gives it one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlSnippet {
    pub id: String,
    pub prefix: String,
    pub description_key: String,
    pub template: String,
}

/// React `UserPreferences` — the presentation-half settings blob
/// `AppSettings` extends.
///
/// Everything the form does not require is `?:` (absent stays absent) —
/// except `sqlSyntaxTheme`, which is `?: string | null`: the shared
/// transport normalizes it to an explicit `null` (`toSharedSettings`'s
/// `?? null`), so the mirror keeps the key present with `null` for `None`.
/// `wappSettings` is the opaque workspace-app bag
/// (`Record<string, unknown>` → `BTreeMap<String, Value>`, name-keyed and
/// never order-observed — the `ai_types` rule).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPreferences {
    pub theme: SettingsThemePreference,
    pub language: String,
    /// Editor font size (px — the settings stepper's integer steps).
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
    /// `Partial<Record<string, string>>` — the stored custom keymap pairs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_keymap: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_execution_strategy: Option<SettingsSqlExecutionStrategy>,
    /// `?: string | null` — null on the wire when set to `None`; absent
    /// also accepted.
    pub sql_syntax_theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_format_options: Option<SettingsSqlFormatOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_snippets: Option<Vec<SqlSnippet>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_step_result_order: Option<WorkflowStepResultOrder>,
}

/// React `ExecutionSettings` — the execution-half settings blob
/// `AppSettings` extends.
///
/// Every field is required (the shared transport always materializes
/// them); `driverSettings` is the opaque per-driver bag
/// (`Record<string, unknown>` → `BTreeMap<String, Value>`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionSettings {
    pub limit_select_results: bool,
    /// Row cap of a query read (the family's limits width).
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
