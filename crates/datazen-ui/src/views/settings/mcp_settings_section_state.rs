

use rune::TextEdit;

pub use datazen_ui_api::McpPermissionMode;
use datazen_ui_api::{McpHttpStatus, NativeMcpServerSettings};

use crate::commands::ai::mcp::{
    mcp_get_status_request, mcp_http_disable_request, mcp_http_enable_request,
    mcp_http_regenerate_token_request, mcp_http_status_request, mcp_list_all_tools_request,
    mcp_list_audit_log_request, mcp_reload_request, mcp_start_stdio_request, mcp_stop_request,
};
use crate::commands::ai::AiRequest;


crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum McpAuditDecision {
        Allow => "allow",
        Deny => "deny",
        Timeout => "timeout",
        Cancel => "cancel",
        Read => "read",
    }
    pub fn as_str;
}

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

#[derive(Clone, Debug, PartialEq)]
pub struct McpConnectionVm {
    pub id: String,
    pub name: String,
}


#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum McpAgentTarget {
    #[default]
    Cursor,
    Claude,
}

#[derive(Clone, Debug, PartialEq)]
pub struct McpAgentSnippet {
    pub target: McpAgentTarget,
    pub config_path_hint: &'static str,
    pub json: String,
}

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


pub const MCP_COPIED_WINDOW: f64 = 2.0;
pub const MCP_SAVED_WINDOW: f64 = 2.0;
pub const MCP_POLL_INTERVAL: f64 = 3.0;
pub const MCP_AUDIT_LIMIT: i64 = 50;

#[derive(Clone, Debug, PartialEq)]
pub enum ReloadIfRunning {
    Skip,
    Reload,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StdioTogglePlan {
    Refused,
    Apply { enabled: bool, request: AiRequest },
}

#[derive(Clone, Debug, PartialEq)]
pub enum HttpTogglePlan {
    Refused,
    InvalidPort,
    Enable { port: u16 },
    Disable,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApplyPortPlan {
    InvalidPort,
    Apply { port: u16, reload: ReloadIfRunning },
}

#[derive(Clone, Default, PartialEq)]
pub struct McpSettingsSectionState {
    pub settings: NativeMcpServerSettings,
    pub stdio_enabled: bool,
    pub draft_override: bool,
    pub all_tools: Vec<String>,
    pub connections: Vec<McpConnectionVm>,
    pub disabled_tools: Vec<String>,
    pub allowed_ids: Vec<String>,
    pub database_scope: TextEdit,
    pub namespace_scope: TextEdit,
    pub scope_saved_until: Option<f64>,
    pub audit_rows: Vec<McpAuditRecordVm>,
    pub audit_loading: bool,
    pub audit_error: Option<String>,
    pub saved_until: Option<f64>,
    pub running: bool,
    pub toggling: bool,
    pub toggle_error: Option<String>,
    pub http_status: Option<McpHttpStatus>,
    pub http_port: TextEdit,
    pub http_toggling: bool,
    pub http_error: Option<String>,
    pub http_token: Option<String>,
    pub agent_target: McpAgentTarget,
    pub copied_until: Option<f64>,
}

impl McpSettingsSectionState {
    pub fn new() -> Self {
        Self::default()
    }


    pub fn on_mount(&self) -> [AiRequest; 4] {
        [
            mcp_list_all_tools_request(),
            mcp_list_audit_log_request(Some(MCP_AUDIT_LIMIT)),
            mcp_get_status_request(),
            mcp_http_status_request(),
        ]
    }

    pub fn resync_from_settings(&mut self) {
        self.disabled_tools
            .clone_from(&self.settings.disabled_tools);
        self.allowed_ids
            .clone_from(&self.settings.allowed_connection_ids);
        self.database_scope = TextEdit::new(self.settings.allowed_databases.join(", "));
        self.namespace_scope = TextEdit::new(self.settings.allowed_namespaces.join(", "));
        self.http_port = TextEdit::new(self.settings.http_port.to_string());
    }

    pub fn deliver_tools(&mut self, tools: Vec<String>) {
        self.all_tools = tools;
    }

    pub fn begin_load_audit(&mut self) {
        self.audit_loading = true;
        self.audit_error = None;
    }

    pub fn deliver_audit(&mut self, rows: Vec<McpAuditRecordVm>) {
        self.audit_rows = rows;
        self.audit_loading = false;
    }

    pub fn deliver_audit_error(&mut self, message: String) {
        self.audit_error = Some(message);
        self.audit_loading = false;
    }

    pub fn deliver_status(&mut self, running: bool) {
        self.running = running;
    }

    pub fn deliver_http_status(&mut self, mut status: Option<McpHttpStatus>) {
        if let Some(status) = &mut status {
            status.token = None;
        }
        self.http_status = status;
    }


