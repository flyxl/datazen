use super::navigator_dialogs::{self, NavigatorDialogsAction as Action, NavigatorDialogsVm};
use crate::ui::confirm_dialog::ConfirmDialog;
use crate::{
    i18n::t,
    types::Section,
    ui::{
        kit::kit,
        menu::{context_menu, Item},
    },
    AppState,
};
use datazen_ui_api::{native_connection_folders::*, ConnectionProfile};
use rune::{el, El, PointerPress, Tx};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct FolderUi {
    pub(crate) view: Option<NativeFolderView>,
    vm: NavigatorDialogsVm,
    token: Option<String>,
    delete: Option<DeleteReview>,
    menu: Option<(MenuTarget, PointerPress, u64)>,
    ungrouped_opener: Option<UngroupedOpener>,
    serial: u64,
    owner: Option<(Section, Option<String>)>,
    error: bool,
    ignore_paired_close: bool,
}

const UNGROUPED_ROW: &str = "nav-group-all";
const DELETE_DIALOG: &str = "navigator-delete-group-dialog";

struct DeleteReview {
    group: String,
    ring: bool,
}

enum MenuTarget {
    Named(String),
    Ungrouped(UngroupedOpener),
}

#[derive(Clone)]
struct UngroupedOpener {
    section: Section,
    connection: Option<String>,
    session_generation: Option<u32>,
    inventory: Rc<()>,
    ring: bool,
}

impl UngroupedOpener {
    fn current(&self, state: &AppState) -> bool {
        show_ungrouped(state)
            && self.section == state.active
            && self.connection == state.connection.desktop_connection
            && self.session_generation == state.connection.navigator_value_search_session_generation
            && Rc::ptr_eq(
                &self.inventory,
                &state.connection.navigator_saved_delete.inventory_revision(),
            )
    }
}

fn show_ungrouped(state: &AppState) -> bool {
    owned(state)
        && state.connection.native_folders.view.is_some()
        && state.connection.connect_loading.is_none()
        && state.connection.navigator_filter.text.trim().is_empty()
}

fn owned(state: &AppState) -> bool {
    matches!(state.active, Section::Connections | Section::Workspace)
        && !state.connection.connection_dialog_open
        && !state.connection.import_dialog_open
}

fn owner_current(state: &AppState) -> bool {
    owned(state)
        && state
            .connection.native_folders
            .owner
            .as_ref()
            .is_some_and(|(section, connection)| {
                *section == state.active && *connection == state.connection.desktop_connection
            })
        && state
            .connection.native_folders
            .ungrouped_opener
            .as_ref()
            .is_none_or(|origin| origin.current(state))
        && state
            .connection.native_folders
            .menu
            .as_ref()
            .is_none_or(|(target, ..)| match target {
                MenuTarget::Named(_) => true,
                MenuTarget::Ungrouped(origin) => origin.current(state),
            })
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.connection.native_folders.owner.is_some() && !owner_current(state) {
        close(state);
        return true;
    }
    false
}

pub(crate) fn blocks_keys(state: &AppState) -> bool {
    owner_current(state)
        && (state.connection.native_folders.token.is_some() || state.connection.native_folders.menu.is_some())
}

pub(crate) fn refresh(state: &mut AppState) {
    let next = state
        .desktop
        .native_connection_folders()
        .and_then(|p| p.snapshot().ok());
    if next != state.connection.native_folders.view && state.connection.native_folders.menu.is_some() {
        close(state);
    }
    state.connection.native_folders.view = next;
}

pub(crate) fn row_key(name: &str) -> String {
    use std::fmt::Write;
    let mut key = String::from("nav-folder-");
    for b in name.bytes() {
        write!(key, "{b:02x}").unwrap();
    }
    key
}

