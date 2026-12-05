//! Unpersisted read-only menu for one saved Favorite in the mounted Query Library.
use std::rc::Rc;

use datazen_ui_api::FavoriteSpec;
use rune::{El, PointerPress, Tx};

use crate::{
    i18n::t,
    query_editor_tabs::QueryEditorViewport,
    state_def::AppState,
    types::QuerySidebarPanel,
    ui::{kit::kit, menu::{context_menu, Item}},
};

const TRIGGER: &str = "query-library-favorites-toggle";
const MENU: &str = "query-favorites-row-menu";

struct Request {
    owner: QueryEditorViewport,
    connection: String,
    favorite: FavoriteSpec,
    point: PointerPress,
}

impl Request {
    fn owns(&self, state: &AppState) -> bool {
        self.owner.owns_current_query(state)
            && state.desktop_connection.as_deref() == Some(self.connection.as_str())
            && state.query_sidebar_shows(QuerySidebarPanel::Favorites)
            && state.sql.composition().is_none()
    }

    fn saved(&self, state: &AppState) -> Option<FavoriteSpec> {
        if !self.owns(state) {
            return None;
        }
        state.host_favorites().into_iter()
            .find(|favorite| favorite.id == self.favorite.id)
            .filter(|favorite| favorite == &self.favorite)
    }
}

#[derive(Default)]
pub(crate) struct Slot {
    current: Option<Rc<Request>>,
    restore: Option<Rc<Request>>,
}

impl Slot {
    pub(crate) fn clear(&mut self) {
        self.current = None;
        self.restore = None;
    }

    fn matches(&self, request: &Rc<Request>) -> bool {
        self.current.as_ref().is_some_and(|live| Rc::ptr_eq(live, request))
    }
}

pub(super) fn open_menu(
    state: &mut AppState, owner: &QueryEditorViewport, connection: &str,
    favorite: &FavoriteSpec, point: PointerPress,
) {
    let request = Request { owner: owner.clone(), connection: connection.to_owned(),
        favorite: favorite.clone(), point };
    if request.saved(state).is_none() {
        return;
    }
    state.dismiss_query_point_menus();
    state.set_query_snippet_menu_owner(None);
    state.query_favorite_menu.current = Some(Rc::new(request));
}

pub(crate) fn active(state: &AppState) -> bool {
    state.query_favorite_menu.current.as_ref().is_some_and(|request| request.owns(state))
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let stale = state.query_favorite_menu.current.is_some() && !active(state);
    if stale {
        state.query_favorite_menu.clear();
    }
    if let Some(request) = state.query_favorite_menu.restore.take() {
        // Escape is keyboard dismissal; do not steal an outside click.
        if tx.by_keys() && request.owns(state) {
            tx.focus(TRIGGER, true);
        }
        return true;
    }
    stale
}

fn dismiss(state: &mut AppState, request: &Rc<Request>) {
    if !state.query_favorite_menu.matches(request) {
        return;
    }
    state.query_favorite_menu.current = None;
    if request.owns(state) {
        state.query_favorite_menu.restore = Some(Rc::clone(request));
    }
}

#[derive(Clone, Copy)]
enum Action { Open, Apply, Copy }

fn can_apply(state: &AppState) -> bool {
    state.session_open()
        && state.can_apply_toolbar_history()
        && state.connect_loading.is_none()
        && !state.connection_dialog_open
        && !state.import_dialog_open
        && state.sql_close_request.is_none()
        && state.running_close_request.is_none()
        && state.query_database_picker_tab.is_none()
        && !state.query_database_switch.busy()
        && !state.query_review_pending()
        && !state.global_query_history_active()
}

fn apply_to_editor(state: &mut AppState, tx: &mut Tx, sql: &str) {
    if !can_apply(state) {
        return;
    }
    if state.sql.doc() != sql {
        let end = state.sql.doc().len();
        state.sql.push_history();
        state.sql.replace_range(0, end, sql);
        state.sql.set_main_caret(sql.len());
    }
    state.result_focused = false;
    state.sql.focus();
    tx.focus("sql-editor-scroll", tx.by_keys());
}

fn select(state: &mut AppState, tx: &mut Tx, request: &Rc<Request>, action: Action) {
    if !state.query_favorite_menu.matches(request) {
        return;
    }
    let saved = request.saved(state);
    state.query_favorite_menu.clear();
    let Some(saved) = saved else { return };
    match action {
        Action::Open => super::open_toolbar_favorite(state, tx, &saved),
        Action::Apply => apply_to_editor(state, tx, &saved.sql),
        Action::Copy => {
            tx.copy(saved.sql);
            tx.focus(TRIGGER, tx.by_keys());
        }
    }
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.query_favorite_menu.current.as_ref().filter(|r| r.owns(state))
    else { return };
    let open = Rc::clone(request);
    let apply = Rc::clone(request);
    let copy = Rc::clone(request);
    let close = Rc::clone(request);
    let _ = context_menu::<AppState>(
        MENU, rune::el().size(0.0, 0.0).a11y_hidden(), Some(request.point),
    )
    .min_width(180.0)
    .item(Item::new(t("query.openInNewTab")).on_select_tx(move |s, tx| select(s, tx, &open, Action::Open)))
    .item(Item::new(t("query.applySql")).disabled(!can_apply(state))
        .on_select_tx(move |s, tx| select(s, tx, &apply, Action::Apply)))
    .item(Item::new(t("common.copySql")).on_select_tx(move |s, tx| select(s, tx, &copy, Action::Copy)))
    .on_close(move |s| dismiss(s, &close))
    .build(kit(dark), layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::WorkspaceApi;

    #[test]
    fn delayed_dismiss_cannot_take_the_new_menu_and_wrong_route_is_retired() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("fixture".into());
        state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(QuerySidebarPanel::Favorites);
        let make = || Rc::new(Request {
            owner: state.query_editor_viewport().unwrap(),
            connection: "fixture".into(),
            favorite: FavoriteSpec { id: "one".into(), title: "Saved".into(),
                connection: "fixture".into(), sql: "SELECT 1".into() },
            point: PointerPress { x: 10.0, y: 20.0 },
        });
        let first = make();
        let second = make();
        state.query_favorite_menu.current = Some(second.clone());
        dismiss(&mut state, &first);
        assert!(state.query_favorite_menu.matches(&second));
        assert!(state.query_favorite_menu.restore.is_none());
        state.close_query_sidebar();
        assert!(!active(&state));
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(!state.query_favorite_menu.matches(&second));
        assert!(state.query_favorite_menu.restore.is_none());
    }
}
