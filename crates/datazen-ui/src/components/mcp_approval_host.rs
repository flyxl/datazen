
use crate::ui::prelude::*;
use std::rc::Rc;

use chrono::DateTime;
pub use datazen_ui_api::McpApprovalDecision;
use rune::ScrollSpec;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ui::dialog::{focused_enter, keyboard_scroll, Dialog};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApprovalRequest {
    pub request_id: String,
    pub tool: String,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub sql: Option<String>,
    pub arguments: Value,
    pub created_at: String,
    pub expires_at: String,
    pub timeout_ms: u64,
}

impl McpApprovalRequest {
    pub fn new(tool: impl Into<String>, request_id: impl Into<String>) -> Self {
        Self {
            request_id: request_id.into(),
            tool: tool.into(),
            connection_id: None,
            database: None,
            namespace: None,
            sql: None,
            arguments: Value::Null,
            created_at: String::new(),
            expires_at: String::new(),
            timeout_ms: 0,
        }
    }

    pub fn expires_at_ms(&self) -> Option<i64> {
        DateTime::parse_from_rfc3339(&self.expires_at)
            .ok()
            .map(|stamp| stamp.timestamp_millis())
    }
}

impl From<datazen_ui_api::McpApprovalRequest> for McpApprovalRequest {
    fn from(value: datazen_ui_api::McpApprovalRequest) -> Self {
        Self {
            request_id: value.request_id,
            tool: value.tool,
            connection_id: value.connection_id,
            database: value.database,
            namespace: value.namespace,
            sql: value.sql,
            arguments: Value::Object(value.arguments),
            created_at: value.created_at,
            expires_at: value.expires_at,
            timeout_ms: value.timeout_ms,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct McpApprovalHostState {
    queue: Vec<McpApprovalRequest>,
    responding: bool,
    error: Option<String>,
    audit_error: Option<String>,
    timed_out: Vec<String>,
}

impl McpApprovalHostState {
    pub fn current(&self) -> Option<&McpApprovalRequest> {
        self.queue.first()
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn push_request(&mut self, request: McpApprovalRequest) {
        if request.request_id.is_empty() || request.tool.is_empty() {
            return;
        }
        if self
            .queue
            .iter()
            .any(|item| item.request_id == request.request_id)
        {
            return;
        }
        self.queue.push(request);
    }

    pub fn set_audit_error(&mut self, message: Option<String>) {
        self.audit_error =
            Some(message.unwrap_or_else(|| t("mcp.approval.auditFailed").to_owned()));
    }

    pub fn clear_audit_error(&mut self) {
        self.audit_error = None;
    }

    pub fn audit_error(&self) -> Option<&str> {
        self.audit_error.as_deref()
    }

    pub fn begin_responding(&mut self) {
        self.responding = true;
        self.error = None;
    }

    pub fn fail_response(&mut self, message: Option<String>) {
        self.error = Some(message.unwrap_or_else(|| t("mcp.approval.respondFailed").to_owned()));
        self.responding = false;
    }

    pub fn finish_response(&mut self, request_id: &str) {
        self.retire_request(request_id);
        self.responding = false;
    }

    pub(crate) fn retire_request(&mut self, request_id: &str) -> bool {
        let current = self
            .current()
            .is_some_and(|item| item.request_id == request_id);
        self.queue.retain(|item| item.request_id != request_id);
        if current {
            self.responding = false;
            self.error = None;
        }
        current
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn responding(&self) -> bool {
        self.responding
    }

    pub fn seconds_left(&self, now_ms: i64) -> u64 {
        let Some(current) = self.queue.first() else {
            return 0;
        };
        let remaining = current
            .expires_at_ms()
            .map(|expires_at| expires_at.saturating_sub(now_ms))
            .unwrap_or(0);
        if remaining <= 0 {
            0
        } else {
            (remaining as u64).div_ceil(1000)
        }
    }

    pub fn expire_check(&mut self, now_ms: i64) -> Option<String> {
        let Some(current) = self.queue.first() else {
            return None;
        };
        let remaining = current
            .expires_at_ms()
            .map(|expires_at| expires_at.saturating_sub(now_ms))
            .unwrap_or(0);
        if remaining > 0 {
            return None;
        }
        if self.timed_out.iter().any(|id| id == &current.request_id) {
            return None;
        }
        self.timed_out.push(current.request_id.clone());
        Some(current.request_id.clone())
    }

    pub fn forget_timed_out(&mut self, request_id: &str) {
        self.timed_out.retain(|id| id != request_id);
    }
}

pub struct McpApprovalHost<S: 'static> {
    key: String,
    callbacks: Callbacks<S>,
}

impl<S: 'static> Default for McpApprovalHost<S> {
    fn default() -> Self {
        Self::new()
    }
}

crate::ui::callback_group! {
    Callbacks<S> for McpApprovalHost<S> {
        on_allow_once(&mut S, &str);
        on_deny(&mut S, &str);
        on_stop(&mut S, &str);
        on_dismiss_audit(&mut S);
    }
}

impl<S: 'static> McpApprovalHost<S> {
    pub fn new() -> Self {
        Self {
            callbacks: Default::default(),
            key: "mcp-approval-host".to_string(),
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
    }

    pub fn build(
        self,
        state: &McpApprovalHostState,
        now_ms: i64,
        dark: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let k = kit(dark);
        let mut root = col().key(self.key.clone()).fit_width();
        if let Some(current) = state.current() {
            self.request_dialog(&k, state, current, now_ms, layer);
        }
        root.push_some(state.audit_error(), |audit_error| {
            self.audit_toast(&k, audit_error)
        });
        root
    }

    fn request_dialog(
        &self,
        k: &rune_kit::Kit,
        state: &McpApprovalHostState,
        current: &McpApprovalRequest,
        now_ms: i64,
        layer: &mut Vec<El>,
    ) {
        let seconds = state.seconds_left(now_ms);
        let mut body = col().w_full().gap(16.0).child(self.detail_rows(k, current));
        if let Some(sql) = current.sql.as_deref().filter(|sql| !sql.is_empty()) {
            body = body.child(self.sql_block(k, sql));
        }
        body = body.child(self.arguments_block(k, current));
        body.push_some(state.error(), |error| {
            typography::error_caption(k, error.to_owned())
                .key(format!("{}-error", self.key))
                .wrap()
        });
        let mut panel_kit = k.clone();
        panel_kit.c.bg_base = k.c.surface_base;
        let cancel = self
            .callbacks
            .on_stop
            .clone()
            .filter(|_| !state.responding());
        let id = current.request_id.clone();
        let is_workflow = current.tool.starts_with("workflow_");
        let title = if is_workflow {
            t("mcp.workflowApproval.title")
        } else {
            t("mcp.approval.title")
        };
        let description = if is_workflow {
            t("mcp.workflowApproval.description")
        } else {
            t("mcp.approval.description")
        };
        Dialog::new(format!("{}-approval", self.key), title)
            .description(description)
            .width(672.0)
            .open(true)
            .fit()
            .without_dividers()
            .header_pad((20.0, 20.0))
            .body_pad((20.0, 0.0))
            .body_max_height(380.0)
            .body_keyboard_scroll::<S>(title)
            .footer_height(72.0)
            .child(body)
            .footer(self.footer(k, state, current, seconds))
            .on_escape_only(move |state: &mut S| {
                if let Some(cancel) = &cancel {
                    cancel(state, &id);
                }
            })
            .build(&panel_kit, layer)
    }

    fn detail_rows(&self, k: &rune_kit::Kit, current: &McpApprovalRequest) -> El {
        let mut rows = crate::ui::layout::flexible_stack(format!("{}-details", self.key), 4.0);
        let entries = [
            (t("mcp.approval.tool"), current.tool.clone()),
            (
                t("mcp.approval.connection"),
                current
                    .connection_id
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                t("mcp.approval.database"),
                current.database.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                t("mcp.approval.namespace"),
                current.namespace.clone().unwrap_or_else(|| "—".to_owned()),
            ),
        ];
        for (idx, (label, value)) in entries.into_iter().enumerate() {
            rows = rows.child(
                crate::ui::layout::flexible_row(format!("{}-detail-{idx}", self.key))
                    .items_start()
                    .gap(12.0)
                    .child(
                        k.faint_text(label.to_owned(), typography::SMALL)
                            .key(format!("{}-detail-label-{idx}", self.key))
                            .w(128.0),
                    )
                    .child(
                        k.base_text(value, k.ty.mono.lh(16.0))
                            .key(format!("{}-detail-value-{idx}", self.key))
                            .wrap(),
                    ),
            );
        }
        rows
    }

    fn sql_block(&self, k: &rune_kit::Kit, sql: &str) -> El {
        self.preview_block(k, "sql", t("mcp.approval.sql"), sql.to_owned(), 256.0)
    }

    fn arguments_block(&self, k: &rune_kit::Kit, current: &McpApprovalRequest) -> El {
        let rendered =
            serde_json::to_string_pretty(&current.arguments).unwrap_or_else(|_| "null".to_owned());
        self.preview_block(k, "arguments", t("mcp.approval.arguments"), rendered, 224.0)
    }

    fn preview_block(
        &self,
        k: &rune_kit::Kit,
        field: &str,
        label: &'static str,
        content: String,
        max_height: f32,
    ) -> El {
        let key = format!("{}-{field}", self.key);
        let viewport_key = format!("{key}-scroll");
        let viewport = crate::ui::layout::flexible_column(viewport_key.clone())
            .max_h(max_height)
            .padding(12.0)
            .framed(k, 8.0, k.c.surface_raised)
            .scroll(ScrollSpec::default())
            .child(
                text(content)
                    .key(format!("{key}-text"))
                    .font(k.ty.mono.lh(16.0))
                    .color(if field == "sql" {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .fit_width()
                    .wrap(),
            );
        crate::ui::layout::flexible_stack(key.clone(), 4.0)
            .child(
                k.faint_text(label, typography::SMALL)
                    .key(format!("{key}-label")),
            )
            .child(keyboard_scroll::<S>(viewport, viewport_key, label))
    }

    fn footer(
        &self,
        k: &rune_kit::Kit,
        state: &McpApprovalHostState,
        current: &McpApprovalRequest,
        seconds: u64,
    ) -> El {
        let countdown = if seconds > 0 {
            t("mcp.approval.remaining").replacen("{seconds}", &seconds.to_string(), 1)
        } else {
            t("mcp.approval.expired").to_owned()
        };
        let countdown_color = if seconds <= 30 {
            k.c.warning.fg
        } else {
            k.c.text_faint
        };
        let left = styled_text(countdown, typography::SMALL, countdown_color)
            .key(format!("{}-countdown", self.key))
            .wrap();

        let mut buttons = crate::ui::layout::control_group(format!("{}-actions", self.key), 8.0);
        let mut primary_kit = k.clone();
        primary_kit.c.bg_icon_button_contrast = k.c.bg_accent;
        for (action, label, nested_key, variant, button_kit, disabled) in [
            (
                &self.callbacks.on_stop,
                "mcp.approval.stop",
                "stop",
                ButtonVariant::Outline,
                k,
                state.responding(),
            ),
            (
                &self.callbacks.on_deny,
                "mcp.approval.deny",
                "deny",
                ButtonVariant::Outline,
                k,
                state.responding(),
            ),
            (
                &self.callbacks.on_allow_once,
                "mcp.approval.allowOnce",
                "allow-once",
                ButtonVariant::Submit,
                &primary_kit,
                state.responding() || seconds == 0,
            ),
        ] {
            if let Some(action) = action {
                let id = current.request_id.clone();
                let key = format!("{}-{nested_key}", self.key);
                let label = t(label);
                let button = button::regular(label, variant)
                    .label_with(move |_, ink| styled_text(label, TextStyle::new(13.0, 600.0), ink))
                    .disabled(disabled)
                    .build(button_kit)
                    .h(36.0)
                    .px(18.0)
                    .key(key.clone());
                let button = if disabled {
                    button
                } else {
                    let action = Rc::clone(action);
                    let on_press = Rc::clone(&action);
                    let press_id = id.clone();
                    focused_enter(
                        button.on_press(move |state: &mut S| on_press(state, &press_id)),
                        key,
                        move |state: &mut S, _| action(state, &id),
                    )
                };
                buttons = buttons.child(if nested_key == "deny" && !disabled {
                    button.autofocus()
                } else {
                    button
                });
            }
        }

        crate::ui::layout::flexible_row(format!("{}-footer", self.key))
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(left)
            .child(buttons)
    }

    fn audit_toast(&self, k: &rune_kit::Kit, audit_error: &str) -> El {
        let title = t("mcp.approval.auditFailed");
        let message = if title == audit_error {
            title.to_owned()
        } else {
            format!("{title}: {audit_error}")
        };
        let mut toast = row()
            .key(format!("{}-audit-toast", self.key))
            .min_w(0.0)
            .max_w(448.0)
            .items_start()
            .justify_between()
            .gap(8.0)
            .border(1.0, k.c.danger.border)
            .radius(k.radius.sm)
            .fill(k.c.surface_base)
            .px(8.0)
            .py(6.0)
            .child(
                typography::error_caption(k, message)
                    .key(format!("{}-audit-toast-text", self.key))
                    .wrap(),
            );
        if let Some(on_dismiss) = self.callbacks.on_dismiss_audit.clone() {
            let key = format!("{}-audit-toast-dismiss", self.key);
            let on_press = Rc::clone(&on_dismiss);
            let dismiss = button::small(t("common.close"), ButtonVariant::Ghost)
                .build_keyed(k, key.clone())
                .on_press(move |state: &mut S| on_press(state));
            toast = toast.child(focused_enter(dismiss, key, move |state: &mut S, _| {
                on_dismiss(state)
            }));
        }
        toast
    }
}