pub(crate) fn group_rows(
    state: &AppState,
    rows: Vec<ConnectionProfile>,
    filter: &str,
) -> (
    Vec<(String, Vec<ConnectionProfile>)>,
    Vec<ConnectionProfile>,
) {
    let Some(view) = &state.connection.native_folders.view else {
        return (Vec::new(), rows);
    };
    use std::collections::HashMap;
    let members: HashMap<_, _> = view
        .memberships
        .iter()
        .map(|(id, g)| (id.as_str(), g.as_str()))
        .collect();
    let mut groups = Vec::<(String, Vec<ConnectionProfile>)>::new();
    let mut indices = HashMap::new();
    for name in &view.names {
        if !name.is_empty() && !indices.contains_key(name.as_str()) {
            indices.insert(name.as_str(), groups.len());
            groups.push((name.clone(), Vec::new()));
        }
    }
    let mut ungrouped = Vec::new();
    for row in rows {
        if let Some(&i) = members.get(row.id.as_str()).and_then(|g| indices.get(g)) {
            groups[i].1.push(row);
        } else {
            ungrouped.push(row);
        }
    }
    groups.retain(|(name, rows)| {
        filter.is_empty() || !rows.is_empty() || name.to_lowercase().contains(filter)
    });
    (groups, ungrouped)
}

pub(crate) fn show_menu(state: &mut AppState, name: &str, point: PointerPress) {
    if !owned(state)
        || state.connection.native_folders.token.is_some()
        || !state
            .connection.native_folders
            .view
            .as_ref()
            .is_some_and(|v| v.names.iter().any(|n| n == name))
    {
        return;
    }
    state.connection.native_folders.owner = Some((state.active, state.connection.desktop_connection.clone()));
    state.connection.native_folders.serial = state.connection.native_folders.serial.wrapping_add(1);
    state.connection.native_folders.menu = Some((
        MenuTarget::Named(name.to_owned()),
        point,
        state.connection.native_folders.serial,
    ));
}

pub(crate) fn bind_ungrouped_menu(row: El, state: &AppState) -> El {
    if !show_ungrouped(state) {
        return row;
    }
    let shown = UngroupedOpener {
        section: state.active,
        connection: state.connection.desktop_connection.clone(),
        session_generation: state.connection.navigator_value_search_session_generation,
        inventory: state.connection.navigator_saved_delete.inventory_revision(),
        ring: false,
    };
    row.on_secondary_press(move |state: &mut AppState, point, tx| {
        if !shown.current(state) || state.connection.native_folders.token.is_some() {
            return;
        }
        let Some(serial) = state.connection.native_folders.serial.checked_add(1) else {
            return;
        };
        state.connection.native_folders.serial = serial;
        state.connection.native_folders.owner = Some((state.active, state.connection.desktop_connection.clone()));
        let mut opener = shown.clone();
        opener.ring = tx.by_keys() || tx.focus_visible();
        state.connection.native_folders.menu = Some((MenuTarget::Ungrouped(opener), point, serial));
    })
}

pub(crate) fn open_new(s: &mut AppState) {
    open(s, NativeFolderIntent::Create)
}

fn open(s: &mut AppState, intent: NativeFolderIntent) {
    begin(s, intent, false);
}

