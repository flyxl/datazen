//! The McpSettingsSection state machine and view-models (the state half
//! of `windows/settings/McpSettingsSection.tsx`'s port, T348 — split out
//! of [`super::mcp_settings_section`] for the file-size rule, the
//! `model_profile_form` precedent). The mapping table lives in the
//! section module's header.
//!
//! Carried here until their own tasks absorb them (the `lib_helpers`
//! pattern): `lib/mcpAgentConfig.ts`'s pure half is segment-2's T557 —
//! [`build_mcp_agent_snippet`] / [`format_mcp_cli_command`] /
//! [`McpAgentTarget`] below are its 1:1 rules (the executable-path
//! fetch and its module cache are the host seam).

// No production consumer yet (the settings view wiring track mounts
// the section); this crate's tests are the callers meanwhile.

use rune::TextEdit;

pub use datazen_ui_api::McpPermissionMode;
use datazen_ui_api::{McpHttpStatus, NativeMcpServerSettings};

use crate::commands::ai::mcp::{
    mcp_get_status_request, mcp_http_disable_request, mcp_http_enable_request,
    mcp_http_regenerate_token_request, mcp_http_status_request, mcp_list_all_tools_request,
    mcp_list_audit_log_request, mcp_reload_request, mcp_start_stdio_request, mcp_stop_request,
};
use crate::commands::ai::AiRequest;

// ---------------------------------------------------------------------------
// The view-models (React types/index.ts shapes the section reads)
// ---------------------------------------------------------------------------

crate::state_macros::named_enum! {
    /// `McpAuditRecord['decision']`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum McpAuditDecision {
        Allow => "allow",
        Deny => "deny",
        Timeout => "timeout",
        Cancel => "cancel",
        Read => "read",
    }
    /// The persisted literal, rendered verbatim (React prints the raw
    /// string).
    pub fn as_str;
}

/// `McpAuditRecord` — one audit-log row.
#[derive(Clone, Debug, PartialEq)]
pub struct McpAuditRecordVm {
    pub id: String,
    pub principal_id: String,
    pub connection_id: Option<String>,
    pub database_name: Option<String>,
    pub namespace: Option<String>,
    pub tool: String,
    pub decision: McpAuditDecision,
    pub row_count: Option<i64>,
    pub request_id: Option<String>,
    pub created_at: String,
}

/// One connection of the allowlist (the connectionStore projection —
/// the section reads `id` and `name` only).
#[derive(Clone, Debug, PartialEq)]
pub struct McpConnectionVm {
    pub id: String,
    pub name: String,
}

// ---------------------------------------------------------------------------
// lib/mcpAgentConfig.ts (carried until T557 absorbs it)
// ---------------------------------------------------------------------------

/// `McpAgentTarget`: `'cursor' | 'claude'`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum McpAgentTarget {
    #[default]
    Cursor,
    Claude,
}

/// `McpAgentSnippet` — the built snippet (target, where it goes, the
/// pretty JSON).
#[derive(Clone, Debug, PartialEq)]
pub struct McpAgentSnippet {
    pub target: McpAgentTarget,
    /// Where users typically place this JSON fragment.
    pub config_path_hint: &'static str,
    /// Pretty-printed JSON for the mcpServers wrapper.
    pub json: String,
}

/// `buildMcpAgentSnippet(target, command)`: the `mcpServers` wrapper
/// pretty-printed with 2-space indent (`JSON.stringify(…, null, 2)`),
/// and the per-target path hint.
pub fn build_mcp_agent_snippet(target: McpAgentTarget, command: &str) -> McpAgentSnippet {
    let wrapper = serde_json::json!({
        "mcpServers": {
            "datazen": {
                "command": command,
                "args": ["--mcp"],
            },
        },
    });
    McpAgentSnippet {
        target,
        config_path_hint: match target {
            McpAgentTarget::Cursor => ".cursor/mcp.json (project) or Cursor Settings → MCP",
            McpAgentTarget::Claude => {
                "claude_desktop_config.json (Claude Desktop app support directory)"
            }
        },
        json: serde_json::to_string_pretty(&wrapper).unwrap_or_default(),
    }
}

