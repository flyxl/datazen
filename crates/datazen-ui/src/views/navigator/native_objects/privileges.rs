//! Database-scoped privilege catalog backed by the connected driver's read command.
use std::rc::Rc;

use datazen_ui_api::{
    native_navigator_objects::{Attachment, Operation, Pending, Reply},
    TabKind,
};
use rune::{col, text, El, TextEdit, Tx};

use super::{begin, receive, WORKER_STOPPED};
use crate::{
    hooks::confirm_dialog::{ConfirmDialogState, ConfirmOptionsVm},
    i18n::t,
    state_def::AppState,
    ui::{
        confirm_dialog::{ConfirmDialog, ConfirmKind},
        dialog::Dialog,
    },
    views::privilege_view::{
        grant_dialog, privilege_view, GrantDialogVm, PrivilegeAction, PrivilegeGrantVm,
        PrivilegeHostPort, PrivilegeVm, ViewMode,
    },
};

pub(super) struct Panel {
    pub tab: u32,
    owner: Attachment,
    vm: PrivilegeVm,
    request: Option<Pending>,
    confirm: ConfirmDialogState,
    reviewed: Option<Operation>,
    grant_refocus: bool,
}

fn owner(state: &AppState) -> Option<&Attachment> {
    let owner = state.navigator_objects.current(state)?;
    if !owner.privileges {
        return None;
    }
    let database = owner.default_database.as_ref()?;
    let selected = state
        .navigator_search_database
        .as_ref()
        .filter(|(generation, _)| *generation == owner.generation);
    selected
        .is_none_or(|(_, name)| name == database)
        .then_some(owner)
}

pub(crate) fn available(state: &AppState) -> bool {
    owner(state).is_some()
}

pub(crate) fn open(state: &mut AppState) {
    let Some(owner) = owner(state).cloned() else {
        return;
    };
    if let Some(panel) = state.navigator_objects.privileges.as_ref() {
        let tab = panel.tab;
        if panel.owner == owner && state.select_tab(tab) {
            return;
        }
        state.close_tab_now(tab);
    }
    let Some(tab) = state.tabs.open(TabKind::Object, t("privileges.title")) else {
        return;
    };
    state.navigator_objects.grant = GrantDialogVm::default();
    state.navigator_objects.privileges = Some(Panel {
        tab,
        vm: PrivilegeVm {
            database: owner.default_database.clone(),
            read_only: true,
            supports_drop_user: owner.drop_privilege_role,
            revoke_table_privilege: owner.revoke_table_privilege,
            ..Default::default()
        },
        owner,
        request: None,
        confirm: ConfirmDialogState::default(),
        reviewed: None,
        grant_refocus: false,
    });
    state.select_tab(tab);
    load(state);
}

fn load(state: &mut AppState) {
    let Some(panel) = state.navigator_objects.privileges.as_ref() else {
        return;
    };
    if panel.request.is_some() {
        return;
    }
    let Some(database) = panel.vm.database.clone() else {
        return;
    };
    let request = begin(state, Operation::Privileges { database });
    if let Some(panel) = state.navigator_objects.privileges.as_mut() {
        panel.vm.loading = request.is_ok();
        panel.vm.error = request.as_ref().err().cloned();
        panel.request = request.ok();
    }
}

pub(super) fn pending(panel: &Panel) -> bool {
    panel.request.is_some()
}

