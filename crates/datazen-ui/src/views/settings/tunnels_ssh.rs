//! Settings wiring for the shared SSH fields and the saved-definition port.
use datazen_ui_api::{NativeSshDefinition, NativeSshEdit, SshAuthMethod as ApiAuth};
use rune::{FileDialogOptions, Tx};
use std::rc::Rc;

use super::*;
use crate::components::connection::ssh_definition::Leg;
use crate::components::connection::ssh_tunnel_fields::{
    SshAction, SshAuthMethod, SshFieldsState, SshTunnelFields,
};
use crate::ui::dialog::focused_enter;

#[derive(Default)]
pub(super) struct Editor {
    pub(super) open: bool,
    reviewed: Option<NativeSshDefinition>,
    name: TextEdit,
    fields: SshFieldsState,
    load_failed: bool,
    save_failed: bool,
    pending_picker: Option<Rc<()>>,
    clear_target_passphrase: bool,
    clear_jump_passphrase: bool,
}

impl Editor {
    fn edit(&self) -> Option<NativeSshEdit> {
        let name = self.name.text.trim();
        if name.is_empty() || self.pending_picker.is_some() {
            return None;
        }
        Some(NativeSshEdit {
            name: name.into(),
            target: Leg::target(&self.fields).edit(
                self.reviewed.as_ref().map(|r| &r.target),
                self.clear_target_passphrase,
            )?,
            jump: if self.fields.jump_enabled {
                Some(Leg::jump(&self.fields).edit(
                    self.reviewed.as_ref().and_then(|r| r.jump.as_ref()),
                    self.clear_jump_passphrase,
                )?)
            } else {
                None
            },
        })
    }

    fn load(&mut self, saved: NativeSshDefinition) {
        self.name = TextEdit::new(&saved.name);
        self.fields.host = TextEdit::new(&saved.target.host);
        self.fields.port = TextEdit::new(saved.target.port.to_string());
        self.fields.username = TextEdit::new(&saved.target.username);
        self.fields.auth_method = SshAuthMethod::from_value(saved.target.auth.as_str());
        self.fields.key_path = TextEdit::new(saved.target.key_path.as_deref().unwrap_or_default());
        if let Some(jump) = &saved.jump {
            self.fields.jump_enabled = jump.enabled;
            self.fields.jump_host = TextEdit::new(&jump.host);
            self.fields.jump_port = TextEdit::new(jump.port.to_string());
            self.fields.jump_username = TextEdit::new(&jump.username);
            self.fields.jump_auth_method = SshAuthMethod::from_value(jump.auth.as_str());
            self.fields.jump_key_path = TextEdit::new(jump.key_path.as_deref().unwrap_or_default());
        }
        self.reviewed = Some(saved);
    }
}

