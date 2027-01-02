//! Port of `packages/frontend/src/components/connection/SshTunnelFields.tsx`.
//!
//! The SSH tunnel editor: enable toggle, host/port/username, three auth methods
//! (password / private key / agent) with their dependent fields, and a nested
//! jump-host section with its own auth method. React keeps all values in the
//! form hook; Rune keeps them in [`SshFieldsState`] owned by the host and routes
//! edits through one `on_vm` accessor. Discrete presses (toggles, auth methods,
//! path pick) are reported as [`SshAction`] to the injected host callback — no
//! fake path-picker or IPC.
//!
//! `show_enable_toggle = false` hides the enable checkbox (the settings tunnel
//! editor owns the kind), matching React's prop. When SSH is unsupported the
//! component renders an inert hidden marker (Rune views cannot return null).
//!
//! ## Keys (React `data-testid` preserved)
//!
//! `new-conn-ssh-tunnel[-checkbox]`, `new-conn-ssh-auth-<method>`,
//! `new-conn-ssh-auth-agent-hint`, `new-conn-ssh-jump-toggle`,
//! `new-conn-ssh-jump-fields`, `new-conn-ssh-jump-host`,
//! `new-conn-ssh-jump-auth-<method>`; text fields use the `new-conn-ssh-*`
//! prefix. Auth-button glyphs are omitted (no registry key icon exists yet).

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{el, TextEdit};

use super::tunnel_controls::{field_pair, EditFn};
use crate::icons::{ICON_CHECK, ICON_X};
use crate::ui::bind_action as press;
use crate::ui::label::Label;
use crate::ui::path_input::PathInput;
use crate::ui::toggle::Checkbox;

pub use super::tunnel_field_contracts::{
    SshAuthMethod, SshTunnelFieldsValue as SshFieldsState, TunnelFieldChoice,
};

/// Discrete presses the editor asks the host to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshAction {
    SetEnabled(bool),
    SetAuth(SshAuthMethod),
    SetJumpEnabled(bool),
    SetJumpAuth(SshAuthMethod),
    /// `true` = jump host key path, `false` = primary key path.
    PickPath(bool),
}

type VmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut SshFieldsState + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, SshAction) + 'static>;
type PickPathFn<S> = Rc<dyn Fn(&mut S, bool, &mut rune::Tx)>;

fn edit<S: 'static>(
    vm: &Option<VmFn<S>>,
    pick: for<'a> fn(&'a mut SshFieldsState) -> &'a mut TextEdit,
) -> Option<EditFn<S>> {
    vm.as_ref().map(|vm| {
        let vm = Rc::clone(vm);
        Rc::new(rune::edit_access(move |s: &mut S| pick(vm(s)))) as EditFn<S>
    })
}

enum FieldKind {
    Plain,
    Password,
    Passphrase,
}

fn field<S: 'static>(
    key: &str,
    label: &str,
    (edit, accessor): (&TextEdit, Option<EditFn<S>>),
    placeholder: Option<&str>,
    kind: FieldKind,
    k: &Kit,
) -> El {
    let mut input = TextField::standard(key, edit)
        .label(label)
        .height(40.0)
        .pad_x(8.0)
        .text_style(k.ty.text_xsmall);
    if let Some(ph) = placeholder {
        input = input.placeholder(ph);
    }
    if !matches!(kind, FieldKind::Plain) {
        input = input.secure();
    }
    match accessor {
        Some(accessor) => {
            input = input.on_edit(rune::edit_access(move |s: &mut S| accessor(s)));
        }
        None => input = input.disabled(true),
    }
    labelled(
        key,
        label,
        !matches!(kind, FieldKind::Passphrase),
        input.build(k.dark),
        k.dark,
    )
}

fn auth_row<S: 'static>(
    key_prefix: &str,
    current: SshAuthMethod,
    on_action: &Option<ActionFn<S>>,
    jump: bool,
    k: &Kit,
) -> El {
    let mut row_el = layout::full_row(format!("{key_prefix}-auth-row"))
        .gap(6.0)
        .flex_wrap();
    for method in SshAuthMethod::ALL {
        let selected = current == method;
        let mut button = crate::ui::button::small(
            t(method.label()),
            if selected {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            },
        );
        if on_action.is_some() {
            let action = if jump {
                SshAction::SetJumpAuth(method)
            } else {
                SshAction::SetAuth(method)
            };
            button = button.on_press(press(on_action, action));
        }
        row_el =
            row_el.child(button.build_keyed(k, format!("{key_prefix}-auth-{}", method.value())));
    }
    row_el
}