pub(super) fn poll(state: &mut AppState) -> bool {
    let Some(panel) = state.navigator_objects.privileges.as_mut() else {
        return false;
    };
    let Some(reply) = panel.request.as_ref().and_then(receive) else {
        return false;
    };
    panel.request = None;
    panel.vm.loading = false;
    let granting = state.navigator_objects.grant.submitting;
    let mutating = std::mem::take(&mut panel.vm.running);
    state.navigator_objects.grant.submitting = false;
    match reply {
        Ok(Reply::Privileges(grants)) => {
            panel.vm.grants = grants
                .into_iter()
                .map(|grant| PrivilegeGrantVm {
                    grantee: grant.grantee,
                    object_schema: grant.object_schema,
                    object_name: grant.object_name,
                    privilege: grant.privilege,
                })
                .collect();
            panel.vm.reset_expansion();
        }
        Ok(Reply::PrivilegesGranted) if granting => {
            panel.vm.show_grant = false;
            panel.grant_refocus = true;
            load(state);
        }
        Ok(Reply::PrivilegeRevoked | Reply::PrivilegeRoleDropped) if mutating => load(state),
        Err(error) if mutating => panel.vm.action_error = Some(error),
        Err(error) if granting => state.navigator_objects.grant.error = Some(error),
        Err(error) => panel.vm.error = Some(error),
        _ => panel.vm.error = Some(WORKER_STOPPED.into()),
    }
    true
}

fn active_panel(state: &AppState) -> Option<&Panel> {
    let panel = state.navigator_objects.privileges.as_ref()?;
    (state.tabs.selected()?.id == panel.tab
        && state.navigator_objects.current(state) == Some(&panel.owner))
    .then_some(panel)
}

