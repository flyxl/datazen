//! Port of `packages/frontend/src/types/wapp.ts` (T295) — the Runtime
//! Workspace App (wapp) host types the frontend reads.
//!
//! The React file's own header records the twin law: it **mirrors**
//! `crates/datazen/src/wapps/manifest.rs` (serde camelCase) and the
//! `WappSummary` payload of the `list_wapps` host command. The kernel's
//! manifest struct stays the authoritative validator (id/semver/path rules,
//! `deny_unknown_fields`); this module is the **frontend's wasm-safe
//! contract mirror** — the same wire shapes decoded leniently (a TS type
//! never rejects unknown fields), one definition per interface the React
//! file declares, plus the `WAPP_API_VERSION` handshake constant the file
//! owns on its side.
//!
//! The file is NOT on the `types/index.ts` aggregate's re-export surface
//! (its importers — the wapps views and the install dialog — import
//! `'../types/wapp'` directly), so the family root does not re-export this
//! module either: reachability rides the module path
//! `datazen_ui_api::types::wapp`, the twin of React's import path.
//!
//! Pure contracts — no IO, no state — wasm32-clean like the family.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// React `WAPP_API_VERSION = 2` — the API version handshake; must match
/// `WAPP_API_VERSION` on the kernel side (`crate`-local there, mirrored
/// here). The pin below asserts the literal.
pub const WAPP_API_VERSION: u32 = 2;

/// React `WappPermission` — serialized strings of the kernel `Permission`
/// enum (serde renames): the five permissions a wapp can be granted.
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
    /// The wire spelling (the kernel enum's own `as_str`).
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

/// React `WappPageContribution` — a page contribution from a wapp manifest.
/// Only `workspace` is supported by this host (`showIn`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappPageContribution {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub show_in: String,
}

/// React `WappThemeContribution` — a theme contribution from a wapp
/// manifest: the tokens CSS path, the light/dark modes, and the legacy
/// pack's optional overlays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappThemeContribution {
    pub id: String,
    pub name: String,
    /// Package-relative path to the tokens CSS file.
    pub tokens_css: String,
    /// Non-empty subset of `light` / `dark`.
    pub modes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_image: Option<String>,
    /// Optional CodeMirror color overlay (legacy ThemePack `editor.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_json: Option<String>,
    /// Optional chart series palette (legacy `charts.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charts_json: Option<String>,
    /// Optional directory of semantic icon overrides named
    /// `<semanticId>.svg|.webp|.png` (legacy `icons/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icons_dir: Option<String>,
}

/// React `WappContributions` — the manifest's two contribution lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappContributions {
    #[serde(default)]
    pub pages: Vec<WappPageContribution>,
    #[serde(default)]
    pub themes: Vec<WappThemeContribution>,
}

/// React `WappAiTool` — one AI tool a wapp declares. The TS `command` leg
/// is the `'query' | 'execute'` literal union; the kernel keeps the same
/// rule by string validation, the mirror keeps it as the enum the union
/// spells.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappAiTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub read_only: bool,
    pub command: WappAiToolCommand,
    /// Persistent connection id resolved by the host; never passed to the
    /// model.
    pub connection: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// JSON Schema for the model-supplied arguments (an object).
    pub input_schema: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<BTreeMap<String, serde_json::Value>>,
}

/// The TS `'query' | 'execute'` literal union on [`WappAiTool::command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WappAiToolCommand {
    #[serde(rename = "query")]
    Query,
    #[serde(rename = "execute")]
    Execute,
}

/// React `WappAiContribution` — the manifest's opt-in AI tools block.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappAiContribution {
    #[serde(default)]
    pub tools: Vec<WappAiTool>,
}

/// React `WappAiToolSummary` — the summary strip a `WappSummary` carries
/// when the manifest declares AI tools.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappAiToolSummary {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub read_only: bool,
}

/// React `WappManifest` — the full manifest as returned by the host's
/// `get_wapp_manifest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional package-level icon (square brand image) shown in wapp lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default)]
    pub contributes: WappContributions,
    #[serde(default)]
    pub permissions: Vec<WappPermission>,
    /// Reserved for P2 backend extensions; must be null/absent in v1 (the
    /// kernel rejects a present value — the mirror just carries it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<serde_json::Value>,
    /// Opt-in AI tools declared by the plugin manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<WappAiContribution>,
}

/// React `WappPageSummary` — a page entry inside a `WappSummary` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappPageSummary {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// React `WappThemeSummary` — a theme entry inside a `WappSummary` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WappThemeSummary {
    pub id: String,
    pub name: String,
    pub modes: Vec<String>,
}

/// React `WappSummary` — the installed wapp row as returned by the host's
/// `list_wapps` command.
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
    /// Optional package-level icon path (mirrors `WappManifest.icon`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub permissions: Vec<WappPermission>,
    #[serde(default)]
    pub pages: Vec<WappPageSummary>,
    #[serde(default)]
    pub themes: Vec<WappThemeSummary>,
    /// Present only when the manifest declares AI tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_tools: Option<Vec<WappAiToolSummary>>,
}

#[cfg(test)]
mod tests;