pub(super) fn open(state: &mut AppState, id: Option<&str>) {
    if !is_current(state)
        || !state.desktop.supports_native_saved_ssh()
        || !state.native_tunnels.loaded
        || state.native_tunnels.modal_open()
    {
        return;
    }
    let Some(epoch) = state.native_tunnels.epoch.checked_add(1) else {
        return;
    };
    let mut editor = Editor {
        open: true,
        ..Editor::default()
    };
    editor.fields.enabled = true;
    if let Some(id) = id {
        match state.desktop.native_saved_ssh_definition(id) {
            Ok(saved) => editor.load(saved),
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
    let Some(edit) = editor.edit() else { return };
    match state
        .desktop
        .save_native_ssh_definition(editor.reviewed.as_ref(), edit)
    {
        Ok(_) => {
            state.retire_native_tunnel_editor();
            state.refresh_native_tunnels();
        }
        Err(_) => state.native_tunnels.ssh.save_failed = true,
    }
}

fn pick_key_path(state: &mut AppState, epoch: u64, jump: bool, tx: &mut Tx) {
    if !owns(state, epoch) || state.native_tunnels.ssh.pending_picker.is_some() {
        return;
    }
    let lease = Rc::new(());
    state.native_tunnels.ssh.pending_picker = Some(Rc::clone(&lease));
    let options = FileDialogOptions {
        title: t("newConn.privateKey").into(),
        ..Default::default()
    };
    tx.open_file(options, move |state: &mut AppState, answer, _| {
        if !owns(state, epoch)
            || !state
                .native_tunnels
                .ssh
                .pending_picker
                .as_ref()
                .is_some_and(|pending| Rc::ptr_eq(pending, &lease))
        {
            return;
        }
        state.native_tunnels.ssh.pending_picker = None;
        let fields = &mut state.native_tunnels.ssh.fields;
        if let Ok(Some(path)) = answer {
            if let Some(path) = path.to_str() {
                let field = if jump {
                    &mut fields.jump_key_path
                } else {
                    &mut fields.key_path
                };
                *field = TextEdit::new(path);
            }
        }
    });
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
            text(t("settings.tunnels.editor.loadFailed"))
                .wrap()
                .role("status")
                .color(k.c.danger.fg),
        );
    } else {
        let name = col()
            .gap(4.0)
            .child(
                Label::new("tunnel-ssh-name-label", t("settings.tunnels.editor.name"))
                    .required(true)
                    .build(dark),
            )
            .child(
                TextField::new("tunnel-ssh-name", &editor.name)
                    .height(32.0)
                    .label(t("settings.tunnels.editor.name"))
                    .placeholder(t("settings.tunnels.editor.namePlaceholder"))
                    .fill(k.c.surface_base)
                    .border(1.0, k.c.border_base)
                    .on_edit(|s: &mut AppState| &mut s.native_tunnels.ssh.name)
                    .build(dark),
            );
        let kind = col()
            .gap(4.0)
            .child(
                Label::new("tunnel-ssh-kind-label", t("settings.tunnels.editor.kind")).build(dark),
            )
            .child(
                row().h(32.0).center_y().child(
                    text(t("settings.tunnels.kind.ssh"))
                        .key("tunnel-ssh-kind-readable")
                        .font(k.ty.text_small)
                        .color(k.c.text_base),
                ),
            );
        let wide = rune::memo::layout_with("tunnel-ssh-dialog-layer", |rect| rect[2] >= 768.0)
            .unwrap_or(false);
        let identity = if wide {
            row()
                .child(name.w(0.0).grow(1.0).min_w(0.0))
                .child(kind.w(0.0).grow(1.0).min_w(0.0))
        } else {
            col().child(name.w_full()).child(kind.w_full())
        };
        body = body.child(identity.w_full().gap(12.0)).child(
            SshTunnelFields::new(&editor.fields, true)
                .show_enable_toggle(false)
                .on_vm(|s: &mut AppState| &mut s.native_tunnels.ssh.fields)
                .on_action(move |s: &mut AppState, action| {
                    if !owns(s, epoch) {
                        return;
                    }
                    let editor = &mut s.native_tunnels.ssh;
                    editor.pending_picker = None;
                    match action {
                        SshAction::SetAuth(auth) => editor.fields.auth_method = auth,
                        SshAction::SetJumpEnabled(enabled) => editor.fields.jump_enabled = enabled,
                        SshAction::SetJumpAuth(auth) => editor.fields.jump_auth_method = auth,
                        SshAction::SetEnabled(_) | SshAction::PickPath(_) => (),
                    }
                })
                .on_pick_path(move |state, jump, tx| pick_key_path(state, epoch, jump, tx))
                .build(dark),
        );
        if let Some(saved) = editor.reviewed.as_ref() {
            for (is_jump, saved, draft, clear) in [
                (
                    false,
                    Some(&saved.target),
                    Leg::target(&editor.fields),
                    editor.clear_target_passphrase,
                ),
                (
                    true,
                    saved.jump.as_ref().filter(|_| editor.fields.jump_enabled),
                    Leg::jump(&editor.fields),
                    editor.clear_jump_passphrase,
                ),
            ] {
                if draft.auth == SshAuthMethod::Password
                    && saved.is_some_and(|leg| leg.password_configured)
                {
                    body = body.child(text(t("settings.nativeTunnels.savedPassword")).wrap());
                }
                if draft.auth == SshAuthMethod::PrivateKey
                    && draft.passphrase.text.is_empty()
                    && saved.is_some_and(|leg| leg.passphrase_configured)
                {
                    let label = if clear {
                        "settings.nativeTunnels.keepPassphrase"
                    } else {
                        "settings.nativeTunnels.clearPassphrase"
                    };
                    body = body.child(
                        Button::new(t(label))
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut AppState| {
                                if owns(s, epoch) {
                                    let editor = &mut s.native_tunnels.ssh;
                                    if is_jump {
                                        editor.clear_jump_passphrase = !clear;
                                    } else {
                                        editor.clear_target_passphrase = !clear;
                                    }
                                }
                            })
                            .build(k)
                            .key(if is_jump {
                                "tunnel-ssh-jump-clear-passphrase"
                            } else {
                                "tunnel-ssh-clear-passphrase"
                            }),
                    );
                }
            }
        }
        if editor.save_failed {
            body = body.child(
                text(t("settings.tunnels.editor.saveFailed"))
                    .role("status")
                    .wrap()
                    .color(k.c.danger.fg)
                    .key("tunnel-ssh-save-error"),
            );
        }
    }
    let title = if editor.reviewed.is_some() || editor.load_failed {
        "settings.tunnels.editor.editTitle"
    } else {
        "settings.nativeTunnels.createSsh"
    };
    let mut footer = row().gap(8.0).justify_end().child(focused_enter(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Outline)
            .on_press(move |s| cancel(s, epoch))
            .build(k)
            .key("tunnel-ssh-cancel"),
        "tunnel-ssh-cancel".into(),
        move |state, _| cancel(state, epoch),
    ));
    if !editor.load_failed {
        footer = footer.child(focused_enter(
            Button::new(t("common.save"))
                .disabled(editor.edit().is_none())
                .on_press(move |s| save(s, epoch))
                .build(k)
                .key("tunnel-ssh-save"),
            "tunnel-ssh-save".into(),
            move |state, _| save(state, epoch),
        ));
    }
    Dialog::new("tunnel-ssh-dialog", t(title))
        .open(true)
        .description(t("settings.tunnels.editor.description"))
        .open_epoch(epoch)
        .width(672.0)
        .fill_height()
        .max_height(720.0)
        .on_close(move |s| cancel(s, epoch))
        .child(body)
        .footer(footer)
        .build(k, layer);
}