/// `formatMcpCliCommand`: the CLI launch command, quoted when the
/// executable path contains spaces and not already quoted, `--mcp`
/// appended; an empty/whitespace command falls back to `datazen`.
pub fn format_mcp_cli_command(command: &str) -> String {
    let trimmed = command.trim();
    let trimmed = if trimmed.is_empty() {
        "datazen"
    } else {
        trimmed
    };
    let has_quotes = (trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with('\'') && trimmed.ends_with('\''));
    let quoted = if trimmed.contains(' ') && !has_quotes {
        format!("\"{trimmed}\"")
    } else {
        trimmed.to_owned()
    };
    format!("{quoted} --mcp")
}

// ---------------------------------------------------------------------------
// The section state
// ---------------------------------------------------------------------------

/// `COPIED_FEEDBACK_MS` (2000) — both copy buttons' revert window, in
/// seconds.
pub const MCP_COPIED_WINDOW: f64 = 2.0;
/// The `setTimeout(() => setSaved(false), 2000)` windows.
pub const MCP_SAVED_WINDOW: f64 = 2.0;
/// The status poll's `setInterval` (3000ms), in seconds.
pub const MCP_POLL_INTERVAL: f64 = 3.0;
/// The audit log's fixed page (`mcpListAuditLog(50)`).
pub const MCP_AUDIT_LIMIT: i64 = 50;

/// What a flow that changed a live server does next —
/// `reloadMcpIfRunning`: reload both statuses only when something is
/// running, else nothing (the pending edits ride the next start).
#[derive(Clone, Debug, PartialEq)]
pub enum ReloadIfRunning {
    /// `!running && !httpStatus?.running` — skip.
    Skip,
    /// `mcpReload()` then refresh both statuses.
    Reload,
}

/// `handleToggleEnabled`'s walk: the settings write, the start/stop
/// request, the follow-up refresh — or the early refusal.
#[derive(Clone, Debug, PartialEq)]
pub enum StdioTogglePlan {
    /// The row's guard: a toggle already in flight (`if (!toggling)`).
    Refused,
    /// Persist `mcpServerEnabled`, run the request, then refresh.
    Apply { enabled: bool, request: AiRequest },
}

/// `handleToggleHttp`'s walk.
#[derive(Clone, Debug, PartialEq)]
pub enum HttpTogglePlan {
    /// The row's guard (`httpToggling`).
    Refused,
    /// Enabling with an invalid port: the portInvalid error, no request.
    InvalidPort,
    /// Enabling: `mcpHttpEnable(port)`.
    Enable { port: u16 },
    /// Disabling: `mHttpDisable()`.
    Disable,
}

/// `handleApplyHttpPort`'s walk.
#[derive(Clone, Debug, PartialEq)]
pub enum ApplyPortPlan {
    /// Invalid port: the error, no write.
    InvalidPort,
    /// Persist the port; enable the listener when it (or the setting)
    /// says the HTTP server runs, else just refresh.
    Apply { port: u16, reload: ReloadIfRunning },
}

