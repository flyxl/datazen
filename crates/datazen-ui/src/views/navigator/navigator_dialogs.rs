//! `NavigatorDialogs`, ported 1:1 from
//! `packages/frontend/src/windows/connection/navigator/NavigatorDialogs.tsx`.
//!
//! React is a pure host for five overlays: new group, rename group, the object
//! filter dialog and five confirm dialogs passed in as children. The Rune port
//! keeps the seam with a host-owned [`NavigatorDialogsVm`] and emits
//! [`NavigatorDialogsAction`]s through an injected callback. The object-filter
//! child reuses the existing `ObjectFilterDialog` port. No command, promise or
//! thread is invented here; the host performs add / rename / save + refresh.
//!
//! ## Keys
//!
//! `navigator-new-group-dialog` / `navigator-rename-group-dialog` with `-input`,
//! `-cancel`, `-ok`; the reused object-filter dialog keeps `object-filter-*`.

use std::rc::Rc;

use rune::{El, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::components::connection::object_filter_dialog::{
    ObjectFilterAction, ObjectFilterDialog, ObjectFilterPrefs, ObjectFilterVm,
};
use crate::i18n::t;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::field::TextField;
use crate::ui::kit::kit;

const NEW_GROUP: &str = "navigator-new-group-dialog";
const RENAME_GROUP: &str = "navigator-rename-group-dialog";

/// Host-owned projection of the dialog props. `object_filter.open` stands in
/// for React's `objectFilterConn != null` gate.
#[allow(dead_code)] // VM surface; owned by the navigator host.
#[derive(Clone, Debug, Default)]
pub struct NavigatorDialogsVm {
    pub new_group_open: bool,
    pub new_group_name: TextEdit,
    pub renaming_group: Option<String>,
    pub rename_value: TextEdit,
    pub object_filter: ObjectFilterVm,
}

impl NavigatorDialogsVm {
    /// Start the accepted native folder draft. Focus is requested once on
    /// the bound edit model; the Rune-kit field shell cannot take a caret.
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

/// The intents a host must apply. Text is already trimmed, as in React.
#[allow(dead_code)] // host port; remove when the navigator host lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigatorDialogsAction {
    CloseNewGroup,
    AddGroup(String),
    CloseRename,
    RenameGroup {
        old: String,
        new: String,
    },
    CloseObjectFilter,
    /// React's `onSave`: `saveConnection(config)` then `refreshConnection(id)`.
    SaveObjectFilter(ObjectFilterPrefs),
}

type ActionFn<S> = Rc<dyn Fn(&mut S, NavigatorDialogsAction) + 'static>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;
type FilterFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ObjectFilterVm>;
pub(super) type DismissTx<S> = Rc<dyn Fn(&mut S, &mut rune::Tx)>;
pub(super) type RenameActionTx<S> = Rc<dyn Fn(&mut S, &mut Tx, NavigatorDialogsAction)>;

fn emit<S: 'static>(
    on_action: &Option<ActionFn<S>>,
    action: NavigatorDialogsAction,
) -> impl Fn(&mut S) + Clone {
    let callback = on_action.clone();
    move |s: &mut S| {
        if let Some(callback) = &callback {
            callback(s, action.clone());
        }
    }
}

fn emit_many<S: 'static>(
    on_action: &Option<ActionFn<S>>,
    actions: Vec<NavigatorDialogsAction>,
) -> impl Fn(&mut S) + Clone {
    footer_actions_helper(on_action, actions)
}

fn footer_actions_helper<S: 'static>(
    on_action: &Option<ActionFn<S>>,
    actions: Vec<NavigatorDialogsAction>,
) -> impl Fn(&mut S) + Clone {
    let callback = on_action.clone();
    move |s: &mut S| {
        if let Some(callback) = &callback {
            for action in &actions {
                callback(s, action.clone());
            }
        }
    }
}

fn footer<S: 'static>(
    k: &rune_kit::Kit,
    key: &str,
    label: &str,
    on_action: &Option<ActionFn<S>>,
    action: NavigatorDialogsAction,
    primary: bool,
) -> El {
    footer_actions(k, key, label, on_action, vec![action], primary)
}