    pub fn reload_if_running(&self) -> ReloadIfRunning {
        if !self.running && !self.http_status.as_ref().is_some_and(|s| s.running) {
            ReloadIfRunning::Skip
        } else {
            ReloadIfRunning::Reload
        }
    }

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

    pub fn note_toggle_done(&mut self) {
        self.toggling = false;
    }

    pub fn note_toggle_error(&mut self, enabled: bool, message: String) {
        self.toggle_error = Some(message);
        self.toggling = false;
        if enabled {
            self.stdio_enabled = false;
        }
    }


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

    pub fn begin_regenerate_token(&mut self) {
        self.http_toggling = true;
        self.http_error = None;
        self.http_token = None;
    }

    pub fn note_http_enabled(&mut self, status: McpHttpStatus, token: Option<String>) {
        self.settings.http_enabled = true;
        self.settings.http_port = status.configured_port;
        if let Some(token) = token {
            self.http_token = Some(token);
        }
        self.deliver_http_status(Some(status));
        self.http_toggling = false;
    }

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

    pub fn note_http_regenerated(&mut self, status: McpHttpStatus, token: Option<String>) {
        if let Some(token) = token {
            self.http_token = Some(token);
        }
        self.deliver_http_status(Some(status));
        self.http_toggling = false;
    }

    pub fn note_http_disabled(&mut self, status: McpHttpStatus) {
        self.http_token = None;
        self.settings.http_enabled = false;
        self.deliver_http_status(Some(status));
        self.http_toggling = false;
    }

    pub fn note_http_error(&mut self, message: String) {
        self.http_error = Some(message);
        self.http_toggling = false;
    }


    pub fn begin_permission_change(&mut self, mode: McpPermissionMode) -> ReloadIfRunning {
        self.settings.permission_mode = mode;
        self.reload_if_running()
    }

    pub fn toggle_tool(&mut self, tool: &str) -> &[String] {
        if self.disabled_tools.iter().any(|n| n == tool) {
            self.disabled_tools.retain(|n| n != tool);
        } else {
            self.disabled_tools.push(tool.to_owned());
        }
        &self.disabled_tools
    }

    pub fn toggle_allowed(&mut self, id: &str) -> &[String] {
        if self.allowed_ids.iter().any(|x| x == id) {
            self.allowed_ids.retain(|x| x != id);
        } else {
            self.allowed_ids.push(id.to_owned());
        }
        &self.allowed_ids
    }

    pub fn set_all_tools_enabled(&mut self, enabled: bool) -> &[String] {
        if enabled {
            self.disabled_tools.clear();
        } else {
            self.disabled_tools.clone_from(&self.all_tools);
        }
        &self.disabled_tools
    }

    pub fn begin_save_tools(&mut self, now: f64) -> ReloadIfRunning {
        self.saved_until = Some(now + MCP_SAVED_WINDOW);
        self.reload_if_running()
    }

    pub fn parse_scope(text: &str) -> Vec<String> {
        scope_entries(text).into_iter().map(str::to_owned).collect()
    }

    pub fn scope_dirty(&self) -> bool {
        unordered_lists_differ(
            &scope_entries(&self.database_scope.text),
            &self.settings.allowed_databases,
        ) || unordered_lists_differ(
            &scope_entries(&self.namespace_scope.text),
            &self.settings.allowed_namespaces,
        )
    }

    pub fn begin_save_scope(&mut self, now: f64) -> ReloadIfRunning {
        self.scope_saved_until = Some(now + MCP_SAVED_WINDOW);
        self.reload_if_running()
    }

    pub fn tools_dirty(&self) -> bool {
        unordered_lists_differ(&self.disabled_tools, &self.settings.disabled_tools)
            || unordered_lists_differ(&self.allowed_ids, &self.settings.allowed_connection_ids)
    }


    pub fn note_copied(&mut self, now: f64) {
        self.copied_until = Some(now + MCP_COPIED_WINDOW);
    }

    pub fn copied(&self, now: f64) -> bool {
        self.copied_until.is_some_and(|until| now < until)
    }

    pub fn scope_saved(&self, now: f64) -> bool {
        self.scope_saved_until.is_some_and(|until| now < until)
    }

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

pub fn mcp_reload_request_for_plan() -> AiRequest {
    mcp_reload_request()
}

pub fn mcp_http_enable_request_for(port: i64) -> AiRequest {
    mcp_http_enable_request(Some(port))
}

pub fn mcp_http_disable_request_for() -> AiRequest {
    mcp_http_disable_request()
}

pub fn mcp_http_regenerate_token_request_for() -> AiRequest {
    mcp_http_regenerate_token_request()
}