/// The section's state: the settings projection (host-delivered) plus
/// React's `useState` fields.
#[derive(Clone, Default, PartialEq)]
pub struct McpSettingsSectionState {
    /// The authoritative HTTP listener and policy baseline. Drafts below
    /// deliberately remain separate until a host receipt is accepted.
    pub settings: NativeMcpServerSettings,
    /// The legacy standalone stdio surface retains its own launch flag;
    /// Native uses its actual launch-permission control instead.
    pub stdio_enabled: bool,
    /// React's `onSettingsChange` present: writes go to the host's
    /// draft and the two save buttons stay hidden.
    pub draft_override: bool,
    // ---- host-delivered projections ----
    /// `allTools` (`mcpListAllTools`, mount).
    pub all_tools: Vec<String>,
    /// `connections` (the connectionStore list, mount + host-refreshed).
    pub connections: Vec<McpConnectionVm>,
    // ---- useState ----
    /// `disabledTools`.
    pub disabled_tools: Vec<String>,
    /// `allowedIds`.
    pub allowed_ids: Vec<String>,
    /// `databaseScope` (the textarea's text).
    pub database_scope: TextEdit,
    /// `namespaceScope`.
    pub namespace_scope: TextEdit,
    /// `scopeSaved` — the window's deadline.
    pub scope_saved_until: Option<f64>,
    /// `auditRows`.
    pub audit_rows: Vec<McpAuditRecordVm>,
    /// `auditLoading`.
    pub audit_loading: bool,
    /// `auditError`.
    pub audit_error: Option<String>,
    /// `saved` (the tools block's window).
    pub saved_until: Option<f64>,
    /// `running` (the stdio status poll's latest answer).
    pub running: bool,
    /// `toggling`.
    pub toggling: bool,
    /// `toggleError`.
    pub toggle_error: Option<String>,
    /// `httpStatus` (the HTTP poll's latest answer).
    pub http_status: Option<McpHttpStatus>,
    /// `httpPort` (the port input's text).
    pub http_port: TextEdit,
    /// `httpToggling`.
    pub http_toggling: bool,
    /// `httpError`.
    pub http_error: Option<String>,
    /// `httpToken` (the once-only token the enable/regenerate answer
    /// carried; `null` until then, cleared on disable).
    pub http_token: Option<String>,
    /// `agentTarget`.
    pub agent_target: McpAgentTarget,
    /// `useCopyFeedback`'s window (both copy buttons share it).
    pub copied_until: Option<f64>,
}

impl McpSettingsSectionState {
    pub fn new() -> Self {
        Self::default()
    }

    // ---- the mount effects ----

    /// The mount effect's request pair (tools + audit; the connection
    /// fetch and the status polls are host actions — the host also
    /// re-polls every [`MCP_POLL_INTERVAL`]).
    pub fn on_mount(&self) -> [AiRequest; 4] {
        [
            mcp_list_all_tools_request(),
            mcp_list_audit_log_request(Some(MCP_AUDIT_LIMIT)),
            mcp_get_status_request(),
            mcp_http_status_request(),
        ]
    }

    /// The five resync effects (the `[settings.<key>]` deps): the
    /// settings' values replace the local drafts — a typing user keeps
    /// their draft until the HOST delivers a changed projection.
    pub fn resync_from_settings(&mut self) {
        self.disabled_tools
            .clone_from(&self.settings.disabled_tools);
        self.allowed_ids
            .clone_from(&self.settings.allowed_connection_ids);
        self.database_scope = TextEdit::new(self.settings.allowed_databases.join(", "));
        self.namespace_scope = TextEdit::new(self.settings.allowed_namespaces.join(", "));
        self.http_port = TextEdit::new(self.settings.http_port.to_string());
    }

    /// `mcpListAllTools`' answer.
    pub fn deliver_tools(&mut self, tools: Vec<String>) {
        self.all_tools = tools;
    }

    /// `loadAudit`'s begin (loading armed, error cleared).
    pub fn begin_load_audit(&mut self) {
        self.audit_loading = true;
        self.audit_error = None;
    }

    /// `loadAudit`'s answers.
    pub fn deliver_audit(&mut self, rows: Vec<McpAuditRecordVm>) {
        self.audit_rows = rows;
        self.audit_loading = false;
    }

    pub fn deliver_audit_error(&mut self, message: String) {
        self.audit_error = Some(message);
        self.audit_loading = false;
    }

    /// `refreshStatus`' answer (a failed poll answers `false`).
    pub fn deliver_status(&mut self, running: bool) {
        self.running = running;
    }

