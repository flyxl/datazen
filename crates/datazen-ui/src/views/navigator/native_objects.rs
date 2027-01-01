use crate::ui::layout::Flexible;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::TryRecvError;

use datazen_ui_api::native_navigator_objects::{
    Attachment, ObjectTarget, Operation, Pending, Reply, Request, SchemaObject,
};
use datazen_ui_api::{Catalog, ObjectKind as SchemaKind, TabKind};
use rune::{El, PointerPress};

use super::build_flat_rows::{inputs::DatabaseObject, BuildFlatRowsParams};
use super::types::NavigatorRow;
use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::{
    kit::kit,
    menu::{context_menu, Item},
};
use crate::views::database_object_view::{
    self, DatabaseObjectVm, ObjectAction, ObjectIdentity, ObjectKind,
};

pub(crate) mod browser;
pub(crate) mod document;
pub(crate) mod privileges;

const WORKER_STOPPED: &str = "The Navigator worker is unavailable.";

#[derive(Default)]
pub(crate) struct NavigatorObjects {
    attachment: Option<Attachment>,
    objects: HashMap<(String, SchemaKind), Vec<SchemaObject>>,
    lists_pending: HashMap<(String, SchemaKind), Pending>,
    counts: BTreeMap<u32, usize>,
    counts_pending: Option<Pending>,
    counts_refresh_requested: bool,
    expanded: HashSet<String>,
    tabs: BTreeMap<u32, ObjectTab>,
    menu: Option<MenuRequest>,
    browser: Option<browser::Browser>,
    document: Option<document::Panel>,
    document_filter: rune::TextEdit,
    document_query: rune::TextEdit,
    document_editor: rune::TextEdit,
    privileges: Option<privileges::Panel>,
    grant: crate::views::privilege_view::GrantDialogVm,
}

struct ObjectTab {
    target: ObjectTarget,
    vm: DatabaseObjectVm,
    pending: Option<Pending>,
}

#[derive(Clone)]
struct MenuRequest {
    lease: Rc<()>,
    attachment: Attachment,
    action: MenuAction,
    point: PointerPress,
}

#[derive(Clone)]
enum MenuAction {
    Copy(ObjectTarget),
    Refresh(String, SchemaKind),
}

impl NavigatorObjects {
    pub(crate) fn current(&self, state: &AppState) -> Option<&Attachment> {
        let attachment = self.attachment.as_ref()?;
        (state.desktop_connection.as_deref() == Some(&attachment.connection)
            && state.navigator_value_search_session_generation == Some(attachment.generation)
            && state.connect_loading.is_none())
        .then_some(attachment)
    }

    fn valid_target(&self, target: &ObjectTarget) -> bool {
        self.objects
            .get(&(target.database.clone(), target.object.kind))
            .is_some_and(|objects| objects.contains(&target.object))
    }

    pub(super) fn count(&self, state: &AppState, database: &str) -> Option<usize> {
        self.current(state)?;
        let index = database.strip_prefix("db")?.parse().ok()?;
        self.counts.get(&index).copied()
    }
}

pub(crate) fn begin(state: &mut AppState, operation: Operation) -> Result<Pending, String> {
    let attachment = state
        .navigator_objects
        .current(state)
        .ok_or("The connection changed before the Navigator request could run.")?
        .clone();
    state.desktop.begin_native_navigator_objects(Request {
        attachment,
        operation,
    })
}

pub(crate) fn refresh_counts(state: &mut AppState) {
    if !state
        .navigator_objects
        .current(state)
        .is_some_and(|attachment| attachment.database_counts)
    {
        return;
    }
    if state.navigator_objects.counts_pending.is_some() {
        state.navigator_objects.counts_refresh_requested = true;
        return;
    }
    state.navigator_objects.counts_pending = begin(state, Operation::DatabaseCounts).ok();
}