/// Builder for the ported field group.
pub struct SshTunnelFields<'a, S: 'static> {
    state: &'a SshFieldsState,
    supports_ssh: bool,
    show_enable_toggle: bool,
    on_vm: Option<VmFn<S>>,
    on_action: Option<ActionFn<S>>,
    on_pick_path: Option<PickPathFn<S>>,
}

impl<'a, S: 'static> SshTunnelFields<'a, S> {
    pub fn new(state: &'a SshFieldsState, supports_ssh: bool) -> Self {
        Self {
            state,
            supports_ssh,
            show_enable_toggle: true,
            on_vm: None,
            on_action: None,
            on_pick_path: None,
        }
    }

    crate::ui::setters! {
        pub show_enable_toggle: bool;
    }

    crate::ui::callbacks! {
        on_vm<'b>(&'b mut S) -> &'b mut SshFieldsState;
        on_action(&mut S, SshAction);
    }

    pub(crate) fn on_pick_path(
        mut self,
        f: impl Fn(&mut S, bool, &mut rune::Tx) + 'static,
    ) -> Self {
        self.on_pick_path = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        if !self.supports_ssh {
            return el().key("new-conn-ssh-fields-hidden").a11y_hidden();
        }
        let state = self.state;
        let visible = if self.show_enable_toggle {
            state.enabled
        } else {
            true
        };

        let mut root = layout::flexible_stack("new-conn-ssh-fields", 12.0);
        if self.show_enable_toggle {
            let toggle = Checkbox::new("new-conn-ssh-tunnel-checkbox", state.enabled)
                .label(t("newConn.sshTunnel"))
                .on_toggle(press(
                    &self.on_action,
                    SshAction::SetEnabled(!state.enabled),
                ))
                .build(k);
            root = root.child(layout::full_row("new-conn-ssh-tunnel").child(toggle));
        }
        if !visible {
            return root;
        }

        let panel = layout::stack("new-conn-ssh-fields-panel", 12.0)
            .padding(12.0)
            .outlined(k, 8.0);
        let mut panel = self.leg_fields(panel, false, k);

        let mut jump_toggle = row()
            .key("new-conn-ssh-jump-toggle")
            .role("checkbox")
            .h(24.0)
            .w(220.0)
            .gap(6.0)
            .center_y()
            .focusable(true)
            .checked(state.jump_enabled)
            .label(t("newConn.sshJump"))
            .child(if state.jump_enabled {
                icon(&ICON_CHECK, 12.0).color(k.c.text_accent)
            } else {
                icon(&ICON_X, 12.0).color(k.c.text_muted)
            })
            .child(typography::body(k, t("newConn.sshJump")));
        if self.on_action.is_some() {
            jump_toggle = jump_toggle.on_press(press(
                &self.on_action,
                SshAction::SetJumpEnabled(!state.jump_enabled),
            ));
        }
        panel = panel.child(jump_toggle);
        panel.push_if(state.jump_enabled, || {
            self.leg_fields(layout::stack("new-conn-ssh-jump-fields", 12.0), true, k)
        });
        root.child(panel)
    }

    fn leg_fields(&self, panel: El, jump: bool, k: &Kit) -> El {
        let state = self.state;
        let prefix = if jump {
            "new-conn-ssh-jump"
        } else {
            "new-conn-ssh"
        };
        let key = |suffix: &str| format!("{prefix}-{suffix}");
        let auth = if jump {
            state.jump_auth_method
        } else {
            state.auth_method
        };
        // Derive each snapshot and edit accessor from the same field.
        macro_rules! bind {
            ($target:ident, $via:ident) => {
                if jump {
                    (&state.$via, edit(&self.on_vm, |vm| &mut vm.$via))
                } else {
                    (&state.$target, edit(&self.on_vm, |vm| &mut vm.$target))
                }
            };
        }

        let host = field(
            &key("host"),
            t(if jump {
                "newConn.sshJumpHost"
            } else {
                "newConn.sshHost"
            }),
            bind!(host, jump_host),
            Some(if jump {
                "bastion.example.com"
            } else {
                "ssh.example.com"
            }),
            FieldKind::Plain,
            k,
        );
        let port = field(
            &key("port"),
            t(if jump {
                "newConn.sshJumpPort"
            } else {
                "newConn.sshPort"
            }),
            bind!(port, jump_port),
            Some("22"),
            FieldKind::Plain,
            k,
        );
        let user = field(
            &key("username"),
            t(if jump {
                "newConn.sshJumpUsername"
            } else {
                "newConn.sshUsername"
            }),
            bind!(username, jump_username),
            Some(if jump { "ubuntu" } else { "root" }),
            FieldKind::Plain,
            k,
        );
        let methods = auth_row(prefix, auth, &self.on_action, jump, k);
        let methods = if jump {
            methods
        } else {
            layout::stack("new-conn-ssh-auth-method", 4.0)
                .child(
                    Label::new("new-conn-ssh-auth-method-label", t("newConn.authMethod"))
                        .required(true)
                        .build(k.dark),
                )
                .child(methods)
        };
        let panel = panel
            .child(field_pair(host, port))
            .child(user)
            .child(methods);
        match auth {
            SshAuthMethod::Agent if jump => panel,
            SshAuthMethod::Agent => panel.child(
                typography::caption(k, t("newConn.authAgentHint")).key(key("auth-agent-hint")),
            ),
            SshAuthMethod::Password => panel.child(field(
                &key("password"),
                t("newConn.sshPassword"),
                bind!(password, jump_password),
                None,
                FieldKind::Password,
                k,
            )),
            SshAuthMethod::PrivateKey => {
                let (path, accessor) = bind!(key_path, jump_key_path);
                let mut picker = PathInput::new(key("key-path"), path)
                    .height(40.0)
                    .placeholder("~/.ssh/id_rsa")
                    .label(t("newConn.privateKey"))
                    .on_browse(press(&self.on_action, SshAction::PickPath(jump)));
                if let Some(pick) = self.on_pick_path.clone() {
                    picker = picker.on_browse_tx(move |s, tx| pick(s, jump, tx));
                }
                if let Some(accessor) = accessor {
                    picker = picker.on_edit(move |s: &mut S| accessor(s));
                }
                panel
                    .child(labelled(
                        &key("private-key"),
                        t("newConn.privateKey"),
                        true,
                        picker.build(k.dark),
                        k.dark,
                    ))
                    .child(field(
                        &key("passphrase"),
                        t("newConn.passphrase"),
                        bind!(passphrase, jump_passphrase),
                        (!jump).then(|| t("newConn.passphraseHint")),
                        FieldKind::Passphrase,
                        k,
                    ))
            }
        }
    }
}