    /// `refreshHttpStatus`' answer (a failed poll answers `None`).
    pub fn deliver_http_status(&mut self, mut status: Option<McpHttpStatus>) {
        // Status polls never authorize a one-time token display. The
        // enable/regenerate receipt moves it to its separate field.
        if let Some(status) = &mut status {
            status.token = None;
        }
        self.http_status = status;
    }

    // ---- the stdio toggle ----

    /// `reloadMcpIfRunning`'s predicate.
    pub fn reload_if_running(&self) -> ReloadIfRunning {
        if !self.running && !self.http_status.as_ref().is_some_and(|s| s.running) {
            ReloadIfRunning::Skip
        } else {
            ReloadIfRunning::Reload
        }
    }

    /// `handleToggleEnabled`: the guard, then the write + request plan
    /// (the host persists `mcpServerEnabled`, runs the request, then
    /// `mcpGetStatus`; the answers land through `deliver_status` /
    /// `note_toggle_error`).
    pub fn begin_toggle_enabled(&mut self, enabled: bool) -> StdioTogglePlan {
        if self.toggling {
            return StdioTogglePlan::Refused;
        }
        self.toggling = true;
        self.toggle_error = None;
        let request = if enabled {
            mcp_start_stdio_request()
        } else {
            mcp_stop_request()
        };
        StdioTogglePlan::Apply { enabled, request }
    }

    /// The toggle landed (the `finally`).
    pub fn note_toggle_done(&mut self) {
        self.toggling = false;
    }

    /// The toggle threw: the message surfaces, and a FAILED ENABLE
    /// reverts `mcpServerEnabled` to false (the host persists the
    /// revert — the React catch's second write).
    pub fn note_toggle_error(&mut self, enabled: bool, message: String) {
        self.toggle_error = Some(message);
        self.toggling = false;
        if enabled {
            self.stdio_enabled = false;
        }
    }

    // ---- the HTTP listener ----

    /// `parseHttpPort`: `Number(text)`, integer 0..=65535 or `-1`.
    /// JS's `Number('')` is `0` (the random-port sentinel) and
    /// whitespace trims; a non-decimal parse (hex, floats) is `-1`
    /// here where JS's coercion could read `0x10` as 16 — pathological
    /// input, decimal-only (documented delta).
    pub fn parse_http_port(&self) -> i64 {
        let text = self.http_port.text.trim();
        if text.is_empty() {
            return 0;
        }
        match text.parse::<i64>() {
            Ok(value) if (0..=65535).contains(&value) => value,
            _ => -1,
        }
    }

    /// `handleToggleHttp`: the guard, the port rule, the plan (the
    /// host runs the request and answers with the next status through
    /// `note_http_answer` / `note_http_error`).
    pub fn begin_toggle_http(&mut self, enabled: bool) -> HttpTogglePlan {
        if self.http_toggling {
            return HttpTogglePlan::Refused;
        }
        self.http_toggling = true;
        self.http_error = None;
        if enabled {
            let Ok(port) = u16::try_from(self.parse_http_port()) else {
                self.http_error = Some("mcp.http.portInvalid".to_owned());
                self.http_toggling = false;
                return HttpTogglePlan::InvalidPort;
            };
            HttpTogglePlan::Enable { port }
        } else {
            HttpTogglePlan::Disable
        }
    }

    /// `handleApplyHttpPort`.
    pub fn begin_apply_http_port(&mut self) -> ApplyPortPlan {
        let Ok(port) = u16::try_from(self.parse_http_port()) else {
            self.http_error = Some("mcp.http.portInvalid".to_owned());
            return ApplyPortPlan::InvalidPort;
        };
        self.http_toggling = true;
        self.http_error = None;
        let http_runs =
            self.http_status.as_ref().is_some_and(|s| s.running) || self.settings.http_enabled;
        ApplyPortPlan::Apply {
            port,
            reload: if http_runs {
                ReloadIfRunning::Reload
            } else {
                ReloadIfRunning::Skip
            },
        }
    }