fn begin(s: &mut AppState, intent: NativeFolderIntent, ring: bool) {
    retire_stale(s);
    if !owned(s) || s.connection.native_folders.token.is_some() {
        return;
    }
    s.connection.native_folders.menu = None;
    s.connection.native_folders.owner = None;
    s.connection.native_folders.ungrouped_opener = None;
    let Some(port) = s.desktop.native_connection_folders() else {
        return;
    };
    let Ok(draft) = port.begin(intent.clone()) else {
        if matches!(intent, NativeFolderIntent::Delete { .. }) {
            s.connection.desktop_error = Some(t("navigator.folder.changed").into());
        }
        refresh(s);
        return;
    };
    if !s.connection.native_folders.view.as_ref().is_some_and(|view| {
        view.names == draft.view.names
            && view.memberships == draft.view.memberships
            && view.deletable_names == draft.view.deletable_names
    }) {
        port.cancel(&draft.token);
        s.connection.native_folders.view = Some(draft.view);
        if matches!(intent, NativeFolderIntent::Delete { .. }) {
            s.connection.desktop_error = Some(t("navigator.folder.changed").into());
        }
        return;
    }
    let f = &mut s.connection.native_folders;
    f.owner = Some((s.active, s.connection.desktop_connection.clone()));
    f.token = Some(draft.token);
    f.error = false;
    f.ignore_paired_close = false;
    match intent {
        NativeFolderIntent::Create => f.vm.begin_native_folder(None),
        NativeFolderIntent::Rename { from } => f.vm.begin_native_folder(Some(from)),
        NativeFolderIntent::Delete { name } => f.delete = Some(DeleteReview { group: name, ring }),
    }
}

fn close(s: &mut AppState) {
    let f = &mut s.connection.native_folders;
    if let (Some(token), Some(p)) = (f.token.take(), s.desktop.native_connection_folders()) {
        p.cancel(&token);
    }
    f.owner = None;
    f.menu = None;
    f.ungrouped_opener = None;
    f.vm = Default::default();
    f.delete = None;
    f.error = false;
    f.ignore_paired_close = false;
}

fn action(s: &mut AppState, event: Action, token: &str) {
    if !owner_current(s) || s.connection.native_folders.token.as_deref() != Some(token) {
        return;
    }
    if s.connection.native_folders.delete.is_some() {
        return;
    }
    let next_name = match event {
        Action::AddGroup(name) if s.connection.native_folders.vm.new_group_open => name,
        Action::RenameGroup { old, new }
            if s.connection.native_folders.vm.renaming_group.as_deref() == Some(old.as_str()) =>
        {
            new
        }
        Action::CloseNewGroup | Action::CloseRename => {
            if std::mem::take(&mut s.connection.native_folders.ignore_paired_close) {
                return;
            }
            close(s);
            return;
        }
        _ => return,
    };
    let result = s
        .desktop
        .native_connection_folders()
        .and_then(|p| p.submit(token, &next_name).ok());
    match result {
        Some(NativeFolderOutcome::Applied | NativeFolderOutcome::Unchanged) => {
            close(s);
            refresh(s);
        }
        _ => {
            s.connection.native_folders.error = true;
            s.connection.native_folders.ignore_paired_close = true;
        }
    }
}

fn cancel_ungrouped_create(state: &mut AppState, token: &str, tx: &mut Tx) {
    if !owner_current(state)
        || state.connection.native_folders.token.as_deref() != Some(token)
        || !state.connection.native_folders.vm.new_group_open
    {
        return;
    }
    let Some(opener) = state.connection.native_folders.ungrouped_opener.as_ref() else {
        return;
    };
    let ring = opener.ring;
    let focus_still_in_dialog = tx
        .focused()
        .is_none_or(|key| key == "input" || key.starts_with("navigator-new-group-dialog"));
    close(state);
    if focus_still_in_dialog {
        tx.focus(UNGROUPED_ROW, ring || tx.by_keys() || tx.focus_visible());
    }
}

fn rename_with_focus(state: &mut AppState, event: Action, token: &str, tx: &mut Tx) {
    if !owner_current(state) || state.connection.native_folders.token.as_deref() != Some(token) {
        return;
    }
    let name = match &event {
        Action::RenameGroup { new, .. } => new.clone(),
        Action::CloseRename => {
            let Some(name) = state.connection.native_folders.vm.renaming_group.clone() else {
                return;
            };
            name
        }
        _ => return,
    };
    let focus_in_dialog = tx
        .focused()
        .is_none_or(|key| key == "input" || key.starts_with("navigator-rename-group-dialog"));
    action(state, event, token);
    if focus_in_dialog && state.connection.native_folders.token.is_none() {
        tx.focus(row_key(&name), tx.by_keys() || tx.focus_visible());
    }
}