pub(crate) fn attach(state: &mut AppState) {
    clear(state);
    state.navigator_objects.attachment = state
        .desktop
        .native_navigator_objects_attachment()
        .filter(|attachment| {
            state.desktop_connection.as_deref() == Some(&attachment.connection)
                && state.navigator_value_search_session_generation == Some(attachment.generation)
        });
    if state.navigator_objects.attachment.is_none() {
        return;
    }
    refresh_counts(state);
    if let Some(database) = state
        .navigator_objects
        .attachment
        .as_ref()
        .and_then(|owner| owner.default_database.as_ref())
        .filter(|name| {
            state.desktop_catalog.as_ref().is_some_and(|catalog| {
                catalog
                    .databases
                    .iter()
                    .any(|database| &database.name == *name)
            })
        })
        .cloned()
    {
        refresh(state, &database, SchemaKind::Trigger);
    }
}

pub(crate) fn clear(state: &mut AppState) {
    super::native_monitor::clear(state);
    super::native_batch_export::clear(state);
    let ids: Vec<_> = state
        .navigator_objects
        .tabs
        .keys()
        .copied()
        .chain(
            state
                .navigator_objects
                .browser
                .as_ref()
                .map(|browser| browser.tab),
        )
        .chain(
            state
                .navigator_objects
                .privileges
                .as_ref()
                .map(|panel| panel.tab),
        )
        .chain(
            state
                .navigator_objects
                .document
                .as_ref()
                .map(|panel| panel.tab),
        )
        .collect();
    state.navigator_objects = NavigatorObjects::default();
    for id in ids {
        state.tabs.close(id);
    }
}

pub(crate) fn close_tab(state: &mut AppState, id: u32) {
    state.navigator_objects.tabs.remove(&id);
    if state
        .navigator_objects
        .document
        .as_ref()
        .is_some_and(|panel| panel.tab == id)
    {
        state.navigator_objects.document = None;
    }
    if state
        .navigator_objects
        .privileges
        .as_ref()
        .is_some_and(|panel| panel.tab == id)
    {
        state.navigator_objects.privileges = None;
    }
    if state
        .navigator_objects
        .browser
        .as_ref()
        .is_some_and(|browser| browser.tab == id)
    {
        state.navigator_objects.browser = None;
    }
}

pub(crate) fn tab_connection(state: &AppState, id: u32) -> Option<&str> {
    let owns_tab = state.navigator_objects.tabs.contains_key(&id)
        || state
            .navigator_objects
            .browser
            .as_ref()
            .is_some_and(|panel| panel.tab == id)
        || state
            .navigator_objects
            .document
            .as_ref()
            .is_some_and(|panel| panel.tab == id)
        || state
            .navigator_objects
            .privileges
            .as_ref()
            .is_some_and(|panel| panel.tab == id);
    owns_tab
        .then(|| {
            state
                .navigator_objects
                .attachment
                .as_ref()
                .map(|attachment| attachment.connection.as_str())
        })
        .flatten()
}

fn refresh(state: &mut AppState, database: &str, kind: SchemaKind) {
    let key = (database.to_owned(), kind);
    if state.navigator_objects.lists_pending.contains_key(&key)
        || !state
            .navigator_objects
            .current(state)
            .is_some_and(|attachment| {
                attachment.object_kinds.contains(&kind)
                    && attachment.object_databases.iter().any(|db| db == database)
            })
    {
        return;
    }
    if let Ok(pending) = begin(
        state,
        Operation::List {
            database: database.to_owned(),
            kind,
        },
    ) {
        state.navigator_objects.lists_pending.insert(key, pending);
    }
}

pub(crate) fn receive(pending: &Pending) -> Option<Result<Reply, String>> {
    match pending.try_recv() {
        Ok(value) => Some(value),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(WORKER_STOPPED.into())),
    }
}

pub(crate) fn has_pending(state: &AppState) -> bool {
    let navigator = &state.navigator_objects;
    navigator.browser.as_ref().is_some_and(browser::pending)
        || navigator
            .privileges
            .as_ref()
            .is_some_and(privileges::pending)
        || navigator.document.as_ref().is_some_and(document::pending)
        || navigator.counts_pending.is_some()
        || !navigator.lists_pending.is_empty()
        || navigator.tabs.values().any(|tab| tab.pending.is_some())
}

