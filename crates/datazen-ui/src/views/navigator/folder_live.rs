//! Stock logical folders. A displayed label is never an identity or a path.
use super::navigator_dialogs::{self, NavigatorDialogsAction as Action, NavigatorDialogsVm};
use crate::{i18n::t, types::Section, ui::{kit::kit, menu::{context_menu, Item}}, AppState};
use datazen_ui_api::{native_connection_folders::*, ConnectionProfile};
use rune::{el, El, PointerPress, TextEdit};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct FolderUi {
    pub(crate) view: Option<NativeFolderView>,
    vm: NavigatorDialogsVm,
    token: Option<String>,
    menu: Option<(String, PointerPress, u64)>,
    serial: u64,
    owner: Option<(Section, Option<String>)>,
    error: bool,
    // Legacy composer emits Submit followed by Close unconditionally.
    // A failed submit must consume that paired close, not the user's Cancel.
    ignore_paired_close: bool,
}

fn owned(state: &AppState) -> bool {
    matches!(state.active, Section::Connections | Section::Workspace) &&
        !state.connection_dialog_open && !state.import_dialog_open
}

fn owner_current(state: &AppState) -> bool {
    owned(state) && state.native_folders.owner.as_ref().is_some_and(|(section, connection)| {
        *section == state.active && *connection == state.desktop_connection
    })
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.native_folders.owner.is_some() && !owner_current(state) {
        close(state);
        return true;
    }
    false
}

pub(crate) fn blocks_keys(state: &AppState) -> bool {
    owner_current(state) && (state.native_folders.token.is_some() || state.native_folders.menu.is_some())
}

pub(crate) fn refresh(state: &mut AppState) {
    let next = state.desktop.native_connection_folders().and_then(|p| p.snapshot().ok());
    if next != state.native_folders.view && state.native_folders.menu.is_some() { close(state); }
    state.native_folders.view = next;
}

pub(crate) fn row_key(name: &str) -> String {
    use std::fmt::Write;
    let mut key = String::from("nav-folder-");
    for b in name.bytes() { write!(key, "{b:02x}").unwrap(); }
    key
}

pub(crate) fn group_rows(state: &AppState, rows: Vec<ConnectionProfile>, filter: &str)
    -> (Vec<(String,Vec<ConnectionProfile>)>, Vec<ConnectionProfile>) {
    let Some(view) = &state.native_folders.view else { return (Vec::new(), rows); };
    use std::collections::HashMap;
    let members: HashMap<_, _> = view.memberships.iter().map(|(id,g)| (id.as_str(),g.as_str())).collect();
    let mut groups = Vec::<(String,Vec<ConnectionProfile>)>::new();
    let mut indices = HashMap::new();
    for name in &view.names {
        if !name.is_empty() && !indices.contains_key(name.as_str()) {
            indices.insert(name.as_str(),groups.len());
            groups.push((name.clone(),Vec::new()));
        }
    }
    let mut ungrouped = Vec::new();
    for row in rows {
        if let Some(&i) = members.get(row.id.as_str()).and_then(|g| indices.get(g)) {
            groups[i].1.push(row);
        } else { ungrouped.push(row); }
    }
    groups.retain(|(name, rows)| filter.is_empty() || !rows.is_empty() || name.to_lowercase().contains(filter));
    (groups,ungrouped)
}

pub(crate) fn show_menu(state: &mut AppState, name: &str, point: PointerPress) {
    if !owned(state) || state.native_folders.token.is_some() ||
        !state.native_folders.view.as_ref().is_some_and(|v| v.names.iter().any(|n| n == name)) { return; }
    state.native_folders.owner = Some((state.active, state.desktop_connection.clone()));
    state.native_folders.serial = state.native_folders.serial.wrapping_add(1);
    state.native_folders.menu = Some((name.to_owned(), point, state.native_folders.serial));
}

pub(crate) fn open_new(s: &mut AppState) { open(s, NativeFolderIntent::Create) }