/// React's OK handlers perform two state changes (add/rename, then close), so
/// the button emits both in order onto the host port.
fn footer_actions<S: 'static>(
    k: &rune_kit::Kit,
    key: &str,
    label: &str,
    on_action: &Option<ActionFn<S>>,
    actions: Vec<NavigatorDialogsAction>,
    primary: bool,
) -> El {
    let activate = emit_many(on_action, actions);
    folder_button(k, key, label, primary, move |s, _| activate(s))
}

fn folder_button<S: 'static>(
    k: &rune_kit::Kit,
    key: &str,
    label: &str,
    primary: bool,
    activate: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let on_key = activate.clone();
    let label_text = label.to_owned();
    let button = Button::new(label)
        .variant(if primary {
            ButtonVariant::Submit
        } else {
            ButtonVariant::GhostMuted
        })
        .control_size(ControlSize::Large)
        .label_with(move |_, ink| {
            rune::text(label_text)
                .key("label")
                .font(rune::TextStyle::new(13.0, 600.0).lh(20.0))
                .color(ink)
        })
        .on_press_tx(activate)
        .build(k)
        .key(key)
        .h(36.0)
        .px(18.0)
        .radius(9.0);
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
    TextField::new(format!("{key}-input"), edit)
        .text_style(rune::TextStyle {
            size: 14.0,
            ..k.ty.mono
        })
        .height(40.0)
        .grow()
        .pad_x(12.0)
        .radius(9.0)
        .fill(k.c.surface_float)
        .border(1.0, k.c.border_base)
        .placeholder(t("main.groupNamePlaceholder"))
}

/// Compose every mounted dialog into `layer`. Closed dialogs mount nothing.
#[allow(dead_code)] // consumer: the connection navigator host (not landed).
pub fn build<S: 'static>(
    vm: &NavigatorDialogsVm,
    new_group_edit: Option<EditFn<S>>,
    rename_edit: Option<EditFn<S>>,
    filter_vm: Option<FilterFn<S>>,
    on_action: Option<ActionFn<S>>,
    confirm_dialogs: &[El],
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_report(
        vm,
        new_group_edit,
        rename_edit,
        filter_vm,
        on_action,
        confirm_dialogs,
        dark,
        layer,
        None,
    )
}

pub(crate) fn build_report<S: 'static>(
    vm: &NavigatorDialogsVm,
    new_group_edit: Option<EditFn<S>>,
    rename_edit: Option<EditFn<S>>,
    filter_vm: Option<FilterFn<S>>,
    on_action: Option<ActionFn<S>>,
    confirm_dialogs: &[El],
    dark: bool,
    layer: &mut Vec<El>,
    notice: Option<&str>,
) {
    build_report_with_folder_focus(
        vm,
        new_group_edit,
        rename_edit,
        filter_vm,
        on_action,
        confirm_dialogs,
        dark,
        layer,
        notice,
        None,
        None,
    )
}

