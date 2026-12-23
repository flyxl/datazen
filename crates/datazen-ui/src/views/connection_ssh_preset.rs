//! Native connection form wiring for the shared SSH fields and preset dialog.
use crate::components::connection::{
    http_proxy_tunnel_fields::{HttpProxyTunnelFields, HttpProxyValue},
    save_tunnel_dialog::{SaveTunnelAction, SaveTunnelDialog, SaveTunnelVm},
    ssh_definition::Leg,
    ssh_tunnel_fields::{SshAction, SshFieldsState, SshTunnelFields},
    websocket_tunnel_fields::{WebSocketTunnelFields, WebSocketValue, WsMode},
};
use crate::ui::select::Select;
use crate::{i18n::t, state_def::AppState, ui::kit::kit};
use datazen_ui_api::{
    types::SavedTunnelSummary, HttpProxyScheme, HttpProxyTunnelConfig, NativeInlineTunnel,
    NativeSshEdit, NativeTunnelPassword, WebSocketMode, WebSocketTunnelConfig,
};
use rune::{col, text, El, FileDialogOptions, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant};

const SAVE_AS: &str = "connection-tunnel-save-as";
const UNBIND: &str = "connection-tunnel-unbind";

#[derive(Default)]
pub(crate) struct Editor {
    kind: InlineKind,
    kind_open: bool,
    proxy: HttpProxyValue,
    relay: WebSocketValue,
    fields: SshFieldsState,
    dialog: SaveTunnelVm,
    selected: Option<SavedTunnelSummary>,
    presets: Vec<SavedTunnelSummary>,
    presets_open: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum InlineKind {
    None,
    #[default]
    Ssh,
    HttpProxy,
    WebSocket,
}

impl InlineKind {
    const VALUES: [&str; 4] = ["none", "ssh", "httpProxy", "websocket"];

    fn from_value(value: &str) -> Self {
        match value {
            "ssh" => Self::Ssh,
            "httpProxy" => Self::HttpProxy,
            "websocket" => Self::WebSocket,
            _ => Self::None,
        }
    }
}

impl Editor {
    pub(crate) fn load_presets(&mut self, rows: Vec<SavedTunnelSummary>) {
        self.presets = rows;
    }

    pub(crate) fn reset_draft(&mut self) {
        self.kind = Default::default();
        self.kind_open = false;
        self.fields = Default::default();
        self.proxy = Default::default();
        self.relay = Default::default();
        self.selected = None;
        self.dialog.close();
        self.presets_open = false;
    }

    pub(crate) fn selected_id(&self) -> Option<&str> {
        self.selected.as_ref().map(|summary| summary.id.as_str())
    }

    pub(crate) fn needs_preset(&self) -> bool {
        self.selected.is_none()
            && match self.kind {
                InlineKind::None => false,
                InlineKind::Ssh => self.fields.enabled,
                InlineKind::HttpProxy | InlineKind::WebSocket => true,
            }
    }

    pub(crate) fn inline_draft(&self, name: String) -> Option<NativeInlineTunnel> {
        if !self.needs_preset() {
            return None;
        }
        match self.kind {
            InlineKind::None => None,
            InlineKind::Ssh => self.edit(name).map(NativeInlineTunnel::Ssh),
            InlineKind::HttpProxy => {
                let host = self.proxy.host.text.trim();
                let port = self.proxy.port.text.trim().parse().ok()?;
                let timeout = self.proxy.timeout.text.trim().parse().ok()?;
                if host.is_empty() || port == 0 || timeout == 0 {
                    return None;
                }
                Some(NativeInlineTunnel::HttpProxy(HttpProxyTunnelConfig {
                    enabled: true,
                    host: host.into(),
                    port,
                    scheme: if self.proxy.scheme.value() == "https" {
                        HttpProxyScheme::Https
                    } else {
                        HttpProxyScheme::Http
                    },
                    username: nonempty(self.proxy.username.text.trim()),
                    password: nonempty(&self.proxy.password.text),
                    headers: None,
                    connect_timeout_secs: Some(timeout),
                }))
            }
            InlineKind::WebSocket => {
                let url = self.relay.url.text.trim();
                let timeout = self.relay.timeout.text.trim().parse().ok()?;
                if url.is_empty() || timeout == 0 {
                    return None;
                }
                Some(NativeInlineTunnel::WebSocket(WebSocketTunnelConfig {
                    enabled: true,
                    url: url.into(),
                    auth_token: nonempty(&self.relay.auth_token.text),
                    headers: None,
                    connect_timeout_secs: Some(timeout),
                    ping_interval_secs: None,
                    mode: Some(if self.relay.mode == WsMode::RawBinary {
                        WebSocketMode::RawBinary
                    } else {
                        WebSocketMode::DatazenV1
                    }),
                }))
            }
        }
    }