fn resolve_delete(state: &mut AppState, token: &str, confirm: bool, tx: &mut Tx) {
    if !owner_current(state) || state.connection.native_folders.token.as_deref() != Some(token) {
        return;
    }
    let Some(review) = state.connection.native_folders.delete.as_ref() else {
        return;
    };
    let group = review.group.clone();
    let ring = review.ring || tx.by_keys() || tx.focus_visible();
    if confirm {
        if state.connection.native_folders.error {
            return;
        }
        let applied = state
            .desktop
            .native_connection_folders()
            .is_some_and(|port| port.confirm_delete(token) == Ok(NativeFolderOutcome::Applied));
        if !applied {
            state.connection.native_folders.error = true;
            return;
        }
        state.connection.navigator_saved_delete.inventory_reloaded();
    }
    let restore = tx.focused().is_none_or(|key| {
        key.starts_with(DELETE_DIALOG)
            || matches!(key, "confirm-dialog-cancel" | "confirm-dialog-ok")
    });
    close(state);
    refresh(state);
    if restore {
        tx.focus(delete_focus_key(state, &group, confirm), ring);
    }
}

fn delete_focus_key(state: &AppState, group: &str, confirmed: bool) -> String {
    if show_ungrouped(state) {
        if let Some(view) = &state.connection.native_folders.view {
            if !confirmed && view.names.iter().any(|name| name == group) {
                return row_key(group);
            }
            let profiles = state.connection.desktop_connections.clone().unwrap_or_default();
            let (groups, ungrouped) = group_rows(state, profiles, "");
            if !ungrouped.is_empty() {
                return UNGROUPED_ROW.to_owned();
            }
            if let Some((name, _)) = groups.iter().find(|(name, _)| {
                !matches!(
                    name.as_str(),
                    datazen_ui_api::RECENT_GROUP_KEY | datazen_ui_api::PINNED_GROUP_KEY
                )
            }) {
                return row_key(name);
            }
        }
    }
    "navigator-new-group".to_owned()
}