pub(crate) fn poll(state: &mut AppState) -> bool {
    let Some(attachment) = state.navigator_objects.current(state).cloned() else {
        return false;
    };
    if !has_pending(state) {
        return false;
    }
    // The worker verifies the handle before running. Recheck the current
    // attachment before publishing any answer back into the UI.
    if state.desktop.native_navigator_objects_attachment().as_ref() != Some(&attachment) {
        clear(state);
        return true;
    }
    let mut changed = false;
    if let Some(browser) = &mut state.navigator_objects.browser {
        changed |= browser::poll(browser);
    }
    changed |= privileges::poll(state);
    changed |= document::poll(state);
    let NavigatorObjects {
        lists_pending,
        objects,
        counts,
        counts_pending,
        tabs,
        ..
    } = &mut state.navigator_objects;
    if let Some(answer) = counts_pending.as_ref().and_then(receive) {
        *counts_pending = None;
        if let Ok(Reply::DatabaseCounts(updated)) = answer {
            *counts = updated;
            changed = true;
        }
    }
    lists_pending.retain(|key, request| {
        let Some(reply) = receive(request) else {
            return true;
        };
        if let Ok(Reply::Objects(loaded)) = reply {
            objects.insert(key.clone(), loaded);
            changed = true;
        }
        false
    });
    for tab in tabs.values_mut() {
        let Some(answer) = tab.pending.as_ref().and_then(receive) else {
            continue;
        };
        tab.pending = None;
        tab.vm.state.apply_ddl(answer.and_then(|reply| match reply {
            Reply::Definition(ddl) => Ok(ddl),
            _ => Err(WORKER_STOPPED.into()),
        }));
        changed = true;
    }
    if state.navigator_objects.counts_pending.is_none()
        && std::mem::take(&mut state.navigator_objects.counts_refresh_requested)
    {
        refresh_counts(state);
    }
    changed
}

pub(super) fn populate(
    state: &AppState,
    id: &str,
    catalog: &Catalog,
    params: &mut BuildFlatRowsParams,
) -> Vec<String> {
    let Some(attachment) = state
        .navigator_objects
        .current(state)
        .filter(|attachment| attachment.connection == id)
    else {
        return Vec::new();
    };
    params.native_object_databases = Some(attachment.object_databases.iter().cloned().collect());
    let saved = super::super::navigation::saved_object_filter::projection(state);
    let visible = |object: &&SchemaObject| {
        saved.is_none_or(|prefs| datazen_ui_api::matches_table_name_filter(&object.name, prefs))
    };
    let to_item = |object: &SchemaObject| DatabaseObject {
        kind: object.kind.as_str().to_owned(),
        name: object.name.clone(),
        schema: object.schema.clone(),
        signature: object.signature.clone(),
        target_schema: object.target_schema.clone(),
        target_name: object.target_name.clone(),
    };
    for database in &catalog.databases {
        if saved.is_some_and(|prefs| !datazen_ui_api::should_show_database(&database.name, prefs)) {
            continue;
        }
        for kind in &attachment.object_kinds {
            let Some(objects) = state
                .navigator_objects
                .objects
                .get(&(database.name.clone(), *kind))
            else {
                continue;
            };
            let key = format!("{id}::{}", database.name);
            let category = kind.as_str();
            params.db_objects_map.insert(
                format!("{key}::{category}"),
                objects.iter().filter(visible).map(to_item).collect(),
            );
            for schema in &database.schemas {
                if saved
                    .is_some_and(|prefs| !datazen_ui_api::should_show_schema(&schema.name, prefs))
                {
                    continue;
                }
                let key = format!("{key}::{}::{category}", schema.name);
                let items = objects
                    .iter()
                    .filter(|object| {
                        object
                            .schema
                            .as_deref()
                            .is_none_or(|name| name == schema.name)
                    })
                    .filter(visible)
                    .map(to_item)
                    .collect();
                params.db_objects_map.insert(key, items);
            }
        }
    }
    params
        .expanded_cats
        .extend(state.navigator_objects.expanded.iter().cloned());
    attachment
        .object_kinds
        .iter()
        .map(|kind| kind.as_str().to_owned())
        .collect()
}

