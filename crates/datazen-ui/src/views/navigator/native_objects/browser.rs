use super::{begin, receive, SchemaKind};
use crate::state_def::AppState;
use crate::ui::prelude::*;
use crate::ui::{dialog::focused_enter, kit::kit};
use crate::views::navigation::object_structure::{open_sql_draft, query_target};
use crate::views::object_browser::{
    self, ObjectBrowserAction, ObjectBrowserActionFn, ObjectBrowserVm,
};
use datazen_ui_api::{
    native_navigator_objects::{Attachment, ObjectTarget, Operation, Pending, Reply, SchemaObject},
    NativeQueryDatabase, TabKind,
};
use std::rc::Rc;

struct Owner {
    attachment: Attachment,
    database: String,
}

pub(super) struct Browser {
    pub tab: u32,
    owner: Rc<Owner>,
    vm: ObjectBrowserVm,
    list: Option<Pending>,
    definition: Option<Pending>,
    definition_ready: bool,
}

fn supports(attachment: &Attachment, value: SchemaKind) -> bool {
    attachment.object_kinds.contains(&value)
}

fn database<'a>(state: &'a AppState, attachment: &'a Attachment) -> Option<&'a str> {
    let selected = state
        .connection.navigator_search_database
        .as_ref()
        .filter(|(generation, _)| *generation == attachment.generation)
        .map(|(_, database)| database.as_str())
        .or(attachment.default_database.as_deref())?;
    attachment
        .object_databases
        .iter()
        .any(|database| database == selected)
        .then_some(selected)
}

pub(crate) fn available(state: &AppState) -> bool {
    state
        .connection.navigator_objects
        .current(state)
        .is_some_and(|attachment| {
            database(state, attachment).is_some()
                && object_browser::KINDS
                    .into_iter()
                    .any(|value| supports(attachment, value))
        })
}

pub(crate) fn open(state: &mut AppState) {
    let Some(attachment) = state.connection.navigator_objects.current(state).cloned() else {
        return;
    };
    let Some(database) = database(state, &attachment).map(str::to_owned) else {
        return;
    };
    let kinds: Vec<_> = object_browser::KINDS
        .into_iter()
        .filter(|value| supports(&attachment, *value))
        .collect();
    let Some(first) = kinds.first().copied() else {
        return;
    };
    if let Some(browser) = state.connection.navigator_objects.browser.as_ref() {
        let tab = browser.tab;
        if browser.owner.attachment == attachment
            && browser.owner.database == database
            && state.select_tab(tab)
        {
            return;
        }
        state.close_tab_now(tab);
    }
    let title =
        crate::i18n::with_language(state.builtin_language(), || crate::i18n::t("objects.title"));
    let Some(tab) = state.tabs.open(TabKind::Object, title) else {
        return;
    };
    state.connection.navigator_objects.browser = Some(Browser {
        tab,
        owner: Rc::new(Owner {
            attachment,
            database,
        }),
        vm: ObjectBrowserVm::new(first, kinds),
        list: None,
        definition: None,
        definition_ready: false,
    });
    state.select_tab(tab);
    load(state, first);
}

fn load(state: &mut AppState, value: SchemaKind) {
    let Some(browser) = state.connection.navigator_objects.browser.as_ref() else {
        return;
    };
    if !supports(&browser.owner.attachment, value) {
        return;
    }
    let operation = Operation::List {
        database: browser.owner.database.clone(),
        kind: value,
    };
    let new = begin(state, operation);
    let Some(browser) = state.connection.navigator_objects.browser.as_mut() else {
        return;
    };
    browser.vm.begin_load(value);
    browser.definition = None;
    browser.definition_ready = false;
    browser.list = None;
    match new {
        Ok(pending) => browser.list = Some(pending),
        Err(error) => browser.vm.apply_load(Err(error)),
    }
}

fn select(state: &mut AppState, object: &SchemaObject) {
    let Some(browser) = state.connection.navigator_objects.browser.as_ref() else {
        return;
    };
    if !browser.vm.objects.contains(object) {
        return;
    }
    let target = ObjectTarget {
        database: browser.owner.database.clone(),
        object: object.clone(),
    };
    let operation = begin(state, Operation::Definition(target));
    let Some(browser) = state.connection.navigator_objects.browser.as_mut() else {
        return;
    };
    browser.vm.select_object(object);
    browser.definition = None;
    browser.definition_ready = false;
    match operation {
        Ok(pending) => {
            browser.definition = Some(pending);
            browser.vm.run_message = crate::i18n::t("common.loading").to_owned();
        }
        Err(error) => browser.vm.apply_ddl(Err(error)),
    }
}

