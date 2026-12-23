//! T169: `components/McpApprovalHost.tsx` port — the global host for MCP
//! per-call approvals. The backend pauses a non-read-only / high-risk
//! call and emits `mcp:approval-requested`; the host dialog shows the
//! exact redacted SQL / arguments, `Allow once` resumes the call, and
//! Deny / Stop / the five-minute timeout resolve it without executing
//! the tool. An `mcp:audit-error` event shows a dismissible error toast.
//!
//! | React source | Rune item |
//! |---|---|
//! | `McpApprovalRequest` (`types`, the backend `mcp/domain/approval.rs` wire shape) | [`McpApprovalRequest`] — the ui-side contract mirror, `camelCase` serde exactly as the backend's |
//! | `McpApprovalDecision` (`types`) | [`McpApprovalDecision`] — `snake_case` serde, the four vocabulary values |
//! | the component's `useState` queue / responding / error / auditError / `timedOutRef` | [`McpApprovalHostState`] — caller-owned, one slot in the app state |
//! | `listenCrossWindow('mcp:approval-requested' / 'mcp:audit-error')` | not this port's job: the host process feeds the state (`push_request` / `set_audit_error`) — the same seam every other port leaves to the host wiring |
//! | `aiCommands.mcpRespondApproval` / `mcpCancelApproval` | the `on_allow_once` / `on_deny` / `on_stop` callbacks — the host wiring routes them to the backend port |
//! | `window.setInterval(tick, 1000)` | nothing to port: the caller re-renders every frame and passes `now_ms`; [`McpApprovalHostState::expire_check`] is the tick's decision half (dedup + first-timeout) |
//! | the modal (`fixed inset-0 z-[10000]`) | `ui/dialog.rs`'s `Dialog` base — the fixed scrim / overlay placement is the dialog base's, mounted through `layer` |
//! | the audit toast (`fixed bottom-4 right-4 z-[10001]`) | returned in the build's tree (React's fixed placement is the window layer's job in Rune; the caller mounts it, the same documented seam as `ChatBubble`'s fullscreen tree) |
//!
//! # State ownership
//!
//! The host owns no state: the caller owns one [`McpApprovalHostState`]
//! (in `AppState` through the native approval port; in the probe state in
//! tests), passes `&state` and the frame's `now_ms` each frame, and
//! drives the mutations through the state's methods, mirroring React's
//! handlers exactly.
//!
//! # Deliberate boundaries
//!
//! * **`Date.parse` non-finite expiry is an immediate zero.** React
//!   computes `Number.isFinite(expiresAt) ? expiresAt - Date.now() : 0`;
//!   the port mirrors that (an unparseable `expiresAt` is already
//!   expired), with chrono's RFC 3339 parser where the browser has
//!   `Date.parse`.
//! * **`remaining` rounds up to the next second.** React's
//!   `Math.ceil(remainingMs / 1000)`; the port does the same, so the
//!   label flips from "{n} 秒后过期" to "已过期" at the same moment.
//! * **`seconds <= 0` disables Allow (and shows the expired label), but
//!   Deny / Stop stay enabled** while `!responding` — React disables
//!   Allow only.
//! * **The timeout decision is the caller's.** React's interval calls
//!   `publishDecision(requestId, 'timeout')`; here
//!   [`McpApprovalHostState::expire_check`] returns the request id once
//!   (the `timedOutRef` dedup), and the caller routes it through the
//!   same respond callback it wired for the buttons.
//! * **The error string prefers the cause's message.** React keeps
//!   `cause.message` when present and otherwise
//!   `mcp.approval.respondFailed`; `fail_response` takes the optional
//!   message and falls back the same way.
//! * **The toast's `×` button is an icon-only kit button** whose a11y
//!   label is `common.close`, as React's `aria-label` does.

use std::rc::Rc;

use chrono::DateTime;
pub use datazen_ui_api::McpApprovalDecision;
use rune::{col, row, text, El, ScrollSpec, TextStyle};
use rune_kit::{Button, ButtonVariant, ControlSize};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n::t;
use crate::ui::dialog::{focused_enter, keyboard_scroll, Dialog};
use crate::ui::kit::kit;

