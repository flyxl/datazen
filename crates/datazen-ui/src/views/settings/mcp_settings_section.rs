//! Port of `packages/frontend/src/windows/settings/McpSettingsSection.tsx`
//! (T348, split) — Settings → AI → MCP Server.
//!
//! The MCP host service's administration surface: the stdio server's
//! enable toggle with its live status dot, the Streamable HTTP
//! listener block (enable, the port field with its apply, the running
//! status + bound port, the once-only token with regenerate/copy),
//! the three permission modes, the connection allowlist, the
//! database/namespace scope textareas, the Cursor/Claude agent config
//! snippet with copy, the exposed-tools list with per-tool switches
//! and enable/disable-all, and the audit log table.
//!
//! ## What maps where
//!
//! - `useLocaleDomains(['mcp'])` is elided, the T018 ruling (the
//!   zh-CN `mcp.ts` pack is compiled in by `build.rs`).
//! - The settings store and `onSettingsChange` draft-override mode:
//!   the projection lands in
//!   [`McpSettingsSectionState::settings`] (kept current by the host);
//!   [`McpSettingsSectionState::draft_override`] is React's
//!   `onSettingsChange` present — the two save buttons hide and every
//!   write routes to the host slot instead.
//! - Every `aiCommands.*` call is a host action slot (the
//!   `language_packs_card` convention); the mount effect's request
//!   quartet and the 3s poll are
//!   [`McpSettingsSectionState::on_mount`] + [`MCP_POLL_INTERVAL`]
//!   (the host wakes and re-delivers).
//! - The five `[settings.<key>]` resync effects are
//!   [`McpSettingsSectionState::resync_from_settings`] (the host calls
//!   it on every settings delivery).
//! - `handleToggleEnabled` / `handleToggleHttp` / `handleApplyHttpPort`
//!   / `handleRegenerateHttpToken` are the `begin_*` plan methods +
//!   `note_*` answers in the state module; `reloadMcpIfRunning`'s
//!   predicate is [`McpSettingsSectionState::reload_if_running`].
//! - `parseScope` / `scopeDirty` / `toolsDirty` / `parseHttpPort` are
//!   the state module's pure rules.
//! - `useCopyFeedback(2000)` is the `copied_until` deadline
//!   ([`MCP_COPIED_WINDOW`]); the clipboard write is the host's
//!   `on_copy_*` slot.
//! - `lib/mcpAgentConfig.ts` (segment-2's T557) is carried in the
//!   state module ([`build_mcp_agent_snippet`] and friends, the
//!   `lib_helpers` pattern); `useAppExecutablePath` is the host seam
//!   (the snippet takes the resolved path as a build argument).
//! - `SectionTitle` / `SettingRow` / `ToggleRow` are the
//!   `settingsUi.tsx` port; the hand-drawn switches (the HTTP enable
//!   checkbox, the per-tool switches) are the kit [`Switch`]; the
//!   permission radios and the allowlist checkboxes are the kit
//!   [`Checkbox`] (the kit has no radio atom — a square where React
//!   drew a circle, the visible delta); the audit table is
//!   [`crate::ui::table::DataTable`].
//! - React `Button` variants map per T022: `secondary` → `Outline`,
//!   `primary` → `Submit`.
//!
//! ## Keys
//!
//! React `data-testid` values stay verbatim: `mcp-http-toggle`,
//! `mcp-http-port`, `mcp-http-apply-port`, `mcp-http-regenerate`,
//! `mcp-http-token`, `mcp-http-copy`. Everything else derives from the
//! section key base: the stdio toggle `mcp-stdio-toggle`, the status
//! line `mcp-stdio-status`, the HTTP block `mcp-http-block` (status
//! line `mcp-http-status`, actual-port `mcp-http-actual-port`, token
//! card `mcp-http-token-card`, token-once line `mcp-http-token-once`),
//! one permission card `mcp-permission-{value}`, the allowlist
//! `mcp-allowlist` (one row `mcp-allowlist-{id}`), the scope block
//! `mcp-scope` (databases `mcp-scope-databases`, namespaces
//! `mcp-scope-namespaces`, save `mcp-scope-save`, saved line
//! `mcp-scope-saved`), the snippet card `mcp-agent-snippet` (tab
//! `mcp-agent-tab-{target}`, copy `mcp-agent-copy`, path hint
//! `mcp-agent-path`, the JSON `mcp-agent-json`), the tools block
//! `mcp-tools` (heading `mcp-tools-title`, enable-all
//! `mcp-tools-enable-all`, disable-all `mcp-tools-disable-all`, one
//! row `mcp-tool-{name}`, save `mcp-tools-save`, saved line
//! `mcp-tools-saved`), and the audit block `mcp-audit` (refresh
//! `mcp-audit-refresh`, table `mcp-audit-table`).
//!
//! Known deltas (documented, not silent): the two scope textareas and
//! the port field render as the kit's single-line [`TextField`]
//! (values and parses keep the newline form); the permission radios
//! render as checkboxes; `Number()`'s hex coercion reads `-1` here
//! (decimal only — see the state module's `parse_http_port`); the
//! audit table's column widths are the atom's defaults (React's
//! `text-xs` table has no widths either).