pub(super) fn build_report_with_folder_focus<S: 'static>(
    vm: &NavigatorDialogsVm,
    new_group_edit: Option<EditFn<S>>,
    rename_edit: Option<EditFn<S>>,
    filter_vm: Option<FilterFn<S>>,
    on_action: Option<ActionFn<S>>,
    confirm_dialogs: &[El],
    dark: bool,
    layer: &mut Vec<El>,
    notice: Option<&str>,
    new_dismiss: Option<DismissTx<S>>,
    rename_action: Option<RenameActionTx<S>>,
) {
    let mut appearance = kit(dark).clone();
    appearance.c.bg_base = appearance.c.surface_weak;
    appearance.c.bg_icon_button_contrast = appearance.c.bg_accent;
    appearance.c.submit_highlight = appearance.c.bg_accent.alpha(0.0);
    let k = &appearance;

    if vm.new_group_open {
        let name = vm.new_group_name.text.trim().to_owned();
        let mut field = folder_name_field(NEW_GROUP, &vm.new_group_name, k);
        if let Some(edit) = new_group_edit.clone() {
            let accessor = edit.clone();
            field = field.on_edit(move |s: &mut S| accessor(s));
        } else {
            field = field.disabled(true);
        }
        let submit_actions: Vec<NavigatorDialogsAction> = add_group_action(&name)
            .into_iter()
            .chain(std::iter::once(NavigatorDialogsAction::CloseNewGroup))
            .collect();
        let submit = emit_many(&on_action, submit_actions.clone());
        field = field.on_submit(move |s: &mut S, _tx: &mut rune::Tx| submit(s));
        let no_action = None;
        let mut cancel = footer(
            k,
            &format!("{NEW_GROUP}-cancel"),
            t("common.cancel"),
            if new_dismiss.is_some() {
                &no_action
            } else {
                &on_action
            },
            NavigatorDialogsAction::CloseNewGroup,
            false,
        );
        if let Some(dismiss) = new_dismiss.clone() {
            let keyboard_dismiss = dismiss.clone();
            cancel = focused_enter(
                cancel.on_press_tx(move |state: &mut S, tx| dismiss(state, tx)),
                format!("{NEW_GROUP}-cancel"),
                move |state, tx| keyboard_dismiss(state, tx),
            );
        }
        let field = field
            .build(dark)
            .focus_within_ring(1.0, -1.0, k.c.border_focus);
        let dialog = folder_dialog(NEW_GROUP, t("common.newGroup"))
            .child(if let Some(msg) = notice {
                rune::col().w_full().gap(4.0).child(field).child(
                    rune::text(msg.to_owned())
                        .key("navigator-folder-status")
                        .wrap(),
                )
            } else {
                field
            })
            .footer(cancel)
            .footer(footer_actions(
                k,
                &format!("{NEW_GROUP}-ok"),
                t("common.ok"),
                &on_action,
                add_group_action(&name)
                    .into_iter()
                    .chain(std::iter::once(NavigatorDialogsAction::CloseNewGroup))
                    .collect(),
                true,
            ));
        if let Some(dismiss) = new_dismiss.as_ref().cloned() {
            dialog
                .on_close_tx_with_focused_enter(move |state: &mut S, tx| dismiss(state, tx))
                .build(k, layer);
        } else {
            let close = emit(&on_action, NavigatorDialogsAction::CloseNewGroup);
            dialog
                .on_close_tx_with_focused_enter(move |state, _tx| close(state))
                .build(k, layer);
        }
    }

    if let Some(old) = vm.renaming_group.as_ref() {
        let new = vm.rename_value.text.trim().to_owned();
        let old = old.clone();
        let mut field = folder_name_field(RENAME_GROUP, &vm.rename_value, k);
        if let Some(edit) = rename_edit.clone() {
            let accessor = edit.clone();
            field = field.on_edit(move |s: &mut S| accessor(s));
        } else {
            field = field.disabled(true);
        }
        let callback = on_action.clone();
        let dispatch = move |state: &mut S, tx: &mut Tx, action| {
            if let Some(handler) = &rename_action {
                handler(state, tx, action);
            } else if let Some(handler) = &callback {
                handler(state, action);
            }
        };
        let change = rename_group_action(&old, &new);
        let submit = {
            let dispatch = dispatch.clone();
            move |state: &mut S, tx: &mut Tx| {
                if let Some(action) = &change {
                    dispatch(state, tx, action.clone());
                }
                dispatch(state, tx, NavigatorDialogsAction::CloseRename);
            }
        };
        field = field.on_submit(submit.clone());
        let close = move |state: &mut S, tx: &mut Tx| {
            dispatch(state, tx, NavigatorDialogsAction::CloseRename);
        };
        let field = field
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

    if vm.object_filter.open {
        let mut dialog = ObjectFilterDialog::new(&vm.object_filter);
        if let Some(vm_edit) = filter_vm {
            dialog = dialog.on_vm(move |s: &mut S| vm_edit(s));
        }
        if let Some(callback) = on_action.clone() {
            dialog = dialog.on_action(move |s: &mut S, action| match action {
                ObjectFilterAction::Close => callback(s, NavigatorDialogsAction::CloseObjectFilter),
                ObjectFilterAction::Save(prefs) => {
                    callback(s, NavigatorDialogsAction::SaveObjectFilter(prefs))
                }
                // ToggleHide edits the VM's own slice; the host applies it.
                ObjectFilterAction::ToggleHide(_) => {}
            });
        }
        dialog.build(dark, layer);
    }

    for dialog in confirm_dialogs {
        layer.push(dialog.clone());
    }
}

/// React: `if (name.trim()) void addGroup(name.trim())` — empty names only close.
fn add_group_action(name: &str) -> Option<NavigatorDialogsAction> {
    if name.is_empty() {
        None
    } else {
        Some(NavigatorDialogsAction::AddGroup(name.to_owned()))
    }
}

/// React: the gate is `renamingGroup !== null && renameValue.trim()` — a
/// rename in progress with an empty old name (`Some("")`) still fires.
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
