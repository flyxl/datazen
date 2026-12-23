//! Settings wiring for the shared WebSocket relay fields.
use super::*;
use crate::components::connection::websocket_tunnel_fields::{
    WebSocketTunnelFields, WebSocketValue, WsMode,
};
use crate::ui::dialog::focused_enter;
use datazen_ui_api::{NativeWebSocketDefinition, WebSocketMode, WebSocketTunnelConfig};
use rune::Tx;

#[derive(Default)]
pub(super) struct Editor {
    pub(super) open: bool,
    reviewed: Option<NativeWebSocketDefinition>,
    name: TextEdit,
    fields: WebSocketValue,
    clear_token: bool,
    load_failed: bool,
    save_error: Option<NativeTunnelStoreError>,
}

impl Editor {
    fn relay(&self) -> Option<WebSocketTunnelConfig> {
        let url = self.fields.url.text.trim();
        let timeout = self.fields.timeout.text.trim().parse().ok()?;
        if self.load_failed || self.name.text.trim().is_empty() || url.is_empty() || timeout == 0 {
            return None;
        }
        Some(WebSocketTunnelConfig {
            enabled: true,
            url: url.into(),
            auth_token: None,
            headers: None,
            connect_timeout_secs: Some(timeout),
            ping_interval_secs: self
                .reviewed
                .as_ref()
                .and_then(|old| old.relay.ping_interval_secs),
            mode: Some(match self.fields.mode {
                WsMode::DatazenV1 => WebSocketMode::DatazenV1,
                WsMode::RawBinary => WebSocketMode::RawBinary,
            }),
        })
    }
}

pub(super) fn open(state: &mut AppState, id: Option<&str>) {
    if !is_current(state) || state.native_tunnels.modal_open() || !state.native_tunnels.loaded {
        return;
    }
    let Some(epoch) = state.native_tunnels.epoch.checked_add(1) else {
        return;
    };
    let mut editor = Editor {
        open: true,
        ..Editor::default()
    };
    if let Some(id) = id {
        match state.desktop.native_websocket_definition(id) {
            Ok(saved) => {
                editor.name.replace_text(&saved.name);
                editor.fields.url.replace_text(&saved.relay.url);
                editor
                    .fields
                    .timeout
                    .replace_text(saved.relay.connect_timeout_secs.unwrap_or(30).to_string());
                if saved.relay.mode == Some(WebSocketMode::RawBinary) {
                    editor.fields.mode = WsMode::RawBinary;
                }
                editor.reviewed = Some(saved);
            }
            Err(_) => editor.load_failed = true,
        }
    }
    state.native_tunnels.epoch = epoch;
    state.native_tunnels.websocket = editor;
}

fn owns(state: &AppState, epoch: u64) -> bool {
    is_current(state) && state.native_tunnels.epoch == epoch && state.native_tunnels.websocket.open
}

fn close(state: &mut AppState, epoch: u64) {
    if owns(state, epoch) {
        state.retire_native_tunnel_editor();
    }
}

fn save(state: &mut AppState, epoch: u64, tx: &mut Tx) {
    if !owns(state, epoch) {
        return;
    }
    let editor = &state.native_tunnels.websocket;
    let Some(relay) = editor.relay() else {
        return;
    };
    let token = if editor.clear_token {
        NativeTunnelPassword::Clear
    } else if editor.fields.auth_token.text.is_empty() {
        NativeTunnelPassword::Keep
    } else {
        NativeTunnelPassword::Replace(editor.fields.auth_token.text.clone())
    };
    match state.desktop.save_native_websocket_definition(
        editor.reviewed.as_ref(),
        &editor.name.text,
        relay,
        token,
    ) {
        Ok(saved) => {
            close(state, epoch);
            state.refresh_native_tunnels();
            tx.focus(
                format!("tunnel-websocket-edit-{}", saved.id),
                tx.focus_visible(),
            );
        }
        Err(error) => state.native_tunnels.websocket.save_error = Some(error),
    }
}

pub(super) fn dialog(state: &AppState, dark: bool, k: &Kit, layer: &mut Vec<El>) {
    let editor = &state.native_tunnels.websocket;
    if !editor.open {
        return;
    }
    let epoch = state.native_tunnels.epoch;
    let mut overlays = Vec::new();
    let mut body = col().w_full().gap(12.0);
    if !editor.load_failed {
        let label = t("settings.tunnels.editor.name");
        let fields = WebSocketTunnelFields::new(
            &editor.fields,
            |s: &mut AppState| &mut s.native_tunnels.websocket.fields.url,
            |s: &mut AppState| &mut s.native_tunnels.websocket.fields.timeout,
            |s: &mut AppState| &mut s.native_tunnels.websocket.fields.auth_token,
        )
        .mode_open(|s: &mut AppState| &mut s.native_tunnels.websocket.fields.mode_open)
        .on_mode(|s: &mut AppState, mode| s.native_tunnels.websocket.fields.mode = mode)
        .build(dark, &mut overlays);
        body = body
            .child(
                Label::new("tunnel-websocket-name-label", label)
                    .required(true)
                    .build(dark),
            )
            .child(
                TextField::new("tunnel-websocket-name", &editor.name)
                    .label(label)
                    .on_edit(|s: &mut AppState| &mut s.native_tunnels.websocket.name)
                    .build(dark),
            )
            .child(fields);
        if editor
            .reviewed
            .as_ref()
            .is_some_and(|old| old.token_configured)
        {
            let key = if editor.clear_token {
                "settings.nativeTunnels.keepToken"
            } else {
                "settings.nativeTunnels.clearToken"
            };
            body = body.child(
                Button::new(t(key))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut AppState| {
                        if owns(s, epoch) {
                            s.native_tunnels.websocket.clear_token =
                                !s.native_tunnels.websocket.clear_token;
                        }
                    })
                    .build(k)
                    .key("tunnel-websocket-clear-token"),
            );
        }
    }
    let error = if editor.load_failed {
        Some("settings.nativeTunnels.loadFailed")
    } else {
        editor.save_error.map(|error| match error {
            NativeTunnelStoreError::Credential => "settings.nativeTunnels.relayEditCredential",
            _ => "settings.tunnels.editor.saveFailed",
        })
    };
    if let Some(error) = error {
        body = body.child(
            text(t(error))
                .color(k.c.danger.fg)
                .wrap()
                .key("tunnel-websocket-error"),
        );
    }
    let cancel = "tunnel-websocket-cancel";
    let submit = "tunnel-websocket-save";
    Dialog::new(
        "tunnel-websocket-dialog",
        t(if editor.reviewed.is_some() || editor.load_failed {
            "settings.tunnels.editor.editTitle"
        } else {
            "settings.nativeTunnels.createWebSocket"
        }),
    )
    .open(true)
    .open_epoch(epoch)
    .width(540.0)
    .fit()
    .body_max_height(460.0)
    .on_close(move |s| close(s, epoch))
    .child(body)
    .footer(
        row()
            .gap(8.0)
            .justify_end()
            .child(focused_enter(
                Button::new(t("common.cancel"))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s| close(s, epoch))
                    .build(k)
                    .key(cancel),
                cancel.into(),
                move |s, _| close(s, epoch),
            ))
            .child(focused_enter(
                Button::new(t("common.save"))
                    .disabled(editor.relay().is_none())
                    .on_press_tx(move |s, tx| save(s, epoch, tx))
                    .build(k)
                    .key(submit),
                submit.into(),
                move |s, tx| save(s, epoch, tx),
            )),
    )
    .build(k, layer);
    layer.extend(overlays);
}
