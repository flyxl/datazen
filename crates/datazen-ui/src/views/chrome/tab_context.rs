use std::rc::Rc;

use rune::{el, El, Tx};

use super::focus_after_tab_close;
use crate::i18n::t;
use crate::query_editor_tabs::TabCloseMenu;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::{
    kit::kit,
    menu::{context_menu, Item},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabMenuItem {
    Close,
    CloseOthers,
    CloseAll,
    CloseToRight,
    CloseToLeft,
}

const ITEMS: [(TabMenuItem, &str); 5] = [
    (TabMenuItem::Close, "connWin.closeTab"),
    (TabMenuItem::CloseOthers, "connWin.closeOtherTabs"),
    (TabMenuItem::CloseToRight, "connWin.closeTabsToRight"),
    (TabMenuItem::CloseToLeft, "connWin.closeTabsToLeft"),
    (TabMenuItem::CloseAll, "connWin.closeAllTabs"),
];

pub(super) fn trigger(tab: El, state: &AppState, id: u32) -> El {
    let session = state.query.query_editor_tabs.tab_session.clone();
    tab.on_secondary_press(move |state: &mut AppState, point, _| {
        if Rc::ptr_eq(&session, &state.query.query_editor_tabs.tab_session)
            && state.active == Section::Workspace
            && state.connection.native_kv.is_none()
            && state.tabs.get(id).is_some()
        {
            state.dismiss_query_point_menus();
            state.set_query_snippet_menu_owner(None);
            state.query.query_editor_tabs.tab_close_menu = Some(TabCloseMenu {
                id,
                point,
                lease: Rc::new(()),
            });
        }
    })
}

fn close_targets(state: &AppState, id: u32, action: TabMenuItem) -> Vec<u32> {
    let tabs = state.tabs.tabs();
    let Some(anchor) = tabs.iter().position(|tab| tab.id == id) else {
        return Vec::new();
    };
    tabs.iter()
        .enumerate()
        .filter(|(index, _)| match action {
            TabMenuItem::Close => *index == anchor,
            TabMenuItem::CloseOthers => *index != anchor,
            TabMenuItem::CloseToRight => *index > anchor,
            TabMenuItem::CloseToLeft => *index < anchor,
            TabMenuItem::CloseAll => true,
        })
        .map(|(_, tab)| tab.id)
        .collect()
}

fn can_close_targets(state: &AppState, targets: &[u32]) -> bool {
    if targets.is_empty()
        || state.active != Section::Workspace
        || state.connection.native_kv.is_some()
        || state.connection.connect_loading.is_some()
    {
        return false;
    }
    targets
        .iter()
        .all(|id| state.native_query_running_in(*id) || state.can_request_context_close(*id))
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(menu) = state.query.query_editor_tabs.tab_close_menu.as_ref() else {
        return;
    };
    let id = menu.id;
    let lease = menu.lease.clone();
    let is_current = move |state: &AppState| {
        state
            .query.query_editor_tabs
            .tab_close_menu
            .as_ref()
            .is_some_and(|current| current.id == id && Rc::ptr_eq(&current.lease, &lease))
    };
    let close = is_current.clone();
    let mut context = context_menu::<AppState>(
        "connection-tab-context",
        el().size(0.0, 0.0).a11y_hidden(),
        Some(menu.point),
    )
    .on_close(move |state| {
        if close(state) {
            state.query.query_editor_tabs.tab_close_menu = None;
        }
    })
    .close_on_select(false);

    for (action, label) in ITEMS {
        let targets = close_targets(state, id, action);
        let current = is_current.clone();
        context = context.item(
            Item::new(t(label))
                .disabled(!can_close_targets(state, &targets))
                .on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                    if !current(state) {
                        return;
                    }
                    state.query.query_editor_tabs.tab_close_menu = None;
                    if close_targets(state, id, action) != targets
                        || !can_close_targets(state, &targets)
                    {
                        return;
                    }
                    if let Some(running) = targets
                        .iter()
                        .find(|id| state.native_query_running_in(**id))
                    {
                        state.ask_before_closing_tab_batch(*running, targets.clone());
                        return;
                    }
                    if state.ask_before_discard(
                        crate::native_query_close::CloseTarget::Tabs(targets.clone()),
                        None,
                    ) {
                        return;
                    }
                    for id in &targets {
                        if !state.close_tab(*id) {
                            return;
                        }
                    }
                    let ring = tx.by_keys();
                    focus_after_tab_close(state, tx, ring);
                }),
        );
    }
    if state
        .tabs
        .get(id)
        .is_some_and(|tab| tab.kind == datazen_ui_api::TabKind::Query)
    {
        context = context.item(Item::new(t("hub.rename")).on_select_tx(
            move |s: &mut AppState, tx| {
                if is_current(s) {
                    s.query.query_editor_tabs.tab_close_menu = None;
                    s.begin_tab_rename(id);
                    tx.focus("hub-name", true);
                }
            },
        ));
    }
    let _ = context.build(kit(dark), layer);
}