fn open(s: &mut AppState, intent: NativeFolderIntent) {
    retire_stale(s);
    if !owned(s) || s.native_folders.token.is_some() { return; }
    s.native_folders.menu = None;
    s.native_folders.owner = None;
    let Some(port) = s.desktop.native_connection_folders() else { return };
    let Ok(draft) = port.begin(intent.clone()) else { refresh(s); return };
    if s.native_folders.view.as_ref() != Some(&draft.view) {
        port.cancel(&draft.token);
        s.native_folders.view = Some(draft.view);
        return;
    }
    let f = &mut s.native_folders;
    f.owner = Some((s.active, s.desktop_connection.clone()));
    f.token = Some(draft.token);
    f.error = false;
    f.ignore_paired_close = false;
    f.vm = Default::default();
    match intent {
        NativeFolderIntent::Create => f.vm.new_group_open = true,
        NativeFolderIntent::Rename { from } => {
            f.vm.rename_value = TextEdit::new(from.clone()); f.vm.renaming_group = Some(from);
        }
    }
}

fn close(s: &mut AppState) {
    let f = &mut s.native_folders;
    if let (Some(token), Some(p)) = (f.token.take(),s.desktop.native_connection_folders()) { p.cancel(&token); }
    f.owner = None; f.menu = None;
    f.vm = Default::default(); f.error = false; f.ignore_paired_close = false;
}

fn action(s:&mut AppState, event:Action, token:&str) {
    if !owner_current(s) || s.native_folders.token.as_deref() != Some(token) { return; }
    let next_name = match event {
        Action::AddGroup(name) if s.native_folders.vm.new_group_open => name,
        Action::RenameGroup{old,new} if s.native_folders.vm.renaming_group.as_deref() == Some(old.as_str()) => new,
        Action::CloseNewGroup | Action::CloseRename => {
            if std::mem::take(&mut s.native_folders.ignore_paired_close) { return; }
            close(s); return;
        }
        _ => return,
    };
    let result = s.desktop.native_connection_folders().and_then(|p| p.submit(token, &next_name).ok());
    match result {
        Some(NativeFolderOutcome::Applied | NativeFolderOutcome::Unchanged) => { close(s); refresh(s); }
        _ => { s.native_folders.error = true; s.native_folders.ignore_paired_close = true; }
    }
}

pub(crate) fn mount(s:&AppState, dark:bool, layer:&mut Vec<El>) {
    if !owner_current(s) { return; }
    if let Some((name,point,serial)) = &s.native_folders.menu {
        let target = name.clone();
        let serial = *serial;
        let _ = context_menu::<AppState>("navigator-folder-context", el().size(0.0,0.0).a11y_hidden(), Some(*point))
            .item(Item::new(t("main.ctx.newGroup")).on_select(move |s| {
                if owner_current(s) && s.native_folders.menu.as_ref().is_some_and(|m| m.2 == serial) { open_new(s); }
            }))
            .item(Item::new(t("main.ctx.renameGroup")).on_select(move |s| {
                if owner_current(s) && s.native_folders.menu.as_ref().is_some_and(|m| m.2 == serial) {
                    open(s, NativeFolderIntent::Rename { from: target.clone() });
                }
            }))
            .on_close(move |s| { if s.native_folders.menu.as_ref().is_some_and(|m| m.2 == serial) { close(s); } })
            .build(kit(dark),layer);
    } else if let Some(token) = &s.native_folders.token {
        let token = token.clone();
        navigator_dialogs::build_report(&s.native_folders.vm,
            Some(Rc::new(|s: &mut AppState| &mut s.native_folders.vm.new_group_name)),
            Some(Rc::new(|s: &mut AppState| &mut s.native_folders.vm.rename_value)), None,
            Some(Rc::new(move |s,event| action(s,event,&token))), &[], dark, layer,
            s.native_folders.error.then(|| t("navigator.folder.changed")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_draft_owner_change_retires_input_and_rejects_old_callback() {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.desktop_connection = Some("current-id".into());
        state.native_folders.owner = Some((state.active, state.desktop_connection.clone()));
        state.native_folders.token = Some("opened".into());
        state.native_folders.vm.new_group_open = true;
        assert!(blocks_keys(&state));

        state.desktop_connection = Some("other-id".into());
        assert!(!blocks_keys(&state));
        action(&mut state, Action::AddGroup("stale".into()), "opened");
        assert!(!state.native_folders.error);
        assert!(retire_stale(&mut state));
        assert!(!state.native_folders.vm.new_group_open);
        assert!(state.native_folders.token.is_none());
        assert!(!retire_stale(&mut state));
    }
}
