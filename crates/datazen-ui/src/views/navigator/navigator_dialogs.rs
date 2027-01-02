use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use crate::ui::dialog::{focused_enter, Dialog};

const NEW_GROUP: &str = "navigator-new-group-dialog";
const RENAME_GROUP: &str = "navigator-rename-group-dialog";

#[derive(Clone, Debug, Default)]
pub struct NavigatorDialogsVm {
    pub new_group_open: bool,
    pub new_group_name: TextEdit,
    pub renaming_group: Option<String>,
    pub rename_value: TextEdit,
}

impl NavigatorDialogsVm {
    pub(super) fn begin_native_folder(&mut self, rename_from: Option<String>) {
        *self = Self::default();
        if let Some(name) = rename_from {
            self.rename_value = TextEdit::new(name.clone());
            self.rename_value.focused = true;
            self.renaming_group = Some(name);
        } else {
            self.new_group_name.focused = true;
            self.new_group_open = true;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigatorDialogsAction {
    CloseNewGroup,
    AddGroup(String),
    CloseRename,
    RenameGroup { old: String, new: String },
}

type ActionFn<S> = Rc<dyn Fn(&mut S, NavigatorDialogsAction) + 'static>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;
pub type DismissTx<S> = Rc<dyn Fn(&mut S, &mut rune::Tx)>;
pub type RenameActionTx<S> = Rc<dyn Fn(&mut S, &mut Tx, NavigatorDialogsAction)>;

fn folder_button<S: 'static>(
    k: &rune_kit::Kit,
    key: &str,
    label: &str,
    primary: bool,
    activate: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let on_key = activate.clone();
    let label_text = label.to_owned();
    let button = crate::ui::button::large(
        label,
        if primary {
            ButtonVariant::Submit
        } else {
            ButtonVariant::GhostMuted
        },
    )
    .label_with(move |_, ink| {
        styled_text(label_text, rune::TextStyle::new(13.0, 600.0).lh(20.0), ink).key("label")
    })
    .on_press(activate)
    .build_keyed(k, key)
    .h(36.0)
    .px(18.0);
    focused_enter(button, key.to_owned(), on_key)
}

fn folder_dialog(key: &str, title: &str) -> Dialog {
    Dialog::new(key, title)
        .open(true)
        .fit()
        .width(384.0)
        .header_pad((21.0, 17.5))
        .body_pad((21.0, 17.0))
        .footer_pad((21.0, 12.0))
        .footer_height(61.0)
}

fn folder_name_field<'a>(key: &str, edit: &'a TextEdit, k: &rune_kit::Kit) -> TextField<'a> {
    TextField::standard(format!("{key}-input"), edit)
        .text_style(rune::TextStyle {
            size: 14.0,
            ..k.ty.mono
        })
        .height(40.0)
        .grow()
        .pad_x(12.0)
        .placeholder(t("main.groupNamePlaceholder"))
}

pub fn build_folder_dialogs<S: 'static>(
    vm: &NavigatorDialogsVm,
    new_group_edit: EditFn<S>,
    rename_edit: EditFn<S>,
    on_action: ActionFn<S>,
    rename_action: RenameActionTx<S>,
    new_dismiss: Option<DismissTx<S>>,
    notice: Option<&str>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let appearance = crate::ui::kit::dialog_kit(dark);
    let k = &appearance;

    if vm.new_group_open {
        let change = add_group_action(vm.new_group_name.text.trim());
        let action = on_action.clone();
        let submit = move |state: &mut S, _tx: &mut Tx| {
            if let Some(event) = &change {
                action(state, event.clone());
            }
            action(state, NavigatorDialogsAction::CloseNewGroup);
        };
        let close = move |state: &mut S, tx: &mut Tx| {
            if let Some(dismiss) = &new_dismiss {
                dismiss(state, tx);
            } else {
                on_action(state, NavigatorDialogsAction::CloseNewGroup);
            }
        };
        let field = folder_name_field(NEW_GROUP, &vm.new_group_name, k)
            .on_edit(move |state: &mut S| new_group_edit(state))
            .on_submit(submit.clone())
            .build(dark)
            .focus_within_ring(1.0, -1.0, k.c.border_focus);
        folder_dialog(NEW_GROUP, t("common.newGroup"))
            .child(if let Some(msg) = notice {
                rune::col().w_full().gap(4.0).child(field).child(
                    rune::text(msg.to_owned())
                        .key("navigator-folder-status")
                        .wrap(),
                )
            } else {
                field
            })
            .footer(folder_button(
                k,
                &format!("{NEW_GROUP}-cancel"),
                t("common.cancel"),
                false,
                close.clone(),
            ))
            .footer(folder_button(
                k,
                &format!("{NEW_GROUP}-ok"),
                t("common.ok"),
                true,
                submit,
            ))
            .on_close_tx_with_focused_enter(close)
            .build(k, layer);
    }

    if let Some(old) = vm.renaming_group.as_ref() {
        let change = rename_group_action(old, vm.rename_value.text.trim());
        let dispatch = rename_action.clone();
        let submit = move |state: &mut S, tx: &mut Tx| {
            if let Some(action) = &change {
                dispatch(state, tx, action.clone());
            }
            dispatch(state, tx, NavigatorDialogsAction::CloseRename);
        };
        let close = move |state: &mut S, tx: &mut Tx| {
            rename_action(state, tx, NavigatorDialogsAction::CloseRename);
        };
        let field = folder_name_field(RENAME_GROUP, &vm.rename_value, k)
            .on_edit(move |state: &mut S| rename_edit(state))
            .on_submit(submit.clone())
            .build(dark)
            .focus_within_ring(1.0, -1.0, k.c.border_focus);
        folder_dialog(RENAME_GROUP, t("main.ctx.renameGroup"))
            .child(if let Some(msg) = notice {
                rune::col().w_full().gap(4.0).child(field).child(
                    rune::text(msg.to_owned())
                        .key("navigator-folder-status")
                        .wrap(),
                )
            } else {
                field
            })
            .footer(folder_button(
                k,
                &format!("{RENAME_GROUP}-cancel"),
                t("common.cancel"),
                false,
                close.clone(),
            ))
            .footer(folder_button(
                k,
                &format!("{RENAME_GROUP}-ok"),
                t("common.ok"),
                true,
                submit,
            ))
            .on_close_tx_with_focused_enter(close)
            .build(k, layer);
    }
}

fn add_group_action(name: &str) -> Option<NavigatorDialogsAction> {
    if name.is_empty() {
        None
    } else {
        Some(NavigatorDialogsAction::AddGroup(name.to_owned()))
    }
}

fn rename_group_action(old: &str, new: &str) -> Option<NavigatorDialogsAction> {
    if new.is_empty() {
        None
    } else {
        Some(NavigatorDialogsAction::RenameGroup {
            old: old.to_owned(),
            new: new.to_owned(),
        })
    }
}

#[cfg(test)]
#[path = "navigator_folder_focus_tests.rs"]
mod folder_focus_tests;