// No production consumer yet (the settings view wiring track mounts
// the section); this crate's tests are the callers meanwhile.
#![allow(dead_code)]

use std::rc::Rc;

#[path = "mcp_settings_section/details.rs"]
mod details;
#[path = "mcp_settings_section/http.rs"]
mod http;
#[path = "mcp_settings_section/policy.rs"]
mod policy;

use rune::{col, row, text, El, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, State};

use super::mcp_settings_section_state::{
    build_mcp_agent_snippet, McpAgentTarget, McpAuditRecordVm, McpPermissionMode,
    McpSettingsSectionState,
};
use crate::hooks::use_i18n::UseI18n;
use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::table::{CellValue, Column, DataTable, Row};
use crate::ui::toggle::{Checkbox, Switch};
use crate::views::settings::setting_hint::SettingHint;
use crate::views::settings::settings_ui::{
    section_title, setting_row, toggle_row, ToggleRow as ToggleRowSpec,
};

/// The status dot's size.
const DOT: f32 = 8.0;
/// React `text-xs` / `text-sm` / `text-[11px]`… the settingsUi sizes.
const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
const TEXT_SM: TextStyle = TextStyle::new(14.0, 400.0);
const TEXT_SM_MEDIUM: TextStyle = TextStyle::new(14.0, 500.0);

/// `McpSettingsSection()`: the section over the state and the host's
/// action slots.
pub struct McpSettingsSection<'a, S: 'static> {
    state: &'a McpSettingsSectionState,
    dark: bool,
    native_http_only: bool,
    /// The host clock the saved/copied windows read (the host passes
    /// `tx.clock()` at build time).
    now: f64,
    /// The resolved executable path (`useAppExecutablePath` — the host
    /// seam; `datazen` until it answers).
    app_executable_path: String,
    // the three text inputs' lenses
    database_scope_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    namespace_scope_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    http_port_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    // host actions
    on_toggle_enabled: Option<Rc<dyn Fn(&mut S, bool)>>,
    on_toggle_http: Option<Rc<dyn Fn(&mut S, bool)>>,
    on_apply_port: Option<Rc<dyn Fn(&mut S)>>,
    on_regenerate_token: Option<Rc<dyn Fn(&mut S)>>,
    on_permission_change: Option<Rc<dyn Fn(&mut S, McpPermissionMode)>>,
    on_toggle_tool: Option<Rc<dyn Fn(&mut S, String)>>,
    on_toggle_allowed: Option<Rc<dyn Fn(&mut S, String)>>,
    on_enable_all: Option<Rc<dyn Fn(&mut S)>>,
    on_disable_all: Option<Rc<dyn Fn(&mut S)>>,
    on_save_tools: Option<Rc<dyn Fn(&mut S)>>,
    on_save_scope: Option<Rc<dyn Fn(&mut S)>>,
    on_copy_snippet: Option<Rc<dyn Fn(&mut S)>>,
    on_copy_token: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    on_set_agent_target: Option<Rc<dyn Fn(&mut S, McpAgentTarget)>>,
    on_refresh_audit: Option<Rc<dyn Fn(&mut S)>>,
}