    /// `handleRegenerateHttpToken`: the plan (the host runs the
    /// request; the answer's `token` becomes the once-only display).
    pub fn begin_regenerate_token(&mut self) {
        self.http_toggling = true;
        self.http_error = None;
        self.http_token = None;
    }

    /// The ENABLE answer landed: persist `mcpHttpEnabled: true` +
    /// `mcpHttpPort: configuredPort`, show the once-only token when
    /// the answer carried one, replace the status.
    pub fn note_http_enabled(&mut self, status: McpHttpStatus, token: Option<String>) {
        self.settings.http_enabled = true;
        self.settings.http_port = status.configured_port;
        if let Some(token) = token {
            self.http_token = Some(token);
        }
        self.deliver_http_status(Some(status));
        self.http_toggling = false;
    }

    /// The APPLY-PORT answer landed: the REQUESTED port persists (the
    /// React write is `{ mcpHttpPort: port }`, not the answer's), and
    /// the status/token land only when the re-enable ran (the
    /// refresh-only path answers through `deliver_http_status`).
    pub fn note_http_port_applied(
        &mut self,
        requested_port: u16,
        status: Option<McpHttpStatus>,
        token: Option<String>,
    ) {
        self.settings.http_port = requested_port;
        if let Some(status) = status {
            self.deliver_http_status(Some(status));
            if let Some(token) = token {
                self.http_token = Some(token);
            }
        }
        self.http_toggling = false;
    }

    /// The REGENERATE answer landed: no settings write — the status
    /// replaces and the once-only token shows when the answer carried
    /// one (`next.token ?? null`).
    pub fn note_http_regenerated(&mut self, status: McpHttpStatus, token: Option<String>) {
        if let Some(token) = token {
            self.http_token = Some(token);
        }
        self.deliver_http_status(Some(status));
        self.http_toggling = false;
    }

    /// The disable answer landed: the token clears and the setting
    /// turns off.
    pub fn note_http_disabled(&mut self, status: McpHttpStatus) {
        self.http_token = None;
        self.settings.http_enabled = false;
        self.deliver_http_status(Some(status));
        self.http_toggling = false;
    }

    /// A failed apply/regenerate/toggle (the message surfaces; the
    /// `finally` disarms).
    pub fn note_http_error(&mut self, message: String) {
        self.http_error = Some(message);
        self.http_toggling = false;
    }

    // ---- permission / allowlist / tools / scope ----

    /// `handlePermissionChange`: persist the mode, then reload if
    /// something runs.
    pub fn begin_permission_change(&mut self, mode: McpPermissionMode) -> ReloadIfRunning {
        self.settings.permission_mode = mode;
        self.reload_if_running()
    }

    /// `toggleTool`: membership flip + the immediate
    /// `mcpDisabledTools` write.
    pub fn toggle_tool(&mut self, tool: &str) -> &[String] {
        if self.disabled_tools.iter().any(|n| n == tool) {
            self.disabled_tools.retain(|n| n != tool);
        } else {
            self.disabled_tools.push(tool.to_owned());
        }
        &self.disabled_tools
    }

    /// `toggleAllowed`.
    pub fn toggle_allowed(&mut self, id: &str) -> &[String] {
        if self.allowed_ids.iter().any(|x| x == id) {
            self.allowed_ids.retain(|x| x != id);
        } else {
            self.allowed_ids.push(id.to_owned());
        }
        &self.allowed_ids
    }

    /// `handleEnableAll` / `handleDisableAll`.
    pub fn set_all_tools_enabled(&mut self, enabled: bool) -> &[String] {
        if enabled {
            self.disabled_tools.clear();
        } else {
            self.disabled_tools.clone_from(&self.all_tools);
        }
        &self.disabled_tools
    }

    /// `handleSaveTools`: both writes + the reload + the 2s saved
    /// window.
    pub fn begin_save_tools(&mut self, now: f64) -> ReloadIfRunning {
        self.saved_until = Some(now + MCP_SAVED_WINDOW);
        self.reload_if_running()
    }

