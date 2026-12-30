//! Workspace overview on the same connection attachment as the Navigator.
use super::{begin, receive, SchemaKind};
use crate::state_def::AppState;
use crate::ui::button::KeyedButton;
use crate::ui::{dialog::focused_enter, kit::kit};
use crate::views::navigation::object_structure::{open_sql_draft, query_target};
use crate::views::object_browser::{
    self, BrowserKind, BrowserObject, ObjectBrowserAction, ObjectBrowserActionFn, ObjectBrowserVm,
};
use datazen_ui_api::{
    native_navigator_objects::{Attachment, ObjectTarget, Operation, Pending, Reply, SchemaObject},
    NativeQueryDatabase, TabKind,
};
use rune::{col, row, El, Tx};
use rune_kit::Button;
use std::rc::Rc;

pub(super) struct Browser {
    pub tab: u32,
    attachment: Attachment,
    database: String,
    vm: ObjectBrowserVm,
    list: Option<Pending>,
    definition: Option<Pending>,
    definition_ready: bool,
}

fn kind(value: BrowserKind) -> SchemaKind {
    match value {
        BrowserKind::Function => SchemaKind::Function,
        BrowserKind::Procedure => SchemaKind::Procedure,
        BrowserKind::Trigger => SchemaKind::Trigger,
        BrowserKind::Sequence => SchemaKind::Sequence,
        BrowserKind::Type => SchemaKind::Type,
    }
}

fn supports(attachment: &Attachment, value: BrowserKind) -> bool {
    attachment.object_kinds.contains(&kind(value))
}

fn database<'a>(state: &'a AppState, attachment: &'a Attachment) -> Option<&'a str> {
    let selected = state
        .navigator_search_database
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
        .navigator_objects
        .current(state)
        .is_some_and(|attachment| {
            database(state, attachment).is_some()
                && BrowserKind::ALL
                    .into_iter()
                    .any(|value| supports(attachment, value))
        })
}

pub(crate) fn open(state: &mut AppState) {
    let Some(attachment) = state.navigator_objects.current(state).cloned() else {
        return;
    };
    let Some(database) = database(state, &attachment).map(str::to_owned) else {
        return;
    };
    let kinds: Vec<_> = BrowserKind::ALL
        .into_iter()
        .filter(|value| supports(&attachment, *value))
        .collect();
    let Some(first) = kinds.first().copied() else {
        return;
    };
    if let Some(browser) = state.navigator_objects.browser.as_ref() {
        let tab = browser.tab;
        if browser.attachment == attachment && browser.database == database && state.select_tab(tab)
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
    state.navigator_objects.browser = Some(Browser {
        tab,
        attachment,
        database,
        vm: ObjectBrowserVm {
            kind: first,
            visible_kinds: Some(kinds),
            read_only: true,
            ..Default::default()
        },
        list: None,
        definition: None,
        definition_ready: false,
    });
    state.select_tab(tab);
    load(state, first);
}

fn load(state: &mut AppState, value: BrowserKind) {
    let Some(browser) = state.navigator_objects.browser.as_ref() else {
        return;
    };
    if !supports(&browser.attachment, value) {
        return;
    }
    let operation = Operation::List {
        database: browser.database.clone(),
        kind: kind(value),
    };
    let new = begin(state, operation);
    let Some(browser) = state.navigator_objects.browser.as_mut() else {
        return;
    };
    browser.vm.begin_kind(value);
    browser.vm.objects.clear();
    browser.vm.run_message.clear();
    browser.definition = None;
    browser.definition_ready = false;
    browser.list = None;
    browser.vm.begin_load();
    match new {
        Ok(pending) => browser.list = Some(pending),
        Err(error) => browser.vm.apply_load(Err(error)),
    }
}

fn select(state: &mut AppState, object: BrowserObject) {
    let Some(browser) = state.navigator_objects.browser.as_ref() else {
        return;
    };
    if !browser.vm.objects.contains(&object) {
        return;
    }
    let target = ObjectTarget {
        database: browser.database.clone(),
        object: SchemaObject {
            kind: kind(object.kind),
            name: object.name.clone(),
            schema: object.schema.clone(),
            signature: object.signature.clone(),
            target_schema: object.target_schema.clone(),
            target_name: object.target_name.clone(),
        },
    };
    let operation = begin(state, Operation::Definition(target));
    let Some(browser) = state.navigator_objects.browser.as_mut() else {
        return;
    };
    browser.vm.select_object(&object);
    browser.vm.ddl = Default::default();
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
        browser.vm.apply_load(reply.and_then(|reply| {
            match reply {
                Reply::Objects(items) => Ok(items
                    .into_iter()
                    .map(|item| BrowserObject {
                        kind: value,
                        name: item.name,
                        schema: item.schema,
                        signature: item.signature,
                        target_schema: item.target_schema,
                        target_name: item.target_name,
                    })
                    .collect()),
                _ => Err(super::WORKER_STOPPED.into()),
            }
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
        || owner.current.connection_id != browser.attachment.connection
        || owner.live_generation != browser.attachment.generation
        || state.navigator_objects.current(state) != Some(&browser.attachment)
    {
        return None;
    }
    query_target(state, &browser.attachment, &browser.database)
}

fn edit_button(state: &AppState, browser: &Browser, dark: bool) -> Option<El> {
    const KEY: &str = "object-browser-edit-sql";
    edit_target(state, browser)?;
    let tab = browser.tab;
    let selected = browser.vm.selected.clone()?;
    let activate = move |state: &mut AppState, tx: &mut Tx, by_keys| {
        let Some(browser) = state.navigator_objects.browser.as_ref() else {
            return;
        };
        if state.tabs.selected().map(|item| item.id) != Some(tab)
            || browser.tab != tab
            || browser.vm.selected.as_ref() != Some(&selected)
        {
            return;
        }
        let Some(target) = edit_target(state, browser) else {
            return;
        };
        let database = browser.database.clone();
        let sql = browser.vm.ddl.text.clone();
        open_sql_draft(state, &database, target, sql, by_keys, tx);
    };
    let pointer = activate.clone();
    let button = Button::new(crate::i18n::t("tableNoPk.editInSql"))
        .on_press_tx(move |state, tx| pointer(state, tx, false))
        .build_keyed(&kit(dark), KEY);
    Some(focused_enter(button, KEY.to_owned(), move |state, tx| {
        activate(state, tx, true)
    }))
}

pub(super) fn view(state: &AppState, dark: bool) -> Option<El> {
    let browser = state.navigator_objects.browser.as_ref()?;
    let tab = browser.tab;
    if state.tabs.selected()?.id != tab
        || state.navigator_objects.current(state) != Some(&browser.attachment)
    {
        return None;
    }
    let action: Option<ObjectBrowserActionFn<AppState>> = Some(Rc::new(move |state, action| {
        if state.tabs.selected().map(|selected| selected.id) != Some(tab) {
            return;
        }
        match action {
            ObjectBrowserAction::SetKind(value)
            | ObjectBrowserAction::Load { kind: value }
            | ObjectBrowserAction::Refresh { kind: value } => load(state, value),
            ObjectBrowserAction::OpenObject { object } => select(state, object),
            _ => {}
        }
    }));
    let mut views = Vec::new();
    object_browser::build(&browser.vm, &action, dark, &mut views);
    let mut root = col().w_full().h_full().min_h(0.0);
    if let Some(button) = edit_button(state, browser, dark) {
        root = root.child(
            row()
                .w_full()
                .h(20.0)
                .min_h(20.0)
                .center_y()
                .justify_end()
                .px(12.0)
                .child(button),
        );
    }
    Some(root.children(views))
}