pub(super) fn collapse_all(state: &mut AppState) {
    state.navigator_objects.expanded.clear();
}

pub(super) fn toggle(state: &mut AppState, key: &str, database: &str, kind: SchemaKind) {
    if state.navigator_objects.expanded.remove(key) {
        return;
    }
    state.navigator_objects.expanded.insert(key.to_owned());
    if !state
        .navigator_objects
        .objects
        .contains_key(&(database.to_owned(), kind))
    {
        refresh(state, database, kind);
    }
}

pub(super) fn target(state: &AppState, row: &NavigatorRow) -> Option<(Attachment, ObjectTarget)> {
    let NavigatorRow::Object {
        obj,
        cat_id,
        db_name,
        connection_id,
        ..
    } = row
    else {
        return None;
    };
    let kind = SchemaKind::from_id(cat_id)?;
    let attachment = state.navigator_objects.current(state)?;
    if attachment.connection != *connection_id {
        return None;
    }
    let target = ObjectTarget {
        database: db_name.clone(),
        object: SchemaObject {
            kind,
            name: obj.name.clone(),
            schema: obj.schema.clone(),
            signature: obj.signature.clone(),
            target_schema: obj.target_schema.clone(),
            target_name: obj.target_name.clone(),
        },
    };
    state
        .navigator_objects
        .valid_target(&target)
        .then(|| (attachment.clone(), target))
}

fn refresh_definition(state: &mut AppState, id: u32, target: ObjectTarget) {
    let pending = begin(state, Operation::Definition(target));
    let Some(tab) = state.navigator_objects.tabs.get_mut(&id) else {
        return;
    };
    tab.vm.state.begin_load();
    match pending {
        Ok(pending) => tab.pending = Some(pending),
        Err(error) => tab.vm.state.apply_ddl(Err(error)),
    }
}

pub(super) fn open(state: &mut AppState, attachment: &Attachment, target: ObjectTarget) {
    // These React Navigator leaves expose their names through the context menu.
    if matches!(target.object.kind, SchemaKind::Sequence | SchemaKind::Type)
        || state.navigator_objects.current(state) != Some(attachment)
        || !state.navigator_objects.valid_target(&target)
        || state.desktop.native_navigator_objects_attachment().as_ref() != Some(attachment)
    {
        return;
    }
    if let Some(id) = state
        .navigator_objects
        .tabs
        .iter()
        .find_map(|(id, tab)| (tab.target == target).then_some(*id))
    {
        state.select_tab(id);
        return;
    }
    let Some(id) = state.tabs.open(TabKind::Object, &target.object.name) else {
        return;
    };
    let identity = ObjectIdentity {
        db_session_id: attachment.attachment_token.clone(),
        database_type: Some(attachment.engine.clone()),
        database: target.database.clone(),
        kind: match target.object.kind {
            SchemaKind::Function => ObjectKind::Function,
            SchemaKind::Procedure => ObjectKind::Procedure,
            SchemaKind::Trigger => ObjectKind::Trigger,
            SchemaKind::Sequence => ObjectKind::Sequence,
            SchemaKind::Type => ObjectKind::Type,
        },
        name: target.object.name.clone(),
        object_schema: target.object.schema.clone(),
        object_signature: target.object.signature.clone(),
        object_target_schema: target.object.target_schema.clone(),
        object_target_name: target.object.target_name.clone(),
    };
    state.select_tab(id);
    state.navigator_objects.tabs.insert(
        id,
        ObjectTab {
            target: target.clone(),
            vm: DatabaseObjectVm {
                identity,
                state: Default::default(),
            },
            pending: None,
        },
    );
    refresh_definition(state, id, target);
}

