

use std::collections::{BTreeMap, BTreeSet};

use rune::TextEdit;

pub use datazen_ui_api::{
    McpClientStatus, McpServerConfig as McpServerConfigVm, McpServerTransport as McpTransport,
    McpToolInfo,
};

pub fn is_valid_mcp_server_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}


#[derive(Clone, Default, PartialEq)]
pub struct EnvRowEdit {
    pub key: TextEdit,
    pub value: TextEdit,
}

pub fn env_to_rows(env: &BTreeMap<String, String>) -> Vec<EnvRowEdit> {
    env.iter()
        .map(|(key, value)| EnvRowEdit {
            key: TextEdit::new(key.clone()),
            value: TextEdit::new(value.clone()),
        })
        .collect()
}

pub fn rows_to_env(rows: &[EnvRowEdit]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for row in rows {
        let key = row.key.text.trim().to_owned();
        if !key.is_empty() {
            env.insert(key, row.value.text.clone());
        }
    }
    env
}


#[derive(Clone, Default, PartialEq)]
pub struct McpServerFormDraft {
    pub id: TextEdit,
    pub name: TextEdit,
    pub command: TextEdit,
    pub args: TextEdit,
    pub enabled: bool,
    pub enabled_for_ai: bool,
}

impl McpServerFormDraft {
    pub fn empty() -> Self {
        McpServerFormDraft {
            enabled: true,
            enabled_for_ai: true,
            ..Default::default()
        }
    }

    pub fn from_config(config: &McpServerConfigVm) -> (Self, Vec<EnvRowEdit>) {
        (
            McpServerFormDraft {
                id: TextEdit::new(config.id.clone()),
                name: TextEdit::new(config.name.clone()),
                command: TextEdit::new(config.command.as_deref().unwrap_or_default()),
                args: TextEdit::new(config.args.as_deref().unwrap_or_default().join("\n")),
                enabled: config.enabled,
                enabled_for_ai: config.enabled_for_ai.unwrap_or(true),
            },
            config.env.as_ref().map(env_to_rows).unwrap_or_default(),
        )
    }
}


#[derive(Clone, Debug, PartialEq)]
pub enum SavePlan {
    Refused,
    InvalidId,
    DuplicateId,
    Save { next: Vec<McpServerConfigVm> },
}