pub(super) fn pending(browser: &Browser) -> bool {
    browser.list.is_some() || browser.definition.is_some()
}

pub(super) fn poll(browser: &mut Browser) -> bool {
    let mut changed = false;
    if let Some(reply) = browser.list.as_ref().and_then(receive) {
        browser.list = None;
        let value = browser.vm.kind;
        browser.vm.apply_load(reply.and_then(|reply| match reply {
            Reply::Objects(items) if items.iter().all(|item| item.kind == value) => Ok(items),
            _ => Err(super::WORKER_STOPPED.into()),
        }));
        changed = true;
    }
    if let Some(reply) = browser.definition.as_ref().and_then(receive) {
        browser.definition = None;
        browser.definition_ready =
            matches!(&reply, Ok(Reply::Definition(ddl)) if !ddl.trim().is_empty());
        browser.vm.run_message.clear();
        browser.vm.apply_ddl(reply.and_then(|reply| match reply {
            Reply::Definition(ddl) => Ok(ddl),
            _ => Err(super::WORKER_STOPPED.into()),
        }));
        changed = true;
    }
    changed
}

fn edit_target(state: &AppState, browser: &Browser) -> Option<Option<NativeQueryDatabase>> {
    if !browser.definition_ready {
        return None;
    }
    let owner = state.desktop.native_query_tool_target()?;
    if owner.connection_read_only
        || owner.current.connection_id != browser.owner.attachment.connection
        || owner.live_generation != browser.owner.attachment.generation
        || state.connection.navigator_objects.current(state) != Some(&browser.owner.attachment)
    {
        return None;
    }
    query_target(state, &browser.owner.attachment, &browser.owner.database)
}

fn owns(state: &AppState, tab: u32, owner: &Rc<Owner>) -> bool {
    state
        .tabs
        .selected()
        .is_some_and(|selected| selected.id == tab)
        && state
            .connection.navigator_objects
            .browser
            .as_ref()
            .is_some_and(|browser| browser.tab == tab && Rc::ptr_eq(&browser.owner, owner))
        && state.connection.navigator_objects.current(state) == Some(&owner.attachment)
}

fn dispatch(state: &mut AppState, tab: u32, owner: &Rc<Owner>, action: ObjectBrowserAction) {
    if !owns(state, tab, owner) {
        return;
    }
    match action {
        ObjectBrowserAction::Load(kind) => load(state, kind),
        ObjectBrowserAction::OpenObject { objects, position } => {
            if let Some(object) = objects.get(position) {
                select(state, object);
            }
        }
    }
}

fn edit_button(state: &AppState, browser: &Browser, dark: bool) -> Option<El> {
    const KEY: &str = "object-browser-edit-sql";
    edit_target(state, browser)?;
    let tab = browser.tab;
    let selected = browser.vm.selected.clone()?;
    let owner = Rc::clone(&browser.owner);
    let activate = move |state: &mut AppState, tx: &mut Tx, by_keys| {
        if !owns(state, tab, &owner) {
            return;
        }
        let Some(browser) = state.connection.navigator_objects.browser.as_ref() else {
            return;
        };
        if browser.vm.selected.as_ref() != Some(&selected) {
            return;
        }
        let Some(target) = edit_target(state, browser) else {
            return;
        };
        let database = browser.owner.database.clone();
        let sql = browser.vm.ddl.as_str().to_owned();
        open_sql_draft(state, &database, target, sql, by_keys, tx);
    };
    let pointer = activate.clone();
    let button = Button::new(crate::i18n::t("tableNoPk.editInSql"))
        .on_press(move |state: &mut _, tx: &mut rune::Tx| pointer(state, tx, false))
        .build_keyed(&kit(dark), KEY);
    Some(focused_enter(button, KEY.to_owned(), move |state, tx| {
        activate(state, tx, true)
    }))
}

pub(super) fn view(state: &AppState, dark: bool) -> Option<El> {
    let browser = state.connection.navigator_objects.browser.as_ref()?;
    let tab = browser.tab;
    if !owns(state, tab, &browser.owner) {
        return None;
    }
    let owner = Rc::clone(&browser.owner);
    let action: ObjectBrowserActionFn<AppState> =
        Rc::new(move |state, action| dispatch(state, tab, &owner, action));
    let content = object_browser::build(&browser.vm, &action, dark);
    let mut root = col().w_full().fit_height();
    root.push_some(edit_button(state, browser, dark), |button| {
        row()
            .w_full()
            .h(20.0)
            .min_h(20.0)
            .center_y()
            .justify_end()
            .px(12.0)
            .child(button)
    });
    Some(root.child(content))
}

#[cfg(test)]
mod tests;