pub(crate) fn view(state: &AppState, dark: bool) -> Option<El> {
    if state.active != Section::Workspace {
        return None;
    }
    if let Some(browser) = browser::view(state, dark)
        .or_else(|| privileges::view(state, dark))
        .or_else(|| document::view(state, dark))
    {
        return Some(browser);
    }
    let attachment = state.navigator_objects.current(state)?.clone();
    let id = state.tabs.selected()?.id;
    let tab = state.navigator_objects.tabs.get(&id)?;
    let target = tab.target.clone();
    let mut children = Vec::new();
    database_object_view::build_read_only(
        &tab.vm.identity,
        &tab.vm.state,
        Rc::new(move |state: &mut AppState, action| {
            if action == ObjectAction::LoadDdl
                && state.tabs.selected().is_some_and(|tab| tab.id == id)
                && state.navigator_objects.current(state) == Some(&attachment)
            {
                refresh_definition(state, id, target.clone());
            }
        }),
        dark,
        &mut children,
    );
    Some(
        crate::ui::layout::full_column("db-object-host")
            .fit_height()
            .children(children),
    )
}

pub(super) fn bind_context(el: El, state: &AppState, row: &NavigatorRow) -> El {
    let Some(attachment) = state.navigator_objects.current(state).cloned() else {
        return el;
    };
    let action = match row {
        NavigatorRow::Object { .. } => {
            target(state, row).map(|(_, target)| MenuAction::Copy(target))
        }
        NavigatorRow::Category {
            cat_id, db_name, ..
        } => SchemaKind::from_id(cat_id).map(|kind| MenuAction::Refresh(db_name.clone(), kind)),
        _ => None,
    };
    let Some(action) = action else {
        return el;
    };
    el.on_secondary_press(move |state: &mut AppState, point, _| {
        if state.navigator_objects.current(state) != Some(&attachment) {
            return;
        }
        state.navigator_connection_menu = None;
        state.navigator_table_structure_menu = None;
        state.navigator_objects.menu = Some(MenuRequest {
            lease: Rc::new(()),
            attachment: attachment.clone(),
            action: action.clone(),
            point,
        });
    })
}

fn consume_menu(state: &mut AppState, lease: &Rc<()>) -> Option<MenuRequest> {
    let menu = state.navigator_objects.menu.as_ref()?;
    Rc::ptr_eq(&menu.lease, lease)
        .then(|| state.navigator_objects.menu.take())
        .flatten()
}

pub(crate) fn mount_menu(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(menu) = state.navigator_objects.menu.as_ref() else {
        return;
    };
    if state.active != Section::Workspace
        || state.navigator_objects.current(state) != Some(&menu.attachment)
    {
        return;
    }
    let action = menu.lease.clone();
    let dismiss = menu.lease.clone();
    let text_key = match &menu.action {
        MenuAction::Copy(_) => "common.copyName",
        MenuAction::Refresh(..) => "connWin.refresh",
    };
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let kind = match &menu.action {
        MenuAction::Copy(target) => target.object.kind,
        MenuAction::Refresh(_, kind) => *kind,
    };
    let key = format!("navigator-{}-context", kind.as_str());
    let _ = context_menu::<AppState>(&key, anchor, Some(menu.point))
        .item(Item::new(t(text_key)).on_select_tx(move |state, tx| {
            let Some(menu) = consume_menu(state, &action) else {
                return;
            };
            if state.navigator_objects.current(state) != Some(&menu.attachment) {
                return;
            }
            match menu.action {
                MenuAction::Copy(target) if state.navigator_objects.valid_target(&target) => {
                    tx.copy(target.object.name)
                }
                MenuAction::Refresh(database, kind) => refresh(state, &database, kind),
                _ => {}
            }
        }))
        .on_close(move |state| {
            let _ = consume_menu(state, &dismiss);
        })
        .build(kit(dark), layer);
}

#[cfg(test)]
#[path = "native_objects_tests.rs"]
mod tests;