impl SavePlan {
    pub fn error_key(&self) -> Option<&'static str> {
        match self {
            SavePlan::InvalidId => Some("mcpClient.invalidId"),
            SavePlan::DuplicateId => Some("mcpClient.duplicateId"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeletePlan {
    pub next: Vec<McpServerConfigVm>,
    pub clear_server_error_id: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct McpClientSectionState {
    pub available: bool,
    pub pending_epoch: Option<u64>,
    pub next_epoch: u64,
    pub queued_actions: Vec<datazen_ui_api::NativeMcpClientAction>,
    pub saved_configs: Vec<McpServerConfigVm>,
    pub mcp_servers: Vec<McpClientStatus>,
    pub mcp_tools: Vec<McpToolInfo>,
    pub mcp_connecting: bool,
    pub mcp_connecting_server_id: Option<String>,
    pub mcp_error: Option<String>,
    pub mcp_server_errors: BTreeMap<String, String>,
    pub expanded_servers: BTreeSet<String>,
    pub show_form: bool,
    pub editing_id: Option<String>,
    pub draft: McpServerFormDraft,
    pub env_rows: Vec<EnvRowEdit>,
    pub saving: bool,
    pub save_error: Option<&'static str>,
}

impl McpClientSectionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn deliver_servers(&mut self, servers: Vec<McpClientStatus>) {
        self.mcp_servers = servers;
    }

    pub fn deliver_tools(&mut self, tools: Vec<McpToolInfo>) {
        self.mcp_tools = tools;
    }


    pub fn trimmed_draft_id(&self) -> &str {
        self.draft.id.text.trim()
    }

    pub fn id_invalid(&self) -> bool {
        let id = self.trimmed_draft_id();
        !id.is_empty() && !is_valid_mcp_server_id(id)
    }

    pub fn id_duplicate(&self) -> bool {
        self.editing_id.is_none()
            && !self.trimmed_draft_id().is_empty()
            && self
                .saved_configs
                .iter()
                .any(|c| c.id == self.trimmed_draft_id())
    }

    pub fn save_disabled(&self) -> bool {
        self.saving
            || self.trimmed_draft_id().is_empty()
            || self.draft.command.text.trim().is_empty()
            || self.id_invalid()
            || self.id_duplicate()
    }


    pub fn start_add(&mut self) {
        self.editing_id = None;
        self.draft = McpServerFormDraft::empty();
        self.env_rows = Vec::new();
        self.save_error = None;
        self.show_form = true;
    }

    pub fn start_edit(&mut self, id: &str) {
        let Some(config) = self.saved_configs.iter().find(|config| config.id == id) else {
            return;
        };
        self.editing_id = Some(config.id.clone());
        let (draft, rows) = McpServerFormDraft::from_config(config);
        self.draft = draft;
        self.env_rows = rows;
        self.save_error = None;
        self.show_form = true;
    }

    pub fn note_id_edited(&mut self) {
        self.save_error = None;
    }

    pub fn set_draft_enabled(&mut self, enabled: bool) {
        self.draft.enabled = enabled;
    }

    pub fn set_draft_enabled_for_ai(&mut self, enabled_for_ai: bool) {
        self.draft.enabled_for_ai = enabled_for_ai;
    }

    pub fn add_env_row(&mut self) {
        self.env_rows.push(EnvRowEdit::default());
    }

    pub fn remove_env_row(&mut self, index: usize) {
        if index < self.env_rows.len() {
            self.env_rows.remove(index);
        }
    }

    pub fn close_form(&mut self) {
        self.show_form = false;
    }

    pub fn begin_save(&mut self) -> SavePlan {
        let trimmed_id = self.trimmed_draft_id().to_owned();
        if trimmed_id.is_empty() || self.draft.command.text.trim().is_empty() {
            return SavePlan::Refused;
        }
        if !is_valid_mcp_server_id(&trimmed_id) {
            self.save_error = Some("mcpClient.invalidId");
            return SavePlan::InvalidId;
        }
        if self.editing_id.is_none() && self.saved_configs.iter().any(|c| c.id == trimmed_id) {
            self.save_error = Some("mcpClient.duplicateId");
            return SavePlan::DuplicateId;
        }
        let config = McpServerConfigVm {
            id: trimmed_id.clone(),
            name: {
                let name = self.draft.name.text.trim().to_owned();
                if name.is_empty() {
                    trimmed_id.clone()
                } else {
                    name
                }
            },
            transport: McpTransport::Stdio,
            command: Some(self.draft.command.text.clone()),
            args: Some(
                self.draft
                    .args
                    .text
                    .split('\n')
                    .map(|line| line.trim().to_owned())
                    .filter(|line| !line.is_empty())
                    .collect(),
            ),
            env: Some(rows_to_env(&self.env_rows)),
            enabled: self.draft.enabled,
            enabled_for_ai: Some(self.draft.enabled_for_ai),
        };
        let next = match &self.editing_id {
            Some(editing) => self
                .saved_configs
                .iter()
                .map(|c| {
                    if c.id == *editing {
                        config.clone()
                    } else {
                        c.clone()
                    }
                })
                .collect::<Vec<_>>(),
            None => {
                let mut next = self.saved_configs.clone();
                next.push(config);
                next
            }
        };
        self.saving = true;
        self.save_error = None;
        SavePlan::Save { next }
    }

    pub fn note_save_ok(&mut self) {
        self.show_form = false;
        self.editing_id = None;
        self.draft = McpServerFormDraft::empty();
        self.env_rows = Vec::new();
        self.saving = false;
    }

    pub fn note_save_failed(&mut self) {
        self.saving = false;
    }


    pub fn delete_plan(&self, id: &str) -> DeletePlan {
        DeletePlan {
            next: self
                .saved_configs
                .iter()
                .filter(|c| c.id != id)
                .cloned()
                .collect(),
            clear_server_error_id: id.to_owned(),
        }
    }

    pub fn toggle_enabled_plan(&self, id: &str, enabled: bool) -> Vec<McpServerConfigVm> {
        self.saved_configs
            .iter()
            .map(|c| {
                if c.id == id {
                    McpServerConfigVm {
                        enabled,
                        ..c.clone()
                    }
                } else {
                    c.clone()
                }
            })
            .collect()
    }


    pub fn toggle_server_tools(&mut self, server_id: &str) {
        if !self.expanded_servers.remove(server_id) {
            self.expanded_servers.insert(server_id.to_owned());
        }
    }

    pub fn is_connecting(&self, id: &str) -> bool {
        self.mcp_connecting && self.mcp_connecting_server_id.as_deref() == Some(id)
    }

    pub fn is_connected(&self, id: &str) -> bool {
        self.mcp_servers.iter().any(|s| s.server_id == id)
    }

    pub fn server_error(&self, id: &str) -> Option<&str> {
        self.mcp_server_errors.get(id).map(String::as_str)
    }

    pub fn tools_for(&self, server_id: &str) -> Vec<&McpToolInfo> {
        self.mcp_tools
            .iter()
            .filter(|tool| tool.server_id == server_id)
            .collect()
    }
}