/// React `McpApprovalRequest` (`types`) — the wire shape the backend's
/// `mcp/domain/approval.rs` sends: `camelCase`, `arguments` as raw JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApprovalRequest {
    pub request_id: String,
    pub tool: String,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub namespace: Option<String>,
    /// Exact SQL after credential redaction, never an audit copy.
    pub sql: Option<String>,
    /// Exact JSON arguments after credential redaction.
    pub arguments: Value,
    pub created_at: String,
    pub expires_at: String,
    pub timeout_ms: u64,
}

impl McpApprovalRequest {
    /// A minimal request for tests and host wiring seeds.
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

    /// `expires_at` as epoch milliseconds, `None` when the stamp is not a
    /// valid RFC 3339 instant (React's `Date.parse` returning `NaN`).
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

/// The mutable state behind [`McpApprovalHost`]: the waiting queue, the
/// in-flight response, the last respond error, the audit toast text and
/// the timed-out request ids. The caller owns one and drives it through
/// the methods below, mirroring the React handlers.
#[derive(Clone, Debug, Default)]
pub struct McpApprovalHostState {
    queue: Vec<McpApprovalRequest>,
    responding: bool,
    error: Option<String>,
    audit_error: Option<String>,
    timed_out: Vec<String>,
}

impl McpApprovalHostState {
    /// React `queue[0]` — the request the dialog shows.
    pub fn current(&self) -> Option<&McpApprovalRequest> {
        self.queue.first()
    }

    /// How many requests are waiting (the queue guard's observable).
    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    /// The `mcp:approval-requested` listener's push: an empty tool or a
    /// known `requestId` is dropped, exactly as the React guard does.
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

    /// The `mcp:audit-error` listener's setter: the raw string, or the
    /// generic `mcp.approval.auditFailed` when the payload is not one.
    pub fn set_audit_error(&mut self, message: Option<String>) {
        self.audit_error =
            Some(message.unwrap_or_else(|| t("mcp.approval.auditFailed").to_owned()));
    }

    /// The toast's `×`: the audit error clears.
    pub fn clear_audit_error(&mut self) {
        self.audit_error = None;
    }

    /// The audit toast's text, if any.
    pub fn audit_error(&self) -> Option<&str> {
        self.audit_error.as_deref()
    }

    /// `publishDecision` / `handleStop`'s start: responding begins and the
    /// previous error clears (`setResponding(true)` + `setError(null)`).
    pub fn begin_responding(&mut self) {
        self.responding = true;
        self.error = None;
    }

    /// The catch arm: the cause's message when present, otherwise
    /// `mcp.approval.respondFailed`; the responding flag ends.
    pub fn fail_response(&mut self, message: Option<String>) {
        self.error = Some(message.unwrap_or_else(|| t("mcp.approval.respondFailed").to_owned()));
        self.responding = false;
    }

    /// The success arm: the request leaves the queue and the responding
    /// flag ends (`finally`).
    pub fn finish_response(&mut self, request_id: &str) {
        self.retire_request(request_id);
        self.responding = false;
    }

    /// A host retirement of the current request also clears its pending UI operation.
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

    /// The last respond error, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether a respond is in flight (the buttons disable).
    pub fn responding(&self) -> bool {
        self.responding
    }

    /// React's `seconds`: `ceil(remainingMs / 1000)`; no current request
    /// or an unparseable / past expiry is 0 (already expired).
    pub fn seconds_left(&self, now_ms: i64) -> u64 {
        let Some(current) = self.queue.first() else {
            return 0;
        };
        let remaining = current
            .expires_at_ms()
            .map(|expires_at| expires_at.saturating_sub(now_ms))
            .unwrap_or(0);
        // React's Math.max(0, next) then ceil: a negative remaining is 0,
        // a positive one rounds up to the next whole second.
        if remaining <= 0 {
            0
        } else {
            (remaining as u64).div_ceil(1000)
        }
    }

    /// React's `tick` timeout half: the current request's id when its
    /// expiry has passed and it has not been timed out before (the
    /// `timedOutRef` dedup). The caller routes the returned id through
    /// its respond callback with [`McpApprovalDecision::Timeout`].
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