fn action(state: &mut AppState, tab: u32, action: PrivilegeAction) {
    if !active_panel(state).is_some_and(|panel| panel.tab == tab) {
        return;
    }
    if action == PrivilegeAction::Load {
        load(state);
        return;
    }
    let Some(panel) = state.navigator_objects.privileges.as_mut() else {
        return;
    };
    let grant = &mut state.navigator_objects.grant;
    match action {
        PrivilegeAction::SetViewMode(mode) if mode != panel.vm.view_mode => {
            panel.vm.view_mode = mode;
            panel.vm.reset_expansion();
        }
        PrivilegeAction::ToggleNode(key) => {
            if !panel.vm.expanded.remove(&key) {
                panel.vm.expanded.insert(key);
            }
        }
        PrivilegeAction::OpenGrantDialog(user)
            if !panel.owner.grant_options.is_empty() && panel.request.is_none() =>
        {
            *grant = GrantDialogVm {
                username: TextEdit::new(user.unwrap_or_default()),
                database: TextEdit::default(),
                ..Default::default()
            };
            panel.vm.show_grant = true;
        }
        PrivilegeAction::CloseGrantDialog if !grant.submitting => panel.vm.show_grant = false,
        PrivilegeAction::SelectAllPrivileges if !grant.submitting => {
            grant.selected = panel.owner.grant_privileges().cloned().collect();
        }
        PrivilegeAction::DeselectAllPrivileges if !grant.submitting => grant.selected.clear(),
        PrivilegeAction::ToggleGrantPrivilege(privilege)
            if !grant.submitting
                && panel
                    .owner
                    .grant_privileges()
                    .any(|allowed| allowed == &privilege) =>
        {
            if !grant.selected.remove(&privilege) {
                grant.selected.insert(privilege);
            }
        }
        PrivilegeAction::DismissError => panel.vm.action_error = None,
        PrivilegeAction::DropUser(username)
            if panel.owner.drop_privilege_role
                && panel.vm.view_mode == ViewMode::ByUser
                && panel.request.is_none()
                && !panel.confirm.is_open()
                && panel
                    .vm
                    .grants
                    .iter()
                    .any(|grant| grant.grantee == username) =>
        {
            let Some(database) = panel.vm.database.clone() else {
                return;
            };
            let title = t("privileges.dropUser").to_owned();
            let message = format!(
                "{} {:?}\n{} {:?}\n{}",
                t("privileges.targetUser"),
                username,
                t("privileges.currentDb"),
                database,
                t("privileges.nativeDropRoleScope"),
            );
            panel.confirm.open(ConfirmOptionsVm {
                title: title.clone(),
                message,
                confirm_label: Some(title),
                kind: ConfirmKind::Warning,
                ..Default::default()
            });
            panel.reviewed = Some(Operation::DropPrivilegeRole { database, username });
        }
        PrivilegeAction::RevokeTable(grant)
            if panel.owner.revoke_table_privilege
                && panel.request.is_none()
                && !panel.confirm.is_open()
                && panel.vm.grants.contains(&grant) =>
        {
            let (Some(database), Some(schema)) =
                (panel.vm.database.clone(), grant.object_schema.as_deref())
            else {
                return;
            };
            let object = format!("{database} · {schema:?}.{:?}", grant.object_name);
            let message = t("privileges.confirmRevoke")
                .replace("{privilege}", &grant.privilege)
                .replace("{object}", &object)
                .replace("{user}", &grant.grantee);
            let title = t("privileges.revokePrivilege").to_owned();
            panel.confirm.open(ConfirmOptionsVm {
                title: title.clone(),
                message,
                confirm_label: Some(title),
                kind: ConfirmKind::Warning,
                ..Default::default()
            });
            panel.reviewed = Some(Operation::RevokeTablePrivilege {
                database,
                grant: datazen_ui_api::PrivilegeGrant {
                    grantee: grant.grantee,
                    object_schema: grant.object_schema,
                    object_name: grant.object_name,
                    privilege: grant.privilege,
                },
            });
        }
        PrivilegeAction::Grant {
            username,
            database,
            privileges,
        } if panel.vm.show_grant
            && panel.request.is_none()
            && !panel.confirm.is_open()
            && !privileges.is_empty()
            && !username.is_empty()
            && privileges.iter().all(|item| {
                panel
                    .owner
                    .grant_privileges()
                    .any(|allowed| allowed == item)
            }) =>
        {
            let Some(current) = panel.vm.database.as_deref() else {
                return;
            };
            let database = if database.is_empty() {
                current.to_owned()
            } else {
                database
            };
            if database != current {
                grant.error = Some(t("privileges.nativeCurrentDatabaseOnly").to_owned());
                return;
            }
            grant.error = None;
            let message = format!(
                "{} {:?}\n{} {:?}\n{} {}\n{}",
                t("privileges.targetUser"),
                username,
                t("privileges.currentDb"),
                database,
                t("privileges.selectPrivileges"),
                privileges.join(", "),
                t("privileges.nativeGrantTableScope"),
            );
            panel.confirm.open(ConfirmOptionsVm {
                title: t("common.grantPrivileges").to_owned(),
                message,
                confirm_label: Some(t("privileges.grant").to_owned()),
                kind: ConfirmKind::Warning,
                ..Default::default()
            });
            panel.reviewed = Some(Operation::GrantPrivileges {
                database,
                username,
                privileges,
                grant_option: false,
            });
        }
        _ => {}
    }
}

pub(crate) fn confirmation_active(state: &AppState) -> bool {
    active_panel(state).is_some_and(|panel| panel.confirm.is_open())
}

pub(crate) fn grant_form_active(state: &AppState) -> bool {
    active_panel(state).is_some_and(|panel| panel.vm.show_grant)
}

pub(crate) fn restore_focus(state: &mut AppState, tx: &mut Tx) {
    let Some(panel) = state.navigator_objects.privileges.as_mut() else {
        return;
    };
    if std::mem::take(&mut panel.grant_refocus)
        && state.tabs.selected().is_some_and(|tab| tab.id == panel.tab)
    {
        tx.return_focus("priv-grant-open", tx.by_keys());
    }
}

