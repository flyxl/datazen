use super::*;
use datazen_ui_api::{NativeSshAgentDefinition, NativeSshAgentFields};

#[derive(Default)]
pub(super) struct Editor {
    pub(super) open: bool,
    reviewed: Option<NativeSshAgentDefinition>,
    name: TextEdit,
    host: TextEdit,
    port: TextEdit,
    username: TextEdit,
    load_failed: bool,
    save_failed: bool,
}

impl Editor {
    fn fields(&self) -> Option<NativeSshAgentFields> {
        let name = self.name.text.trim();
        let host = self.host.text.trim();
        let username = self.username.text.trim();
        let port: u16 = self.port.text.trim().parse().ok()?;
        if name.is_empty() || host.is_empty() || username.is_empty() || port == 0 {
            return None;
        }
        Some(NativeSshAgentFields {
            name: name.into(),
            host: host.into(),
            port,
            username: username.into(),
        })
    }
}

pub(super) fn open(state: &mut AppState, id: Option<&str>) {
    if !is_current(state)
        || !state.desktop.supports_native_ssh_agent_tunnels()
        || !state.native_tunnels.loaded
        || state.native_tunnels.form.open
        || state.native_tunnels.ssh.open
    {
        return;
    }
    let Some(epoch) = state.native_tunnels.epoch.checked_add(1) else {
        return;
    };
    let mut editor = Editor {
        open: true,
        port: TextEdit::new("22"),
        ..Editor::default()
    };
    if let Some(id) = id {
        match state.desktop.native_ssh_agent_definition(id) {
            Ok(saved) => {
                editor.name = TextEdit::new(&saved.fields.name);
                editor.host = TextEdit::new(&saved.fields.host);
                editor.port = TextEdit::new(saved.fields.port.to_string());
                editor.username = TextEdit::new(&saved.fields.username);
                editor.reviewed = Some(saved);
            }
            Err(_) => editor.load_failed = true,
        }
    }
    state.native_tunnels.epoch = epoch;
    state.native_tunnels.ssh = editor;
}

fn owns(state: &AppState, epoch: u64) -> bool {
    is_current(state) && state.native_tunnels.ssh.open && state.native_tunnels.epoch == epoch
}

fn cancel(state: &mut AppState, epoch: u64) {
    if owns(state, epoch) {
        state.retire_native_tunnel_editor();
    }
}

fn save(state: &mut AppState, epoch: u64) {
    if !owns(state, epoch) || state.native_tunnels.ssh.load_failed {
        return;
    }
    let editor = &state.native_tunnels.ssh;
    let Some(fields) = editor.fields() else {
        return;
    };
    match state
        .desktop
        .save_native_ssh_agent_definition(editor.reviewed.as_ref(), fields)
    {
        Ok(()) => {
            state.retire_native_tunnel_editor();
            state.refresh_native_tunnels();
        }
        Err(_) => state.native_tunnels.ssh.save_failed = true,
    }
}

pub(super) fn dialog(state: &AppState, dark: bool, k: &Kit, layer: &mut Vec<El>) {
    let editor = &state.native_tunnels.ssh;
    if !editor.open {
        return;
    }
    let epoch = state.native_tunnels.epoch;
    let mut body = col().w_full().gap(10.0);
    if editor.load_failed {
        body = body.child(
            text(t("settings.nativeTunnels.agentUnavailable"))
                .wrap()
                .role("status")
                .color(k.c.danger.fg),
        );
    } else {
        type EditField = fn(&mut AppState) -> &mut TextEdit;
        let fields: [(&str, &str, &TextEdit, EditField); 4] = [
            (
                "tunnel-ssh-name",
                "settings.tunnels.editor.name",
                &editor.name,
                |s| &mut s.native_tunnels.ssh.name,
            ),
            ("tunnel-ssh-host", "newConn.sshHost", &editor.host, |s| {
                &mut s.native_tunnels.ssh.host
            }),
            ("tunnel-ssh-port", "newConn.sshPort", &editor.port, |s| {
                &mut s.native_tunnels.ssh.port
            }),
            (
                "tunnel-ssh-user",
                "newConn.sshUsername",
                &editor.username,
                |s| &mut s.native_tunnels.ssh.username,
            ),
        ];
        for (key, label, value, edit) in fields {
            body = body.child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        Label::new(format!("{key}-label"), t(label))
                            .required(true)
                            .build(dark),
                    )
                    .child(
                        TextField::new(key, value)
                            .height(32.0)
                            .label(t(label))
                            .on_edit(edit)
                            .build(dark),
                    ),
            );
        }
        if editor.save_failed {
            body = body.child(
                text(t("settings.tunnels.editor.saveFailed"))
                    .role("status")
                    .wrap()
                    .color(k.c.danger.fg),
            );
        }
    }
    let title = if editor.reviewed.is_some() || editor.load_failed {
        "settings.tunnels.editor.editTitle"
    } else {
        "settings.nativeTunnels.createAgent"
    };
    let mut footer = row().gap(8.0).justify_end().child(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Outline)
            .on_press(move |s| cancel(s, epoch))
            .build(k)
            .key("tunnel-ssh-cancel"),
    );
    if !editor.load_failed {
        footer = footer.child(
            Button::new(t("common.save"))
                .disabled(editor.fields().is_none())
                .on_press(move |s| save(s, epoch))
                .build(k)
                .key("tunnel-ssh-save"),
        );
    }
    Dialog::new("tunnel-ssh-dialog", t(title))
        .open(true)
        .open_epoch(epoch)
        .width(520.0)
        .on_close(move |s| cancel(s, epoch))
        .child(body)
        .footer(footer)
        .build(k, layer);
}