    /// Forgets a request's timed-out mark (the queue keeping it out is
    /// what matters; this exists so a re-push after a full round can
    /// time out again the way a fresh React mount would).
    pub fn forget_timed_out(&mut self, request_id: &str) {
        self.timed_out.retain(|id| id != request_id);
    }
}

/// `McpApprovalHost` — the dialog for the queued request plus the audit
/// error toast. The host process feeds the state and the wiring routes
/// the decisions; this builder only renders.
pub struct McpApprovalHost<S: 'static> {
    on_allow_once: Option<Rc<dyn Fn(&mut S, &str)>>,
    on_deny: Option<Rc<dyn Fn(&mut S, &str)>>,
    on_stop: Option<Rc<dyn Fn(&mut S, &str)>>,
    on_dismiss_audit: Option<Rc<dyn Fn(&mut S)>>,
    key: String,
}

impl<S: 'static> Default for McpApprovalHost<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: 'static> McpApprovalHost<S> {
    pub fn new() -> Self {
        Self {
            on_allow_once: None,
            on_deny: None,
            on_stop: None,
            on_dismiss_audit: None,
            key: "mcp-approval-host".to_string(),
        }
    }

    /// React `publishDecision(current.requestId, 'allow_once')`.
    pub fn on_allow_once(mut self, f: impl Fn(&mut S, &str) + 'static) -> Self {
        self.on_allow_once = Some(Rc::new(f));
        self
    }

    /// React `publishDecision(current.requestId, 'deny')`.
    pub fn on_deny(mut self, f: impl Fn(&mut S, &str) + 'static) -> Self {
        self.on_deny = Some(Rc::new(f));
        self
    }

    /// React `handleStop` — `mcpCancelApproval(current.requestId)`.
    pub fn on_stop(mut self, f: impl Fn(&mut S, &str) + 'static) -> Self {
        self.on_stop = Some(Rc::new(f));
        self
    }

    /// The audit toast's `×` press (`setAuditError(null)`).
    pub fn on_dismiss_audit(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_dismiss_audit = Some(Rc::new(f));
        self
    }

    /// Override the root key prefix.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    /// Builds the host: the request dialog plus the audit toast, or an
    /// empty root when neither is showing (React's `return null` — an
    /// empty column, no children). `now_ms` is the frame's epoch
    /// milliseconds; the caller re-renders each frame, which is the
    /// port of React's `setInterval(tick, 1000)` recompute. The dialog
    /// itself mounts through `layer` (the modal base's channel).
    pub fn build(
        self,
        state: &McpApprovalHostState,
        now_ms: i64,
        dark: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let k = kit(dark);
        let mut root = col().key(self.key.clone()).min_w(0.0).w_full();
        if let Some(current) = state.current() {
            self.request_dialog(&k, state, current, now_ms, layer);
        }
        if let Some(audit_error) = state.audit_error() {
            root = root.child(self.audit_toast(&k, audit_error));
        }
        root
    }

    /// The request dialog: title, description, the `dl` detail rows, the
    /// redacted SQL, the JSON arguments, the respond error, and the
    /// footer (countdown + Stop / Deny / Allow once).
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
        if let Some(error) = state.error() {
            body = body.child(
                text(error.to_owned())
                    .key(format!("{}-error", self.key))
                    .font(k.ty.text_xsmall)
                    .color(k.c.danger.fg)
                    .wrap(),
            );
        }
        let mut panel_kit = k.clone();
        panel_kit.c.bg_base = k.c.surface_base;
        let cancel = self.on_stop.clone().filter(|_| !state.responding());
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