fn labelled(key: &str, label: &str, required: bool, field: El, dark: bool) -> El {
    layout::flexible_stack(format!("{key}-block"), 4.0)
        .child(
            Label::new(format!("{key}-label"), label)
                .required(required)
                .build(dark),
        )
        .child(field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Runtime};

    #[test]
    fn editing_target_and_jump_keeps_independent_values_across_auth_changes() {
        let mut rt = Runtime::new(
            SshFieldsState {
                enabled: true,
                jump_enabled: true,
                ..Default::default()
            },
            |s: &SshFieldsState, _| {
                SshTunnelFields::new(s, true)
                    .on_vm(|vm: &mut SshFieldsState| vm)
                    .on_action(|vm: &mut SshFieldsState, action| match action {
                        SshAction::SetAuth(method) => vm.auth_method = method,
                        SshAction::SetJumpAuth(method) => vm.jump_auth_method = method,
                        _ => panic!("unexpected action"),
                    })
                    .build(false)
            },
            (720., 1100.),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.);
        rt.frame(0.);
        for (part, value) in [
            ("host", "target"),
            ("jump-host", "relay"),
            ("username", "alice"),
            ("jump-username", "bob"),
            ("jump-auth-private_key", ""),
            ("jump-key-path-input", "relay.key"),
            ("auth-private_key", ""),
            ("key-path-input", "target.key"),
            ("jump-auth-agent", ""),
        ] {
            let key = format!("new-conn-ssh-{part}");
            let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            if !value.is_empty() {
                rt.key(KeyEvent {
                    key: Key::Text(value.into()),
                    mods: Default::default(),
                });
            }
            rt.frame(0.1);
        }
        let vm = &rt.state;
        assert_eq!(vm.host.text, "target");
        assert_eq!(vm.jump_host.text, "relay");
        assert_eq!(vm.username.text, "alice");
        assert_eq!(vm.jump_username.text, "bob");
        assert_eq!(vm.key_path.text, "target.key");
        assert_eq!(vm.jump_key_path.text, "relay.key");
        assert_eq!(vm.auth_method, SshAuthMethod::PrivateKey);
        assert_eq!(vm.jump_auth_method, SshAuthMethod::Agent);
    }
}
