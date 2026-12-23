//! Port of `packages/frontend/src/components/connection/SaveTunnelDialog.tsx`.
//!
//! Names the current inline tunnel configuration and promotes it to a reusable
//! entity. React owns `name` / `submitting`, awaits an injected `onSubmit` and
//! shows a boxed `ErrorBanner` when the host reports a failure. Rune keeps the
//! values in [`SaveTunnelVm`] inside `S` and reports the two intents through
//! [`SaveTunnelAction`] to the injected host callback — no fake IPC or thread.
//!
//! Reopening always starts from a clean form (React's effect on `[open]`);
//! [`SaveTunnelVm::open`] is the explicit equivalent.
//!
//! ## Keys (React `data-testid` preserved)
//!
//! `save-tunnel-dialog` (panel), `save-tunnel-name`, `save-tunnel-error`,
//! `save-tunnel-cancel`, `save-tunnel-confirm`. The error banner keeps the
//! `alert` role and boxed danger surface from `ui::banner`.

use std::rc::Rc;

use rune::{col, tok::type_, El, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::field::TextField;
use crate::ui::kit::kit;

use super::shared::Label;

/// The dialog's observable state.
#[derive(Clone, Debug)]
pub struct SaveTunnelVm {
    pub open: bool,
    pub name: TextEdit,
    /// Local in-flight flag, set while the host persists.
    pub submitting: bool,
    /// Host's `busy` prop.
    pub busy: bool,
    /// Host's `error` prop (already formatted).
    pub error: String,
}

impl Default for SaveTunnelVm {
    fn default() -> Self {
        Self {
            open: false,
            name: TextEdit::new(String::new()),
            submitting: false,
            busy: false,
            error: String::new(),
        }
    }
}

impl SaveTunnelVm {
    /// React's effect: every open starts from an empty name and idle state.
    pub fn open(&mut self) {
        self.open = true;
        self.name.replace_text(String::new());
        self.submitting = false;
        self.error.clear();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.submitting = false;
    }

    /// React's `pending = busy || submitting`.
    pub fn pending(&self) -> bool {
        self.busy || self.submitting
    }

    /// React's `trimmed`; the guard and the submitted value both use it.
    pub fn trimmed(&self) -> String {
        self.name.text.trim().to_owned()
    }
}

/// The two user intents. The host performs the save and feeds the answer back
/// via [`SaveTunnelVm::submitting`] / [`SaveTunnelVm::error`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTunnelAction {
    Close,
    /// The trimmed tunnel name was submitted.
    Submit(String),
}

type ActionFn<S> = Rc<dyn Fn(&mut S, SaveTunnelAction, &mut Tx)>;

fn press<S: 'static>(
    f: &Option<ActionFn<S>>,
    a: SaveTunnelAction,
) -> impl Fn(&mut S, &mut Tx) + Clone {
    let f = f.clone();
    move |s: &mut S, tx| {
        if let Some(cb) = &f {
            cb(s, a.clone(), tx);
        }
    }
}

fn footer_button<S: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    disabled: bool,
    on_action: &Option<ActionFn<S>>,
    action: SaveTunnelAction,
) -> El {
    let submit = matches!(action, SaveTunnelAction::Submit(_));
    let mut palette = k.clone();
    palette.c.bg_icon_button_contrast = k.c.bg_accent;
    palette.c.submit_highlight = k.c.bg_accent.alpha(0.0);
    let mut button = Button::new(label)
        .variant(if submit {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .control_size(ControlSize::ExtraLarge)
        .disabled(disabled);
    if !disabled {
        button = button.on_press_tx(press(on_action, action.clone()));
    }
    let button = button.build(&palette).px(18.0).radius(9.0).key(key);
    if disabled {
        button
    } else {
        focused_enter(button, key.into(), press(on_action, action))
    }
}

/// Builder for the ported dialog.
pub struct SaveTunnelDialog<'a, S: 'static> {
    vm: &'a SaveTunnelVm,
    on_vm: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut SaveTunnelVm>>,
    on_action: Option<ActionFn<S>>,
}

impl<'a, S: 'static> SaveTunnelDialog<'a, S> {
    pub fn new(vm: &'a SaveTunnelVm) -> Self {
        Self {
            vm,
            on_vm: None,
            on_action: None,
        }
    }

    pub fn on_vm(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut SaveTunnelVm + 'static,
    ) -> Self {
        self.on_vm = Some(Rc::new(f));
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut S, SaveTunnelAction, &mut Tx) + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let vm = self.vm;
        let k = kit(dark);
        let root = col().key("save-tunnel-dialog-root").w_full().h_full();
        if !vm.open {
            return root;
        }

        let pending = vm.pending();
        let trimmed = vm.trimmed();
        let colors = crate::ui::theme::colors(dark);
        let mut name = TextField::new("save-tunnel-name", &vm.name)
            .height(40.0)
            .pad_x(12.0)
            .radius(9.0)
            .fill(colors.surface_inset)
            .border(1.0, colors.edge)
            .text_style(type_::LABEL.mono())
            .label(t("newConn.tunnelName"))
            .disabled(pending)
            .placeholder(t("newConn.tunnelNamePlaceholder"));
        if let Some(accessor) = &self.on_vm {
            let accessor = accessor.clone();
            name = name.on_edit(rune::edit_access(move |s: &mut S| &mut accessor(s).name));
        } else {
            name = name.disabled(true);
        }

        if !pending && !trimmed.is_empty() {
            name = name.on_submit(press(
                &self.on_action,
                SaveTunnelAction::Submit(trimmed.clone()),
            ));
        }
        let mut body = col()
            .key("save-tunnel-body")
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .child(
                Label::new("save-tunnel-name-label", t("newConn.tunnelName"))
                    .required(true)
                    .build(dark),
            )
            .child(name.build(dark));
        if let Some(banner) = Banner::new("save-tunnel-error", vm.error.clone())
            .variant(BannerVariant::Boxed)
            .build(k)
        {
            body = body.child(banner);
        }

        let confirm_label = if pending {
            t("newConn.tunnelSaving")
        } else {
            t("newConn.tunnelSaveConfirm")
        };
        let mut dialog = Dialog::new("save-tunnel-dialog", t("newConn.tunnelSaveTitle"))
            .description(t("newConn.tunnelSaveDesc"))
            .open(true)
            .fit()
            .footer_height(60.0)
            .child(body)
            .footer(footer_button(
                &k,
                "save-tunnel-cancel",
                t("common.cancel"),
                pending,
                &self.on_action,
                SaveTunnelAction::Close,
            ))
            .footer(footer_button(
                &k,
                "save-tunnel-confirm",
                confirm_label,
                trimmed.is_empty() || pending,
                &self.on_action,
                SaveTunnelAction::Submit(trimmed),
            ));
        if self.on_action.is_some() {
            let close = self.on_action.clone();
            dialog = dialog.on_close_tx(move |s: &mut S, tx| {
                if let Some(cb) = &close {
                    cb(s, SaveTunnelAction::Close, tx);
                }
            });
        }
        dialog.build(&k, layer);
        root
    }
}