    /// React's `dl` grid: four `8rem / 1fr` rows of muted label plus mono
    /// value, `—` for the `null` options.
    fn detail_rows(&self, k: &rune_kit::Kit, current: &McpApprovalRequest) -> El {
        let mut rows = col()
            .key(format!("{}-details", self.key))
            .min_w(0.0)
            .w_full()
            .gap(4.0);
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
                row()
                    .key(format!("{}-detail-{idx}", self.key))
                    .min_w(0.0)
                    .w_full()
                    .items_start()
                    .gap(12.0)
                    .child(
                        text(label.to_owned())
                            .key(format!("{}-detail-label-{idx}", self.key))
                            .w(128.0)
                            .font(TextStyle::new(12.0, 400.0).lh(16.0))
                            .color(k.c.text_faint),
                    )
                    .child(
                        text(value)
                            .key(format!("{}-detail-value-{idx}", self.key))
                            .font(k.ty.mono.lh(16.0))
                            .color(k.c.text_base)
                            .wrap(),
                    ),
            );
        }
        rows
    }

    /// The SQL block: the muted label plus the `max-h-64` mono pre.
    fn sql_block(&self, k: &rune_kit::Kit, sql: &str) -> El {
        self.preview_block(k, "sql", t("mcp.approval.sql"), sql.to_owned(), 256.0)
    }

    /// The arguments block: `JSON.stringify(arguments, null, 2)` in a
    /// `max-h-56` mono pre (React renders it even when null: "null").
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
        let viewport = col()
            .key(viewport_key.clone())
            .min_w(0.0)
            .w_full()
            .max_h(max_height)
            .padding(12.0)
            .radius(8.0)
            .fill(k.c.surface_raised)
            .border(1.0, k.c.border_base)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                text(content)
                    .key(format!("{key}-text"))
                    .font(k.ty.mono.lh(16.0))
                    .color(if field == "sql" {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .w_full()
                    .min_w(0.0)
                    .wrap(),
            );
        col()
            .key(key.clone())
            .min_w(0.0)
            .w_full()
            .gap(4.0)
            .child(
                text(label)
                    .key(format!("{key}-label"))
                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                    .color(k.c.text_faint),
            )
            .child(keyboard_scroll::<S>(viewport, viewport_key, label))
    }

    /// The footer: the countdown (amber within the last 30 seconds) on
    /// the left, Stop / Deny / Allow once on the right. Allow disables
    /// while responding or expired; Stop and Deny only while responding.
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
        let left = text(countdown)
            .key(format!("{}-countdown", self.key))
            .font(TextStyle::new(12.0, 400.0).lh(16.0))
            .color(countdown_color)
            .wrap();

        let mut buttons = row()
            .key(format!("{}-actions", self.key))
            .items_center()
            .gap(8.0);
        let mut primary_kit = k.clone();
        primary_kit.c.bg_icon_button_contrast = k.c.bg_accent;
        for (action, label, nested_key, variant, button_kit, disabled) in [
            (
                &self.on_stop,
                "mcp.approval.stop",
                "stop",
                ButtonVariant::Outline,
                k,
                state.responding(),
            ),
            (
                &self.on_deny,
                "mcp.approval.deny",
                "deny",
                ButtonVariant::Outline,
                k,
                state.responding(),
            ),
            (
                &self.on_allow_once,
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
                let button = Button::new(label)
                    .variant(variant)
                    .label_with(move |_, ink| {
                        text(label).font(TextStyle::new(13.0, 600.0)).color(ink)
                    })
                    .disabled(disabled)
                    .build(button_kit)
                    .h(36.0)
                    .px(18.0)
                    .radius(9.0)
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

        row()
            .key(format!("{}-footer", self.key))
            .min_w(0.0)
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(left)
            .child(buttons)
    }

    /// The audit toast: an alert with the `auditFailed` label, the raw
    /// error text and the `×` dismiss (React's fixed bottom-right
    /// placement is the window layer's mount, see the module docs).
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
                text(message)
                    .key(format!("{}-audit-toast-text", self.key))
                    .font(k.ty.text_xsmall)
                    .color(k.c.danger.fg)
                    .wrap(),
            );
        if let Some(on_dismiss) = self.on_dismiss_audit.clone() {
            let key = format!("{}-audit-toast-dismiss", self.key);
            let on_press = Rc::clone(&on_dismiss);
            let dismiss = Button::new(t("common.close"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .build(k)
                .key(key.clone())
                .on_press(move |state: &mut S| on_press(state));
            toast = toast.child(focused_enter(dismiss, key, move |state: &mut S, _| {
                on_dismiss(state)
            }));
        }
        toast
    }
}
