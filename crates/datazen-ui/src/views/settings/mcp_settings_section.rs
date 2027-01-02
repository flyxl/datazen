

use std::rc::Rc;

#[path = "mcp_settings_section/details.rs"]
mod details;
#[path = "mcp_settings_section/http.rs"]
mod http;
#[path = "mcp_settings_section/policy.rs"]
mod policy;

use crate::ui::prelude::*;
use rune::TextEdit;
use rune_kit::State;

use super::mcp_settings_section_state::{
    build_mcp_agent_snippet, McpAgentTarget, McpAuditRecordVm, McpPermissionMode,
    McpSettingsSectionState,
};
use crate::hooks::use_i18n::UseI18n;
use crate::ui::table::{CellValue, Column, DataTable, Row};
use crate::ui::toggle::{Checkbox, Switch};
use crate::views::settings::setting_hint::SettingHint;
use crate::views::settings::settings_ui::{
    plain_row, section_title, setting_row, toggle_row, ToggleRow as ToggleRowSpec,
};

const DOT: f32 = 8.0;
const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
const TEXT_SM: TextStyle = TextStyle::new(14.0, 400.0);
const TEXT_SM_MEDIUM: TextStyle = TextStyle::new(14.0, 500.0);

pub struct McpSettingsSection<'a, S: 'static> {
    state: &'a McpSettingsSectionState,
    dark: bool,
    native_http_only: bool,
    now: f64,
    app_executable_path: String,
    database_scope_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    namespace_scope_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    http_port_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for McpSettingsSection<'_, S> {
        on_toggle_enabled(&mut S, bool);
        on_toggle_http(&mut S, bool);
        on_apply_port(&mut S);
        on_regenerate_token(&mut S);
        on_permission_change(&mut S, McpPermissionMode);
        on_toggle_tool(&mut S, String);
        on_toggle_allowed(&mut S, String);
        on_enable_all(&mut S);
        on_disable_all(&mut S);
        on_save_tools(&mut S);
        on_save_scope(&mut S);
        on_copy_snippet(&mut S);
        on_copy_token(&mut S, &mut Tx);
        on_set_agent_target(&mut S, McpAgentTarget);
        on_refresh_audit(&mut S);
    }
}

impl<'a, S: 'static> McpSettingsSection<'a, S> {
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
            callbacks: Default::default(),
        }
    }

    pub fn native_http_only(mut self) -> Self {
        self.native_http_only = true;
        self
    }

    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);
        let state = self.state;
        let now = self.now;

        let mut body = crate::ui::layout::stack("mcp-settings-section", 16.0);

        body = body.child(section_title(
            &k,
            layer,
            "mcp-settings-title".to_owned(),
            t("mcp.title"),
            Some(t("mcp.description")),
        ));

        if !self.native_http_only {
            body = body.child(toggle_row::<S>(
                &k,
                layer,
                ToggleRowSpec {
                    key: "mcp-stdio-toggle".to_owned(),
                    label: t("mcp.enabled"),
                    hint: Some(t("mcp.enabledHint")),
                    checked: state.stdio_enabled,
                    disabled: state.toggling,
                },
                self.callbacks
                    .on_toggle_enabled
                    .clone()
                    .unwrap_or_else(|| Rc::new(|_s: &mut S, _v: bool| {})),
            ));

            body = body.child(plain_row(
                &k,
                "mcp-stdio-status-row",
                t("mcp.status"),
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

        body = body.child(self.http_block(&k, layer));

        body = body.child(self.permission_block(&k, layer));

        body = body.child(self.allowlist_block(&k, layer));

        body = body.child(self.scope_block(&k, layer, dark));

        if !self.native_http_only {
            body = body.child(self.snippet_card(&k, layer, now));
        }

        if !state.all_tools.is_empty() {
            body = body.child(self.tools_block(&k, layer, now));
        } else if state.tools_dirty() {
            body = body.child(self.tools_save_row(&k, now));
        }

        if !self.native_http_only {
            body = body.child(self.audit_block(&k, layer, dark));
        }

        body
    }
}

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

fn target_key(target: McpAgentTarget) -> &'static str {
    match target {
        McpAgentTarget::Cursor => "cursor",
        McpAgentTarget::Claude => "claude",
    }
}

fn status_dot(k: &Kit, on: bool, label: &str, key: &str) -> El {
    let color = if on { k.c.success.fg } else { k.c.text_muted };
    crate::ui::layout::control_group(key.to_owned(), 8.0)
        .pt(8.0)
        .child(
            col()
                .key(format!("{key}-dot"))
                .size(DOT, DOT)
                .radius(DOT / 2.0)
                .fill(color),
        )
        .child(
            k.base_text(label.to_owned(), TEXT_SM)
                .key(format!("{key}-label")),
        )
}

fn error_line(k: &Kit, key: &str, message: &str) -> El {
    k.error_text(message.to_owned(), TEXT_XS)
        .key(key.to_owned())
}