impl<'a, S: 'static> McpSettingsSection<'a, S> {
    /// The section over the state, the clock, the executable path and
    /// the three text-input lenses.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: &'a McpSettingsSectionState,
        dark: bool,
        now: f64,
        app_executable_path: impl Into<String>,
        database_scope_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        namespace_scope_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        http_port_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            state,
            dark,
            native_http_only: false,
            now,
            app_executable_path: app_executable_path.into(),
            database_scope_edit: Rc::new(database_scope_edit),
            namespace_scope_edit: Rc::new(namespace_scope_edit),
            http_port_edit: Rc::new(http_port_edit),
            on_toggle_enabled: None,
            on_toggle_http: None,
            on_apply_port: None,
            on_regenerate_token: None,
            on_permission_change: None,
            on_toggle_tool: None,
            on_toggle_allowed: None,
            on_enable_all: None,
            on_disable_all: None,
            on_save_tools: None,
            on_save_scope: None,
            on_copy_snippet: None,
            on_copy_token: None,
            on_set_agent_target: None,
            on_refresh_audit: None,
        }
    }

    /// Render the server controls hosted by Native's loopback HTTP listener.
    /// Stdio launch, agent snippets, and the legacy audit endpoint are not
    /// part of that host surface.
    pub fn native_http_only(mut self) -> Self {
        self.native_http_only = true;
        self
    }

    /// `handleToggleEnabled(next)` — the stdio toggle row.
    pub fn on_toggle_enabled(mut self, f: impl Fn(&mut S, bool) + 'static) -> Self {
        self.on_toggle_enabled = Some(Rc::new(f));
        self
    }
    /// `handleToggleHttp(next)` — the HTTP enable checkbox.
    pub fn on_toggle_http(mut self, f: impl Fn(&mut S, bool) + 'static) -> Self {
        self.on_toggle_http = Some(Rc::new(f));
        self
    }
    /// `handleApplyHttpPort`.
    pub fn on_apply_port(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_apply_port = Some(Rc::new(f));
        self
    }
    /// `handleRegenerateHttpToken`.
    pub fn on_regenerate_token(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_regenerate_token = Some(Rc::new(f));
        self
    }
    /// `handlePermissionChange(mode)`.
    pub fn on_permission_change(mut self, f: impl Fn(&mut S, McpPermissionMode) + 'static) -> Self {
        self.on_permission_change = Some(Rc::new(f));
        self
    }
    /// `toggleTool(name)`.
    pub fn on_toggle_tool(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_toggle_tool = Some(Rc::new(f));
        self
    }
    /// `toggleAllowed(id)`.
    pub fn on_toggle_allowed(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_toggle_allowed = Some(Rc::new(f));
        self
    }
    /// `handleEnableAll`.
    pub fn on_enable_all(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_enable_all = Some(Rc::new(f));
        self
    }
    /// `handleDisableAll`.
    pub fn on_disable_all(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_disable_all = Some(Rc::new(f));
        self
    }
    /// `handleSaveTools`.
    pub fn on_save_tools(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_save_tools = Some(Rc::new(f));
        self
    }
    /// `handleSaveScope`.
    pub fn on_save_scope(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_save_scope = Some(Rc::new(f));
        self
    }
    /// `handleCopySnippet` (the host also writes the clipboard).
    pub fn on_copy_snippet(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_copy_snippet = Some(Rc::new(f));
        self
    }
    /// The token's copy button.
    pub fn on_copy_token(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_copy_token = Some(Rc::new(f));
        self
    }
    /// `setAgentTarget(target)`.
    pub fn on_set_agent_target(mut self, f: impl Fn(&mut S, McpAgentTarget) + 'static) -> Self {
        self.on_set_agent_target = Some(Rc::new(f));
        self
    }
    /// `loadAudit` (the refresh link).
    pub fn on_refresh_audit(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_refresh_audit = Some(Rc::new(f));
        self
    }

    /// The section body.
    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);
        let state = self.state;
        let now = self.now;

        let mut body = col().key("mcp-settings-section").w_full().gap(16.0);

        body = body.child(section_title(
            &k,
            layer,
            "mcp-settings-title".to_owned(),
            t("mcp.title"),
            Some(t("mcp.description")),
        ));

        if !self.native_http_only {
            // The stdio enable toggle (the guard refuses while toggling).
            body = body.child(toggle_row::<S>(
                &k,
                layer,
                ToggleRowSpec {
                    key: "mcp-stdio-toggle".to_owned(),
                    label: t("mcp.enabled"),
                    hint: Some(t("mcp.enabledHint")),
                    checked: state.settings.mcp_server_enabled.unwrap_or(false),
                    disabled: state.toggling,
                },
                self.on_toggle_enabled
                    .clone()
                    .unwrap_or_else(|| Rc::new(|_s: &mut S, _v: bool| {})),
            ));

            // The stdio status line.
            body = body.child(setting_row(
                &k,
                layer,
                "mcp-stdio-status-row".to_owned(),
                t("mcp.status"),
                None,
                status_dot(
                    &k,
                    state.running,
                    if state.running {
                        t("mcp.running")
                    } else {
                        t("mcp.stopped")
                    },
                    "mcp-stdio-status",
                ),
            ));

            if let Some(message) = &state.toggle_error {
                body = body.child(error_line(&k, "mcp-toggle-error", message));
            }
        }

        // The HTTP listener block.
        body = body.child(self.http_block(&k, layer));

        // The permission modes.
        body = body.child(self.permission_block(&k, layer));

        // The connection allowlist.
        body = body.child(self.allowlist_block(&k, layer));

        // The scope block.
        body = body.child(self.scope_block(&k, layer, dark));

        if !self.native_http_only {
            // The stdio agent snippet card.
            body = body.child(self.snippet_card(&k, layer, now));
        }

        // The tools list (and its no-tools dirty fallback).
        if !state.all_tools.is_empty() {
            body = body.child(self.tools_block(&k, layer, now));
        } else if state.tools_dirty() {
            body = body.child(self.tools_save_row(&k, now));
        }

        if !self.native_http_only {
            // The audit log is owned by the legacy AI command surface.
            body = body.child(self.audit_block(&k, layer, dark));
        }

        body
    }
}

