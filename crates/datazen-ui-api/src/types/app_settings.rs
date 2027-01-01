//! The `AppSettings` the aggregate declares — ported from React
//! `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` declares `AppSettings extends UserPreferences,
//! ExecutionSettings` — the type the app actually uses (the `./settings`
//! file's own header says so). The two legs are
//! [`crate::types::client_settings`]' mirrors; this module flattens them
//! onto `AppSettings` the way TS interface extension flattens fields —
//! `serde(flatten)`, the wire's own semantics — so the persisted blob is
//! one flat object with every preference, execution and app field at the
//! top level.
//!
//! The field set after the flatten:
//!
//! * the two legs' fields — see [`UserPreferences`] and
//!   [`ExecutionSettings`] (their names, widths and optionality rules are
//!   theirs; this module adds nothing to them). TS note: `AppSettings`
//!   redeclares `sqlSyntaxTheme?: string` — a **type-level narrowing** of
//!   the base's `?: string | null` union, not a second runtime field; the
//!   mirror keeps the single field in the flattened leg with the base's
//!   wire optionality (null on the wire for `None`), exactly what
//!   `toSharedSettings` materializes;
//! * this file's own declarations, in the React file's order:
//!   `logLevel`, `logPath`, the MCP server/HTTP trio, `contextDir`,
//!   `favoritesRoot`, `checkForUpdatesOnStartup`, `monitor`, the MCP
//!   client list and the two AI tool-id lists, `onboarding`, the three
//!   table-read settings and the DB-17 grid quartet, and
//!   `valuePresentation`.
//!
//! The leg types this module borrows: `MonitorSettings` is
//! `dashboard_types`' mirror (T159 — `types/dashboard.ts`'s own, imported
//! by React's index exactly the way this port does); `McpServerConfig`
//! is `ai_store_types`' mirror (T126); `RowCountMode`/`DefaultTableSort`/
//! `GridDensity` are [`crate::types::table_settings`]' mirrors;
//! `StoredValuePresentationSettings` is
//! [`crate::types::value_presentation`]'s. `onboarding`'s inline `{
//! completed, version }` gets a Rust name — [`OnboardingState`] — matching
//! backend-client's `SettingsOnboardingState` twin.
//!
//! Pure contract — persisted blob, no IO — so the module compiles for
//! wasm32 exactly like its `chart_types` sibling.

use serde::{Deserialize, Serialize};

use crate::ai_store_types::McpServerConfig;
use crate::dashboard_types::MonitorSettings;
use crate::types::client_settings::{ExecutionSettings, UserPreferences};
use crate::types::table_settings::{DefaultTableSort, GridDensity, RowCountMode};
use crate::types::value_presentation::StoredValuePresentationSettings;

wire_enum! {
    /// React `AppSettings.logLevel`'s inline union `'trace' | 'debug' | 'info' |
    /// 'warn' | 'error'` — the log verbosity the app persists. React declares
    /// it inline with no exported name; the mirror gives it one.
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

/// React `AppSettings.onboarding`'s inline `{ completed: boolean; version:
/// number }` — the onboarding wizard state (form-split F4's behavior
/// field, the backend-client `SettingsOnboardingState` twin: `undefined`
/// or `version < 1` → the wizard shows; a fresh install materializes
/// `completed: false`, an upgrade `completed: true`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    pub completed: bool,
    pub version: u32,
}

/// React `AppSettings` — the type the app actually uses: the persisted
/// settings blob, one flat object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// The `UserPreferences` leg, flattened onto the top level exactly the
    /// way TS interface extension flattens fields.
    #[serde(flatten)]
    pub preferences: UserPreferences,
    /// The `ExecutionSettings` leg, flattened the same way.
    #[serde(flatten)]
    pub execution: ExecutionSettings,
    /// `sqlSyntaxTheme` lives in the flattened leg (see the module docs'
    /// narrowing note) — it is not redeclared here.
    pub log_level: LogLevel,
    pub log_path: String,
    /// When true, GUI may start embedded MCP on launch. Default false.
    pub mcp_server_enabled: bool,
    /// When true, the opt-in MCP Streamable HTTP listener starts on
    /// launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_http_enabled: Option<bool>,
    /// Configured HTTP port; 0 asks the OS for a random port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_http_port: Option<u16>,
    pub context_dir: String,
    /// Directory holding the favorites, one ULID-named `.sql` file each.
    /// Absent or empty = `{appData}/favorites`, which is what
    /// `getFavoritesRoot` reports. Point it at a synced folder to move
    /// favorites through iCloud/Dropbox/git.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorites_root: Option<String>,
    /// Check GitHub for app updates on startup (Basic builds only).
    /// Default false.
    pub check_for_updates_on_startup: bool,
    /// Dashboard monitor / tray / retention settings.
    pub monitor: MonitorSettings,
    /// Saved external MCP Client server configs. Runtime connections are
    /// separate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_client_servers: Option<Vec<McpServerConfig>>,
    /// Plugin ids whose manifest-declared AI tools are exposed to the
    /// Agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_plugin_tool_ids: Option<Vec<String>>,
    /// Workflow ids exposed as `workflow_<id>` Agent tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_workflow_tool_ids: Option<Vec<String>>,
    /// Onboarding wizard state. `undefined` or `version < 1` → show
    /// wizard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding: Option<OnboardingState>,
    /// How a table read obtains its row count. `auto` leaves the decision
    /// to the driver, which is what every read did before this setting
    /// existed.
    pub row_count_mode: RowCountMode,
    /// The row count above which the `auto` mode asks for an estimate
    /// instead of counting. Only the `auto` mode reads it; `<= 0` means
    /// "always count".
    pub row_count_estimate_threshold: u64,
    /// The order a table read uses when the user did not ask for one.
    /// `primaryKeyAsc` is the driver's own default, which is what every
    /// read did before this setting existed.
    pub default_table_sort: DefaultTableSort,
    /// The row density of the data grids (DB-17): a **delta** each grid
    /// applies to its own default row height. `standard` is a delta of
    /// zero — the behaviour of every grid before this setting existed,
    /// and the default.
    pub grid_density: GridDensity,
    /// Alternating row backgrounds in the data grids (DB-17). Default
    /// `true`: odd rows have been tinted since the grids exist — off is
    /// the opt-in.
    pub grid_alternating_rows: bool,
    /// The row-number gutter of the data grids (DB-17). Default `true`: the
    /// `#` column has always been there — off is the opt-in, and it trades
    /// the gutter's click-to-select affordance for one more column of
    /// data.
    pub grid_row_numbers: bool,
    /// Auto-hide grid scrollbars (DB-17): visible only while the grid is
    /// hovered. Default `false` — scrollbars stay visible, as they always
    /// were.
    pub grid_auto_hide_scrollbar: bool,
    /// Value-presentation settings (issue-32 T06, design §5/§6): versioned,
    /// namespaced per renderer id. Default is version 1 with no renderers
    /// (everything off).
    pub value_presentation: StoredValuePresentationSettings,
}

#[cfg(test)]
mod tests;
