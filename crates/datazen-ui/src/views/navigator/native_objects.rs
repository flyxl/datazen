use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::TryRecvError;

use datazen_ui_api::native_navigator_objects::{
    Attachment, Operation, Pending, Reply, Request, Trigger, TriggerTarget,
};
use datazen_ui_api::{Catalog, TabKind};
use rune::{col, El, PointerPress};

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

const CATEGORY: &str = "trigger";
const WORKER_STOPPED: &str = "The trigger metadata worker is unavailable.";

#[derive(Default)]
pub(crate) struct NavigatorObjects {
    attachment: Option<Attachment>,
    triggers: HashMap<String, Vec<Trigger>>,
    lists_pending: HashMap<String, Pending>,
    expanded: HashSet<String>,
    tabs: BTreeMap<u32, TriggerTab>,
    menu: Option<MenuRequest>,
}

struct TriggerTab {
    target: TriggerTarget,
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
    Copy(TriggerTarget),
    Refresh(String),
}

impl NavigatorObjects {
    fn current(&self, state: &AppState) -> Option<&Attachment> {
        let attachment = self.attachment.as_ref()?;
        (state.desktop_connection.as_deref() == Some(&attachment.connection)
            && state.navigator_value_search_session_generation == Some(attachment.generation)
            && state.connect_loading.is_none())
        .then_some(attachment)
    }

    fn valid_target(&self, target: &TriggerTarget) -> bool {
        self.triggers
            .get(&target.database)
            .is_some_and(|triggers| triggers.contains(&target.trigger))
    }

    fn matching_target(
        &self,
        database: &str,
        name: &str,
        schema: Option<&str>,
    ) -> Option<TriggerTarget> {
        let mut matches = self
            .triggers
            .get(database)?
            .iter()
            .filter(|trigger| trigger.name == name && schema == trigger.schema.as_deref());
        let trigger = matches.next()?;
        matches.next().is_none().then(|| TriggerTarget {
            database: database.to_owned(),
            trigger: trigger.clone(),
        })
    }
}

fn begin(state: &mut AppState, operation: Operation) -> Result<Pending, String> {
    let attachment = state
        .navigator_objects
        .current(state)
        .ok_or("The connection changed before the trigger metadata could be read.")?
        .clone();
    state.desktop.begin_native_navigator_objects(Request {
        attachment,
        operation,
    })
}

pub(crate) fn attach(state: &mut AppState, catalog: &Catalog) {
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
    for database in &catalog.databases {
        refresh(state, &database.name);
    }
}

pub(crate) fn clear(state: &mut AppState) {
    let ids: Vec<_> = state.navigator_objects.tabs.keys().copied().collect();
    state.navigator_objects = NavigatorObjects::default();
    for id in ids {
        state.tabs.close(id);
    }
}

pub(crate) fn close_tab(state: &mut AppState, id: u32) {
    state.navigator_objects.tabs.remove(&id);
}

fn refresh(state: &mut AppState, database: &str) {
    if state.navigator_objects.lists_pending.contains_key(database)
        || state
            .desktop_catalog
            .as_ref()
            .is_none_or(|catalog| !catalog.databases.iter().any(|db| db.name == database))
    {
        return;
    }
    if let Ok(pending) = begin(
        state,
        Operation::List {
            database: database.to_owned(),
        },
    ) {
        state
            .navigator_objects
            .lists_pending
            .insert(database.to_owned(), pending);
    }
}

fn receive(pending: &Pending) -> Option<Result<Reply, String>> {
    match pending.try_recv() {
        Ok(value) => Some(value),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(WORKER_STOPPED.into())),
    }
}

pub(crate) fn poll(state: &mut AppState) -> bool {
    let Some(attachment) = state.navigator_objects.current(state).cloned() else {
        return false;
    };
    let has_pending = !state.navigator_objects.lists_pending.is_empty()
        || state
            .navigator_objects
            .tabs
            .values()
            .any(|tab| tab.pending.is_some());
    if !has_pending {
        return false;
    }
    // The worker verifies the handle before running. Recheck the current
    // attachment before publishing any answer back into the UI.
    if state.desktop.native_navigator_objects_attachment().as_ref() != Some(&attachment) {
        clear(state);
        return true;
    }
    let NavigatorObjects {
        lists_pending,
        triggers,
        tabs,
        ..
    } = &mut state.navigator_objects;
    let mut changed = false;
    lists_pending.retain(|database, request| {
        let Some(reply) = receive(request) else {
            return true;
        };
        if let Ok(Reply::Objects(objects)) = reply {
            triggers.insert(database.clone(), objects);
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
            Reply::Objects(_) => Err(WORKER_STOPPED.into()),
        }));
        changed = true;
    }
    changed
}