fn mount_delete(s: &AppState, review: &DeleteReview, token: &str, dark: bool, layer: &mut Vec<El>) {
    let name = super::build_flat_rows::deps::groups::format_group_label(&review.group);
    let message = t("main.confirmDeleteGroup").replace("{name}", &name);
    let confirm_token = token.to_owned();
    let cancel_token = token.to_owned();
    let mut dialog =
        ConfirmDialog::<AppState>::new(DELETE_DIALOG, t("main.ctx.deleteGroup"), &message)
            .desktop_warning_style()
            .confirm_label(t("common.delete"))
            .confirm_disabled(s.connection.native_folders.error)
            .on_confirm_tx(move |state, tx| resolve_delete(state, &confirm_token, true, tx))
            .on_cancel_tx(move |state, tx| resolve_delete(state, &cancel_token, false, tx));
    if s.connection.native_folders.error {
        dialog = dialog.description(t("navigator.folder.changed"));
    }
    dialog.build(dark, layer);
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !owner_current(s) {
        return;
    }
    if let Some((target, point, serial)) = &s.connection.native_folders.menu {
        let serial = *serial;
        let ungrouped = match target {
            MenuTarget::Named(_) => None,
            MenuTarget::Ungrouped(opener) => Some(opener.clone()),
        };
        let mut menu = context_menu::<AppState>(
            "navigator-folder-context",
            el().size(0.0, 0.0).a11y_hidden(),
            Some(*point),
        )
        .item(Item::new(t("common.newGroup")).on_select(move |s| {
            if owner_current(s)
                && s.connection.native_folders
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.2 == serial)
            {
                open_new(s);
                if s.connection.native_folders.token.is_some() && s.connection.native_folders.vm.new_group_open {
                    s.connection.native_folders.ungrouped_opener = ungrouped.clone();
                }
            }
        }));
        if let MenuTarget::Named(name) = target {
            let from = name.clone();
            let group = name.clone();
            let deletable = s
                .connection.native_folders
                .view
                .as_ref()
                .is_some_and(|v| v.deletable_names.contains(name));
            menu = menu
                .separator()
                .item(Item::new(t("main.ctx.renameGroup")).on_select(move |s| {
                    if owner_current(s)
                        && s.connection.native_folders
                            .menu
                            .as_ref()
                            .is_some_and(|m| m.2 == serial)
                    {
                        open(s, NativeFolderIntent::Rename { from: from.clone() });
                    }
                }))
                .item(
                    Item::new(t("main.ctx.deleteGroup"))
                        .disabled(!deletable)
                        .on_select_tx(move |s, tx| {
                            if owner_current(s)
                                && s.connection.native_folders
                                    .menu
                                    .as_ref()
                                    .is_some_and(|m| m.2 == serial)
                            {
                                begin(
                                    s,
                                    NativeFolderIntent::Delete {
                                        name: group.clone(),
                                    },
                                    tx.by_keys() || tx.focus_visible(),
                                );
                            }
                        }),
                );
        } else {
            menu = menu.item(Item::new(t("common.newConnection")).on_select(move |s| {
                if !owner_current(s)
                    || s.connection.native_folders.token.is_some()
                    || !s
                        .connection.native_folders
                        .menu
                        .as_ref()
                        .is_some_and(|(target, _, active)| {
                            *active == serial && matches!(target, MenuTarget::Ungrouped(_))
                        })
                {
                    return;
                }
                close(s);
                s.open_connection_dialog();
            }));
        }
        let _ = menu
            .on_close(move |s| {
                if s.connection.native_folders
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.2 == serial)
                {
                    close(s);
                }
            })
            .build(kit(dark), layer);
    } else if let Some(token) = &s.connection.native_folders.token {
        if let Some(review) = &s.connection.native_folders.delete {
            mount_delete(s, review, token, dark, layer);
            return;
        }
        let token = token.clone();
        let dismiss = s.connection.native_folders.ungrouped_opener.as_ref().map(|_| {
            let token = token.clone();
            Rc::new(move |state: &mut AppState, tx: &mut Tx| {
                cancel_ungrouped_create(state, &token, tx)
            }) as navigator_dialogs::DismissTx<AppState>
        });
        let rename_token = token.clone();
        navigator_dialogs::build_folder_dialogs(
            &s.connection.native_folders.vm,
            Rc::new(|s: &mut AppState| &mut s.connection.native_folders.vm.new_group_name),
            Rc::new(|s: &mut AppState| &mut s.connection.native_folders.vm.rename_value),
            Rc::new(move |s, event| action(s, event, &token)),
            Rc::new(move |state, tx, event| rename_with_focus(state, event, &rename_token, tx)),
            dismiss,
            s.connection.native_folders
                .error
                .then(|| t("navigator.folder.changed")),
            dark,
            layer,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_draft_owner_change_retires_input_and_rejects_old_callback() {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.connection.desktop_connection = Some("current-id".into());
        state.connection.native_folders.owner = Some((state.active, state.connection.desktop_connection.clone()));
        state.connection.native_folders.token = Some("opened".into());
        state.connection.native_folders.vm.new_group_open = true;
        assert!(blocks_keys(&state));

        state.connection.desktop_connection = Some("other-id".into());
        assert!(!blocks_keys(&state));
        action(&mut state, Action::AddGroup("stale".into()), "opened");
        assert!(!state.connection.native_folders.error);
        assert!(retire_stale(&mut state));
        assert!(!state.connection.native_folders.vm.new_group_open);
        assert!(state.connection.native_folders.token.is_none());
        assert!(!retire_stale(&mut state));
    }
}

#[cfg(test)]
#[path = "native_folder_opener_tests.rs"]
mod native_folder_opener_tests;