    fn edit(&self, name: String) -> Option<NativeSshEdit> {
        let target = Leg::target(&self.fields).edit(None, true)?;
        let jump = if self.fields.jump_enabled {
            Some(Leg::jump(&self.fields).edit(None, true)?)
        } else {
            None
        };
        Some(NativeSshEdit { name, target, jump })
    }
}

fn nonempty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

fn credential(value: Option<String>) -> NativeTunnelPassword {
    value.map_or(NativeTunnelPassword::Keep, NativeTunnelPassword::Replace)
}

pub(crate) fn supported_engine(state: &AppState, engine: &str) -> bool {
    state.desktop.supports_native_ssh_connection(engine)
}

fn apply(state: &mut AppState, action: SshAction) {
    state.invalidate_connection_probe();
    let editor = &mut state.connection_ssh_preset;
    match action {
        SshAction::SetEnabled(enabled) => editor.fields.enabled = enabled,
        SshAction::SetAuth(auth) => editor.fields.auth_method = auth,
        SshAction::SetJumpEnabled(enabled) => editor.fields.jump_enabled = enabled,
        SshAction::SetJumpAuth(auth) => editor.fields.jump_auth_method = auth,
        SshAction::PickPath(_) => {}
    }
}

fn pick(state: &mut AppState, jump: bool, tx: &mut Tx) {
    let epoch = state.connection_dialog_epoch;
    tx.open_file(
        FileDialogOptions {
            title: t("newConn.privateKey").into(),
            ..Default::default()
        },
        move |state: &mut AppState, selection, _| {
            if !state.connection_dialog_open
                || state.connection_dialog_epoch != epoch
                || !state.connection_ssh_preset.needs_preset()
            {
                return;
            }
            let Some(path) = selection.ok().and_then(|files| files.into_iter().next()) else {
                return;
            };
            let Some(path) = path.to_str() else {
                return;
            };
            let fields = &mut state.connection_ssh_preset.fields;
            if jump {
                fields.jump_key_path.replace_text(path);
            } else {
                fields.key_path.replace_text(path);
            }
        },
    );
}

fn act(state: &mut AppState, action: SaveTunnelAction, tx: &mut Tx) {
    if !state.connection_dialog_open || !state.connection_ssh_preset.dialog.open {
        return;
    }
    let editor = &mut state.connection_ssh_preset;
    match action {
        SaveTunnelAction::Close => {
            editor.dialog.close();
            tx.focus(SAVE_AS, tx.by_keys() || tx.focus_visible());
        }
        SaveTunnelAction::Submit(name) => {
            if name.is_empty() || name != editor.dialog.trimmed() || editor.dialog.pending() {
                return;
            }
            let Some(draft) = editor.inline_draft(name.clone()) else {
                return;
            };
            let saved = match draft {
                NativeInlineTunnel::Ssh(edit) => {
                    state.desktop.save_native_ssh_definition(None, edit)
                }
                NativeInlineTunnel::HttpProxy(mut proxy) => {
                    let password = credential(proxy.password.take());
                    state
                        .desktop
                        .save_native_http_proxy_definition(None, &name, proxy, password)
                }
                NativeInlineTunnel::WebSocket(mut relay) => {
                    let token = credential(relay.auth_token.take());
                    state
                        .desktop
                        .save_native_websocket_definition(None, &name, relay, token)
                }
            };
            match saved {
                Ok(summary) => {
                    editor.presets.push(summary.clone());
                    editor.selected = Some(summary);
                    editor.dialog.close();
                    state.invalidate_connection_probe();
                    tx.focus(UNBIND, tx.by_keys() || tx.focus_visible());
                }
                Err(_) => editor.dialog.error = t("newConn.tunnelSaveFailed").into(),
            }
        }
    }
}

pub(super) fn view(state: &AppState, dark: bool, overlays: &mut Vec<El>) -> Option<El> {
    if !supported_engine(state, state.connection_engine.text.trim()) {
        return None;
    }
    let editor = &state.connection_ssh_preset;
    let mut body = col().key("connection-section-ssh").w_full().gap(10.0);
    if let Some(summary) = &editor.selected {
        return Some(
            body.child(text(format!(
                "{} · {}",
                t("newConn.savedTunnel"),
                summary.name
            )))
            .child(
                Button::new(t("newConn.tunnelUnbind"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(|state: &mut AppState| {
                        state.connection_ssh_preset.selected = None;
                        state.invalidate_connection_probe();
                    })
                    .build(kit(dark))
                    .key(UNBIND),
            ),
        );
    }
    if !editor.presets.is_empty() {
        let mut used = std::collections::BTreeSet::new();
        let labels: Vec<_> = editor
            .presets
            .iter()
            .map(|preset| {
                let mut label = preset.name.clone();
                let mut suffix = 2;
                while !used.insert(label.clone()) {
                    label = format!("{} ({suffix})", preset.name);
                    suffix += 1;
                }
                label
            })
            .collect();
        let ids: Vec<_> = editor
            .presets
            .iter()
            .map(|preset| preset.id.as_str())
            .collect();
        body = body.child(
            Select::new("connection-tunnel-preset", &labels)
                .values(&ids)
                .label(t("newConn.savedTunnel"))
                .placeholder(t("newConn.savedTunnel"))
                .open(editor.presets_open)
                .on_toggle(|state: &mut AppState| {
                    let editor = &mut state.connection_ssh_preset;
                    editor.presets_open = !editor.presets_open;
                })
                .on_close(|state: &mut AppState| state.connection_ssh_preset.presets_open = false)
                .on_choose(|state: &mut AppState, id, _| {
                    let editor = &mut state.connection_ssh_preset;
                    editor.selected = editor
                        .presets
                        .iter()
                        .find(|preset| preset.id == id)
                        .cloned();
                    editor.presets_open = false;
                    state.invalidate_connection_probe();
                })
                .build(kit(dark), overlays),
        );
    }
    body = body.child(inline_fields(editor, dark, overlays));
    if editor.needs_preset() {
        body = body.child(
            Button::new(t("newConn.tunnelSaveAs"))
                .variant(ButtonVariant::Neutral)
                .disabled(editor.inline_draft(String::new()).is_none())
                .on_press_tx(|state: &mut AppState, tx| {
                    state.connection_ssh_preset.dialog.open();
                    tx.focus("save-tunnel-name", tx.by_keys() || tx.focus_visible());
                })
                .build(kit(dark))
                .key(SAVE_AS),
        );
    }
    if editor.dialog.open {
        SaveTunnelDialog::<AppState>::new(&editor.dialog)
            .on_vm(|state| &mut state.connection_ssh_preset.dialog)
            .on_action(act)
            .build(dark, overlays);
    }
    Some(body)
}

fn tunnel_field(
    access: impl for<'a> Fn(&'a mut Editor) -> &'a mut TextEdit + 'static,
) -> impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static {
    move |state| {
        state.invalidate_connection_probe();
        access(&mut state.connection_ssh_preset)
    }
}

fn inline_fields(editor: &Editor, dark: bool, overlays: &mut Vec<El>) -> El {
    let labels = [
        t("newConn.tunnelNone"),
        t("newConn.tunnelSsh"),
        t("newConn.tunnelHttpProxy"),
        t("newConn.tunnelWebSocket"),
    ];
    let kind = Select::new("connection-inline-tunnel-kind", &labels)
        .values(&InlineKind::VALUES)
        .current(Some(labels[editor.kind as usize]))
        .label(t("newConn.tunnelKind"))
        .open(editor.kind_open)
        .on_toggle(|s: &mut AppState| {
            s.connection_ssh_preset.kind_open = !s.connection_ssh_preset.kind_open
        })
        .on_close(|s: &mut AppState| s.connection_ssh_preset.kind_open = false)
        .on_choose(|s: &mut AppState, value, _| {
            s.connection_ssh_preset.kind = InlineKind::from_value(value);
            s.connection_ssh_preset.kind_open = false;
            s.invalidate_connection_probe();
        })
        .build(kit(dark), overlays);
    // Match React's padded tunnel panel inside the scroll viewport, including its right gutter.
    let body = col().w_full().gap(10.0).pl(18.0).pr(27.0).child(kind);
    match editor.kind {
        InlineKind::None => body,
        InlineKind::Ssh => body.child(
            SshTunnelFields::<AppState>::new(&editor.fields, true)
                .on_vm(|s| {
                    s.invalidate_connection_probe();
                    &mut s.connection_ssh_preset.fields
                })
                .on_action(apply)
                .on_pick_path(pick)
                .build(dark),
        ),
        InlineKind::HttpProxy => body.child(
            HttpProxyTunnelFields::new(
                &editor.proxy,
                tunnel_field(|editor| &mut editor.proxy.host),
                tunnel_field(|editor| &mut editor.proxy.port),
                tunnel_field(|editor| &mut editor.proxy.username),
                tunnel_field(|editor| &mut editor.proxy.password),
                tunnel_field(|editor| &mut editor.proxy.timeout),
            )
            .scheme_open(|s| &mut s.connection_ssh_preset.proxy.scheme_open)
            .on_scheme(|s, scheme| {
                s.connection_ssh_preset.proxy.scheme = scheme;
                s.invalidate_connection_probe();
            })
            .build(dark, overlays),
        ),
        InlineKind::WebSocket => body.child(
            WebSocketTunnelFields::new(
                &editor.relay,
                tunnel_field(|editor| &mut editor.relay.url),
                tunnel_field(|editor| &mut editor.relay.timeout),
                tunnel_field(|editor| &mut editor.relay.auth_token),
            )
            .mode_open(|s| &mut s.connection_ssh_preset.relay.mode_open)
            .on_mode(|s, mode| {
                s.connection_ssh_preset.relay.mode = mode;
                s.invalidate_connection_probe();
            })
            .build(dark, overlays),
        ),
    }
}