pub(super) fn populate(
    state: &AppState,
    id: &str,
    catalog: &Catalog,
    params: &mut BuildFlatRowsParams,
) -> Vec<String> {
    if state
        .navigator_objects
        .current(state)
        .is_none_or(|attachment| attachment.connection != id)
    {
        return Vec::new();
    }
    let saved = super::super::navigation::saved_object_filter::projection(state);
    let visible = |trigger: &&Trigger| {
        saved.is_none_or(|prefs| datazen_ui_api::matches_table_name_filter(&trigger.name, prefs))
    };
    let to_item = |trigger: &Trigger| DatabaseObject {
        kind: CATEGORY.into(),
        name: trigger.name.clone(),
        schema: trigger.schema.clone(),
    };
    for database in &catalog.databases {
        if saved.is_some_and(|prefs| !datazen_ui_api::should_show_database(&database.name, prefs)) {
            continue;
        }
        let key = format!("{id}::{}", database.name);
        let Some(triggers) = state.navigator_objects.triggers.get(&database.name) else {
            continue;
        };
        params.db_objects_map.insert(
            format!("{key}::{CATEGORY}"),
            triggers.iter().filter(visible).map(to_item).collect(),
        );
        for schema in &database.schemas {
            if saved.is_some_and(|prefs| !datazen_ui_api::should_show_schema(&schema.name, prefs)) {
                continue;
            }
            let key = format!("{key}::{}::{CATEGORY}", schema.name);
            let items = triggers
                .iter()
                .filter(|trigger| {
                    trigger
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
    params
        .expanded_cats
        .extend(state.navigator_objects.expanded.iter().cloned());
    vec![CATEGORY.to_owned()]
}

pub(super) fn collapse_all(state: &mut AppState) {
    state.navigator_objects.expanded.clear();
}

pub(super) fn toggle(state: &mut AppState, key: &str, database: &str) {
    if state.navigator_objects.expanded.remove(key) {
        return;
    }
    state.navigator_objects.expanded.insert(key.to_owned());
    if !state.navigator_objects.triggers.contains_key(database) {
        refresh(state, database);
    }
}

pub(super) fn target(state: &AppState, row: &NavigatorRow) -> Option<(Attachment, TriggerTarget)> {
    let NavigatorRow::Object {
        obj,
        cat_id: "trigger",
        db_name,
        connection_id,
        ..
    } = row
    else {
        return None;
    };
    let attachment = state.navigator_objects.current(state)?;
    if attachment.connection != *connection_id {
        return None;
    }
    let target =
        state
            .navigator_objects
            .matching_target(db_name, &obj.name, obj.schema.as_deref())?;
    Some((attachment.clone(), target))
}

fn refresh_definition(state: &mut AppState, id: u32, target: TriggerTarget) {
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

pub(super) fn open(state: &mut AppState, attachment: &Attachment, target: TriggerTarget) {
    if state.navigator_objects.current(state) != Some(attachment)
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
    let Some(id) = state.tabs.open(TabKind::Object, &target.trigger.name) else {
        return;
    };
    let identity = ObjectIdentity {
        db_session_id: attachment.attachment_token.clone(),
        database_type: Some(attachment.engine.clone()),
        database: target.database.clone(),
        kind: ObjectKind::Trigger,
        name: target.trigger.name.clone(),
        object_schema: target.trigger.schema.clone(),
        object_signature: None,
        object_target_schema: target.trigger.target_schema.clone(),
        object_target_name: target.trigger.target_name.clone(),
    };
    state.select_tab(id);
    state.navigator_objects.tabs.insert(
        id,
        TriggerTab {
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
        col()
            .key("db-object-host")
            .w_full()
            .h_full()
            .min_h(0.0)
            .children(children),
    )
}

pub(super) fn bind_context(el: El, state: &AppState, row: &NavigatorRow) -> El {
    let Some(attachment) = state.navigator_objects.current(state).cloned() else {
        return el;
    };
    let action = match row {
        NavigatorRow::Object {
            cat_id: "trigger", ..
        } => target(state, row).map(|(_, target)| MenuAction::Copy(target)),
        NavigatorRow::Category {
            cat_id: "trigger",
            db_name,
            ..
        } => Some(MenuAction::Refresh(db_name.clone())),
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
        MenuAction::Refresh(_) => "connWin.refresh",
    };
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let _ = context_menu::<AppState>("navigator-trigger-context", anchor, Some(menu.point))
        .item(Item::new(t(text_key)).on_select_tx(move |state, tx| {
            let Some(menu) = consume_menu(state, &action) else {
                return;
            };
            if state.navigator_objects.current(state) != Some(&menu.attachment) {
                return;
            }
            match menu.action {
                MenuAction::Copy(target) if state.navigator_objects.valid_target(&target) => {
                    tx.copy(target.trigger.name)
                }
                MenuAction::Refresh(database) => refresh(state, &database),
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