    /// `parseScope`: split on newlines/commas, trim, drop empties,
    /// dedup keeping FIRST-SEEN order (`Array.from(new Set(...))`).
    /// Materialize owned strings only for the authoritative write request.
    pub fn parse_scope(text: &str) -> Vec<String> {
        scope_entries(text).into_iter().map(str::to_owned).collect()
    }

    /// Scope dirtiness ignores order, not duplicate counts. Borrow the
    /// trimmed draft entries rather than cloning strings to compare them.
    pub fn scope_dirty(&self) -> bool {
        unordered_lists_differ(
            &scope_entries(&self.database_scope.text),
            &self.settings.allowed_databases,
        ) || unordered_lists_differ(
            &scope_entries(&self.namespace_scope.text),
            &self.settings.allowed_namespaces,
        )
    }

    /// Arm scope-save feedback. The real host request parses the scopes
    /// once via `parse_scope`; arming feedback does not parse them again.
    pub fn begin_save_scope(&mut self, now: f64) -> ReloadIfRunning {
        self.scope_saved_until = Some(now + MCP_SAVED_WINDOW);
        self.reload_if_running()
    }

    /// `toolsDirty`: the local lists vs the settings', sorted.
    pub fn tools_dirty(&self) -> bool {
        unordered_lists_differ(&self.disabled_tools, &self.settings.disabled_tools)
            || unordered_lists_differ(&self.allowed_ids, &self.settings.allowed_connection_ids)
    }

    // ---- the copy feedback and the snippet ----

    /// `useCopyFeedback`'s `copy()`: the clipboard write is the host's
    /// (`tx.copy`); the window arms for [`MCP_COPIED_WINDOW`].
    pub fn note_copied(&mut self, now: f64) {
        self.copied_until = Some(now + MCP_COPIED_WINDOW);
    }

    /// `copied` — either copy button's label flips while `now` is
    /// behind the deadline.
    pub fn copied(&self, now: f64) -> bool {
        self.copied_until.is_some_and(|until| now < until)
    }

    /// The scope block's saved line.
    pub fn scope_saved(&self, now: f64) -> bool {
        self.scope_saved_until.is_some_and(|until| now < until)
    }

    /// The tools block's saved line.
    pub fn tools_saved(&self, now: f64) -> bool {
        self.saved_until.is_some_and(|until| now < until)
    }
}

fn scope_entries(text: &str) -> Vec<&str> {
    let mut seen = Vec::new();
    for entry in text.split([',', '\n']).map(str::trim) {
        if !entry.is_empty() && !seen.contains(&entry) {
            seen.push(entry);
        }
    }
    seen
}

/// Compare the original sorted multiset semantics without duplicating the
/// strings, and avoid even reference vectors for identical ordered lists.
fn unordered_lists_differ<L: AsRef<str>, R: AsRef<str>>(left: &[L], right: &[R]) -> bool {
    if left.len() != right.len() {
        return true;
    }
    if left
        .iter()
        .map(|v| v.as_ref())
        .eq(right.iter().map(|v| v.as_ref()))
    {
        return false;
    }
    let mut left: Vec<_> = left.iter().map(|v| v.as_ref()).collect();
    let mut right: Vec<_> = right.iter().map(|v| v.as_ref()).collect();
    left.sort_unstable();
    right.sort_unstable();
    left != right
}

/// The pure reload request for a `Reload` plan (the host runs it, then
/// re-polls both statuses).
pub fn mcp_reload_request_for_plan() -> AiRequest {
    mcp_reload_request()
}

/// The enable request a plan carries.
pub fn mcp_http_enable_request_for(port: i64) -> AiRequest {
    mcp_http_enable_request(Some(port))
}

/// The disable request a plan carries.
pub fn mcp_http_disable_request_for() -> AiRequest {
    mcp_http_disable_request()
}

/// The regenerate request.
pub fn mcp_http_regenerate_token_request_for() -> AiRequest {
    mcp_http_regenerate_token_request()
}
