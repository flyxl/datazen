//! The driver-command-catalog re-exports the aggregate still owed — ported
//! from React `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` re-exports five command-catalog names from
//! `@datazen/backend-client`: [`CommandCategory`],
//! [`CommandAccessLevel`], [`DriverSaveDialogSpec`],
//! [`DriverCommandMetadata`], [`DriverCommandDefinition`]. Source of truth:
//! `packages/backend-client/src/types/driverCommands.ts` — the DTOs of the
//! driver command catalog (which commands a driver exposes, how risky they
//! are, and what a save-dialog command needs). No Rust home existed
//! (driver-api's catalog is the native registry, not these DTOs), so this
//! module is the mirror.
//!
//! The same TS file's query half (`Value`, `ColumnInfo`, `QueryResult`, …)
//! is [`crate::types::query`]; `Value` itself is owned by
//! `connection_types` (T128).
//!
//! Pure contracts — no IO, no state — so the module compiles for wasm32
//! exactly like its `chart_types` sibling.

use serde::{Deserialize, Serialize};

wire_enum! {
    /// React `CommandCategory` — `'query' | 'mutate' | 'admin' | 'observe' |
    /// 'pubSub' | 'stream' | 'io'` — what kind of work a driver command does.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum CommandCategory {
        Query => "query",
        Mutate => "mutate",
        Admin => "admin",
        Observe => "observe",
        PubSub => "pubSub",
        Stream => "stream",
        Io => "io",
    }
}

wire_enum! {
    /// React `CommandAccessLevel` — `'read' | 'write' | 'highRisk'` — how
    /// dangerous a driver command is.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum CommandAccessLevel {
        Read => "read",
        Write => "write",
        HighRisk => "highRisk",
    }
}

/// React `DriverSaveDialogSpec` — the host-side file dialog a driver
/// command asks for (the field names the driver reads back are part of the
/// contract).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverSaveDialogSpec {
    pub file_name_field: String,
    pub data_base64_field: String,
    pub filter_name: String,
    pub extensions: Vec<String>,
    pub result_path_field: String,
}

/// React `DriverCommandMetadata` — the catalog row of one driver command.
///
/// `risk`, `replacedBy` and `saveDialog` are `?: <T> | null` — null on the
/// wire when set to `None`, absent also accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverCommandMetadata {
    pub category: CommandCategory,
    pub risk: Option<CommandAccessLevel>,
    pub workflow: bool,
    pub ui: bool,
    pub deprecated: bool,
    pub replaced_by: Option<String>,
    pub requires_connection: bool,
    pub save_dialog: Option<DriverSaveDialogSpec>,
}

/// React `DriverCommandDefinition` — one command a driver exposes, with its
/// schema bags (`Record<string, unknown>` → opaque [`Value`] — the input
/// schema is a JSON-schema-ish bag the host validates externally, never
/// structurally here).
///
/// `description` is plain `?:` (absent stays absent);
/// `outputSchema` is `?: Record<string, unknown> | null` — null on the
/// wire when set to `None`, absent also accepted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverCommandDefinition {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub input_schema: serde_json::Value,
    pub output_schema: Option<serde_json::Value>,
    pub permissions: Vec<String>,
    pub metadata: DriverCommandMetadata,
}

#[cfg(test)]
mod tests;