fn host(tab: u32) -> PrivilegeHostPort<AppState> {
    PrivilegeHostPort {
        on_action: Some(Rc::new(move |state, event| {
            crate::i18n::with_language(state.builtin_language(), || action(state, tab, event));
        })),
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(panel) = active_panel(state) else {
        return;
    };
    let tab = panel.tab;
    if let Some(options) = &panel.confirm.pending {
        let id = panel.confirm.pending_id;
        let return_target = match &panel.reviewed {
            Some(Operation::GrantPrivileges { .. }) => "priv-grant-submit".to_owned(),
            Some(Operation::RevokeTablePrivilege { grant, .. }) => format!(
                "priv-revoke-{}-{}-{}-{}",
                grant.grantee,
                grant.object_schema.as_deref().unwrap_or_default(),
                grant.object_name,
                grant.privilege,
            ),
            Some(Operation::DropPrivilegeRole { username, .. }) => {
                format!("priv-drop-user-{username}")
            }
            _ => "priv-refresh".into(),
        };
        ConfirmDialog::new("confirm-dialog", &options.title, &options.message)
            .kind(options.kind)
            .desktop_warning_style()
            .confirm_label(
                options
                    .confirm_label
                    .as_deref()
                    .unwrap_or_else(|| t("common.confirm")),
            )
            .on_cancel_tx(move |state, tx| {
                resolve(state, tab, id, false);
                tx.return_focus(return_target.clone(), tx.by_keys() || tx.focus_visible());
            })
            .on_confirm_tx(move |state, tx| {
                let focus = if grant_form_active(state) {
                    "priv-grant-user"
                } else {
                    "priv-refresh"
                };
                resolve(state, tab, id, true);
                tx.return_focus(focus, tx.by_keys() || tx.focus_visible());
            })
            .build(dark, layer);
    } else if panel.vm.show_grant {
        let form = grant_dialog(
            &state.navigator_objects.grant,
            &panel.owner.grant_options,
            &panel.vm.unique_grantees(),
            dark,
            &host(tab),
            Some(Rc::new(|state| &mut state.navigator_objects.grant.username)),
            Some(Rc::new(|state| &mut state.navigator_objects.grant.database)),
        );
        Dialog::new("priv-grant-dialog", t("common.grantPrivileges"))
            .open(true)
            .width(420.0)
            .fit()
            .body_max_height(400.0)
            .header_pad((16.0, 12.0))
            .body_pad((16.0, 0.0))
            .without_dividers()
            .child(form.pb(16.0))
            .on_close_tx_with_focused_enter(move |state, tx| {
                action(state, tab, PrivilegeAction::CloseGrantDialog);
                if !grant_form_active(state) {
                    tx.return_focus("priv-grant-open", tx.by_keys() || tx.focus_visible());
                }
            })
            .build(crate::ui::kit::kit(dark), layer);
    }
}

fn resolve(state: &mut AppState, tab: u32, id: u64, accepted: bool) {
    if !active_panel(state).is_some_and(|panel| panel.tab == tab) {
        return;
    }
    let Some(panel) = state.navigator_objects.privileges.as_mut() else {
        return;
    };
    if panel.confirm.answer(id, accepted).is_none() {
        return;
    }
    let Some(operation) = panel.reviewed.take() else {
        return;
    };
    if !accepted || panel.request.is_some() {
        return;
    }
    let catalog_change = matches!(
        &operation,
        Operation::RevokeTablePrivilege { .. } | Operation::DropPrivilegeRole { .. }
    );
    let reply = begin(state, operation);
    if let Some(panel) = state.navigator_objects.privileges.as_mut() {
        if catalog_change {
            panel.vm.running = reply.is_ok();
            panel.vm.action_error = reply.as_ref().err().cloned();
        } else {
            state.navigator_objects.grant.submitting = reply.is_ok();
            state.navigator_objects.grant.error = reply.as_ref().err().cloned();
        }
        panel.request = reply.ok();
    }
}

pub(super) fn view(state: &AppState, dark: bool) -> Option<El> {
    let panel = active_panel(state)?;
    let tab = panel.tab;
    let host = host(tab);
    Some(privilege_view(
        &panel.vm,
        None,
        &panel.owner.grant_options,
        dark,
        &host,
        None,
        None,
        None,
    ))
}