/// The permission mode's (label, hint) keys.
fn mode_labels(mode: McpPermissionMode) -> (&'static str, &'static str) {
    match mode {
        McpPermissionMode::ReadOnly => ("mcp.permission.readOnly", "mcp.permission.readOnlyHint"),
        McpPermissionMode::SafeWrite => {
            ("mcp.permission.safeWrite", "mcp.permission.safeWriteHint")
        }
        McpPermissionMode::HighRiskWrite => (
            "mcp.permission.highRiskWrite",
            "mcp.permission.highRiskWriteHint",
        ),
    }
}

/// The agent target's key suffix.
fn target_key(target: McpAgentTarget) -> &'static str {
    match target {
        McpAgentTarget::Cursor => "cursor",
        McpAgentTarget::Claude => "claude",
    }
}

/// The status line: the green/muted dot + the label.
fn status_dot(k: &Kit, on: bool, label: &str, key: &str) -> El {
    let color = if on { k.c.success.fg } else { k.c.text_muted };
    row()
        .key(key.to_owned())
        .gap(8.0)
        .center_y()
        .pt(8.0)
        .child(
            col()
                .key(format!("{key}-dot"))
                .size(DOT, DOT)
                .radius(DOT / 2.0)
                .fill(color),
        )
        .child(
            text(label.to_owned())
                .key(format!("{key}-label"))
                .font(TEXT_SM)
                .color(k.c.text_base),
        )
}

/// React's `text-xs text-red-500` error line.
fn error_line(k: &Kit, key: &str, message: &str) -> El {
    text(message.to_owned())
        .key(key.to_owned())
        .font(TEXT_XS)
        .color(k.c.danger.fg)
}
