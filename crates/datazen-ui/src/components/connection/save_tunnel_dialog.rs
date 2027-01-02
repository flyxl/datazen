
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{tok::type_, El, TextEdit, Tx};

use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::dialog::{focused_enter, Dialog};

use super::shared::Label;

#[derive(Clone, Debug)]
pub struct SaveTunnelVm {
    pub open: bool,
    pub name: TextEdit,
    pub submitting: bool,
    pub busy: bool,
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

    pub fn pending(&self) -> bool {
        self.busy || self.submitting
    }

    pub fn trimmed(&self) -> String {
        self.name.text.trim().to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTunnelAction {
    Close,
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
    let mut button = crate::ui::button::extra_large(
        label,
        if submit {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        },
    )
    .disabled(disabled);
    if !disabled {
        button = button.on_press(press(on_action, action.clone()));
    }
    let button = button.build(k).px(18.0).key(key);
    if disabled {
        button
    } else {
        focused_enter(button, key.into(), press(on_action, action))
    }
}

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

    crate::ui::callbacks! {
        on_vm<'b>(&'b mut S) -> &'b mut SaveTunnelVm;
        on_action(&mut S, SaveTunnelAction, &mut Tx);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let vm = self.vm;
        let k = kit(dark);
        let root = layout::full_column("save-tunnel-dialog-root").h_full();
        if !vm.open {
            return root;
        }

        let pending = vm.pending();
        let trimmed = vm.trimmed();
        let mut name = TextField::standard("save-tunnel-name", &vm.name)
            .height(40.0)
            .pad_x(12.0)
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
        let mut body = layout::flexible_stack("save-tunnel-body", 8.0)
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
