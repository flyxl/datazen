//! The Grant Privileges dialog: user/database inputs, privilege checkboxes and
//! host-injected grant/cancel actions. No IPC or async lives here.

use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{col, row, text, El, TextEdit};
use rune_kit::Button;

use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::toggle::Checkbox;

use super::model::{PrivilegeAction, PrivilegeHostPort};

/// React `GrantDialog`'s local state.
#[derive(Clone, Debug)]
pub struct GrantDialogVm {
    pub username: TextEdit,
    pub database: TextEdit,
    pub selected: BTreeSet<String>,
    pub submitting: bool,
    pub error: Option<String>,
}

impl Default for GrantDialogVm {
    fn default() -> Self {
        Self {
            username: TextEdit::new(String::new()),
            database: TextEdit::new(String::new()),
            selected: BTreeSet::new(),
            submitting: false,
            error: None,
        }
    }
}

pub fn grant_dialog<S: 'static>(
    vm: &GrantDialogVm,
    options: &[datazen_ui_api::native_navigator_objects::PrivilegeGroup],
    users: &[String],
    dark: bool,
    host: &PrivilegeHostPort<S>,
    username_edit: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>>,
    database_edit: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>>,
) -> El {
    let k = kit(dark);
    let mut user_field = TextField::new("priv-grant-user", &vm.username)
        .height(32.0)
        .pad_x(10.0)
        .fill(k.c.surface_weak)
        .border(1.0, k.c.border_base)
        .radius(4.0)
        .placeholder(t("privileges.userPlaceholder"));
    if let Some(accessor) = username_edit.clone() {
        user_field = user_field.on_edit(rune::edit_access(move |s: &mut S| accessor(s)));
    }
    let mut db_field = TextField::new("priv-grant-database", &vm.database)
        .height(32.0)
        .pad_x(10.0)
        .fill(k.c.surface_weak)
        .border(1.0, k.c.border_base)
        .radius(4.0)
        .placeholder(t("privileges.dbPlaceholder"));
    if let Some(accessor) = database_edit.clone() {
        db_field = db_field.on_edit(rune::edit_access(move |s: &mut S| accessor(s)));
    }

    let mut root = col()
        .key("priv-grant-form")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(t("privileges.targetUser"))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                )
                .child(user_field.build(dark))
                .child(
                    row()
                        .key("priv-grant-users")
                        .label(users.join(","))
                        .a11y_hidden(),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(t("privileges.targetDatabase"))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                )
                .child(db_field.build(dark)),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text(t("privileges.selectPrivileges"))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                )
                .child(row().grow(1.0))
                .child(text_button(
                    "priv-grant-select-all",
                    t("common.selectAll").to_owned(),
                    dark,
                    host,
                    |_| PrivilegeAction::SelectAllPrivileges,
                ))
                .child(text_button(
                    "priv-grant-deselect-all",
                    t("common.deselectAll").to_owned(),
                    dark,
                    host,
                    |_| PrivilegeAction::DeselectAllPrivileges,
                )),
        );

    // The privilege grid is a true checkbox list; toggles are host actions so
    // the dialog never owns the persisted selection.
    let mut grid = col().key("priv-grant-privileges").w_full().gap(6.0);
    for group in options {
        if !group.label.is_empty() {
            grid = grid.child(
                text(group.label.to_uppercase())
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            );
        }
        for group in group.privileges.chunks(3) {
            let mut line = row().w_full().gap(6.0);
            for privilege in group {
                let mut checkbox = Checkbox::new(
                    format!("priv-grant-option-{privilege}"),
                    vm.selected.contains(privilege),
                )
                .label(privilege.clone());
                if let Some(on_action) = host.on_action.clone() {
                    let privilege = privilege.clone();
                    checkbox = checkbox.on_toggle(move |s: &mut S| {
                        on_action(s, PrivilegeAction::ToggleGrantPrivilege(privilege.clone()));
                    });
                }
                line = line.child(row().grow(1.0).min_w(0.0).child(checkbox.build(k)));
            }
            for _ in group.len()..3 {
                line = line.child(row().grow(1.0).min_w(0.0));
            }
            grid = grid.child(line);
        }
    }
    root = root.child(grid);

    if let Some(error) = &vm.error {
        root = root.child(
            text(error.clone())
                .key("priv-grant-error")
                .font(k.ty.text_xsmall)
                .color(k.c.danger.fg),
        );
    }

    let can_grant =
        !vm.username.text.trim().is_empty() && !vm.selected.is_empty() && !vm.submitting;
    let grant = Button::new(t("privileges.grant"))
        .variant(rune_kit::ButtonVariant::Submit)
        .control_size(rune_kit::ControlSize::Small)
        .disabled(!can_grant);
    if let Some(on_action) = host.on_action.clone() {
        let (username, database, selected) = (
            vm.username.text.trim().to_owned(),
            vm.database.text.trim().to_owned(),
            vm.selected.iter().cloned().collect::<Vec<_>>(),
        );
        let request = move |s: &mut S, tx: &mut rune::Tx| {
            on_action(
                s,
                PrivilegeAction::Grant {
                    username: username.clone(),
                    database: database.clone(),
                    privileges: selected.clone(),
                },
            );
            tx.focus("confirm-dialog-close", tx.by_keys());
        };
        let grant = grant
            .on_press_tx(request.clone())
            .build(k)
            .key("priv-grant-submit");
        let grant = crate::ui::dialog::focused_enter(grant, "priv-grant-submit".into(), request);
        return root.child(footer(host, dark, grant));
    }
    root.child(footer(host, dark, grant.build(k).key("priv-grant-submit")))
}

fn footer<S: 'static>(host: &PrivilegeHostPort<S>, dark: bool, grant: El) -> El {
    let k = kit(dark);
    let mut cancel = Button::new(t("common.cancel"))
        .variant(rune_kit::ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small);
    if let Some(on_action) = host.on_action.clone() {
        let close = move |s: &mut S, tx: &mut rune::Tx| {
            on_action(s, PrivilegeAction::CloseGrantDialog);
            tx.return_focus("priv-grant-open", tx.by_keys());
        };
        cancel = cancel.on_press_tx(close.clone());
        let cancel = crate::ui::dialog::focused_enter(
            cancel.build(k).key("priv-grant-cancel"),
            "priv-grant-cancel".into(),
            close,
        );
        return row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(cancel)
            .child(grant);
    }
    row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .child(cancel.build(k).key("priv-grant-cancel"))
        .child(grant)
}

fn text_button<S: 'static, F: Fn(&mut S) -> PrivilegeAction + 'static>(
    key: &str,
    label: String,
    dark: bool,
    host: &PrivilegeHostPort<S>,
    action: F,
) -> El {
    let k = kit(dark);
    let mut el = row()
        .key(key)
        .label(label.clone())
        .focusable(true)
        .child(text(label).font(k.ty.text_xsmall).color(k.c.text_accent));
    if let Some(on_action) = host.on_action.clone() {
        el = el.on_press(move |s: &mut S| {
            let requested = action(s);
            on_action(s, requested);
        });
    }
    el
}
