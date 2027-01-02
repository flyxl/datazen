

use rune::TextEdit;

pub use datazen_ui_api::McpPermissionMode;
use datazen_ui_api::{McpHttpStatus, NativeMcpServerSettings};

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
    Apply { port: u16 },
}

#[derive(Clone, Default, PartialEq)]
pub struct McpSettingsSectionState {
    pub settings: NativeMcpServerSettings,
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


    pub fn resync_from_settings(&mut self) {
        self.disabled_tools
            .clone_from(&self.settings.disabled_tools);
        self.allowed_ids
            .clone_from(&self.settings.allowed_connection_ids);
        self.database_scope = TextEdit::new(self.settings.allowed_databases.join(", "));
        self.namespace_scope = TextEdit::new(self.settings.allowed_namespaces.join(", "));
        self.http_port = TextEdit::new(self.settings.http_port.to_string());
    }

    pub fn deliver_http_status(&mut self, mut status: Option<McpHttpStatus>) {
        if let Some(status) = &mut status {
            status.token = None;
        }
        self.http_status = status;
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
        ApplyPortPlan::Apply { port }
    }

    pub fn begin_regenerate_token(&mut self) {
        self.http_toggling = true;
        self.http_error = None;
        self.http_token = None;
    }

    pub fn note_http_error(&mut self, message: String) {
        self.http_error = Some(message);
        self.http_toggling = false;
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

    pub fn begin_save_tools(&mut self, now: f64) {
        self.saved_until = Some(now + MCP_SAVED_WINDOW);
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

    pub fn begin_save_scope(&mut self, now: f64) {
        self.scope_saved_until = Some(now + MCP_SAVED_WINDOW);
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
