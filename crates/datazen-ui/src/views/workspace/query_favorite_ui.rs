//! Unpersisted read-only menu for one saved Favorite in the mounted Query Library.
use std::rc::Rc;

use datazen_ui_api::{
    AdapterJob, FavoriteSpec, ToolbarFavoritesError, ToolbarFavoritesOwner,
    ToolbarFavoritesSnapshot,
};
use rune::{El, PointerPress, Tx};

use crate::{
    i18n::t,
    query_editor_tabs::QueryEditorViewport,
    state_def::AppState,
    types::QuerySidebarPanel,
    ui::{
        kit::kit,
        menu::{context_menu, Item},
    },
};

const TRIGGER: &str = "query-library-favorites-toggle";
const MENU: &str = "query-favorites-row-menu";

#[derive(Clone)]
pub(crate) enum FavoriteRow {
    Legacy(FavoriteSpec),
    Scoped {
        generation: u64,
        root: [u8; 32],
        artifact: [u8; 32],
        version: [u8; 32],
    },
}

struct Lease {
    editor: Option<QueryEditorViewport>,
    owner: ToolbarFavoritesOwner,
}

impl Lease {
    fn live(state: &AppState) -> Option<Self> {
        let editor = if state.sql_search_open() {
            None
        } else {
            Some(
                state
                    .query_editor_viewport()
                    .filter(|v| v.owns_current_query(state))?,
            )
        };
        let owner = state
            .desktop
            .native_toolbar_favorites_owner()
            .filter(|owner| {
                state.desktop_connection.as_deref() == Some(owner.connection_id.as_str())
            })?;
        Some(Self { editor, owner })
    }

    fn current(&self, state: &AppState) -> bool {
        match &self.editor {
            None => state.sql_search_open(),
            Some(editor) => editor.owns_current_query(state),
        }
    }
}

#[derive(Default)]
pub(crate) struct ScopedRead {
    // This counter is never reset when the dock, owner or pending read changes.
    generation: u64,
    lease: Option<Lease>,
    pending: bool,
    result: Option<Result<ToolbarFavoritesSnapshot, ToolbarFavoritesError>>,
}

pub(crate) enum Rows {
    Legacy(Vec<FavoriteSpec>),
    Pending,
    Unavailable,
    Scoped {
        generation: u64,
        root: [u8; 32],
        rows: Vec<(FavoriteSpec, [u8; 32], [u8; 32])>,
    },
}

pub(crate) fn retire_dock(state: &mut AppState) {
    state.query_favorite_menu.clear();
    let generation = state.toolbar_favorites_read.generation.wrapping_add(1);
    state.toolbar_favorites_read = ScopedRead {
        generation,
        ..ScopedRead::default()
    };
}

pub(super) fn scoped(state: &AppState) -> bool {
    state.desktop.supports_native_toolbar_favorites()
}

fn showing(state: &AppState) -> bool {
    state.sql_search_open()
        || (state.active == crate::types::Section::Workspace
            && state.query_sidebar_shows(QuerySidebarPanel::Favorites))
}

fn snapshot(state: &AppState) -> Option<&ToolbarFavoritesSnapshot> {
    let read = &state.toolbar_favorites_read;
    let lease = read.lease.as_ref()?;
    let live = Lease::live(state)?;
    if !showing(state) || !lease.current(state) || lease.owner != live.owner {
        return None;
    }
    read.result.as_ref()?.as_ref().ok()
}

pub(crate) fn rows(state: &AppState) -> Rows {
    if !scoped(state) {
        return Rows::Legacy(state.host_favorites());
    }
    if let Some(snapshot) = snapshot(state) {
        return Rows::Scoped {
            generation: state.toolbar_favorites_read.generation,
            root: snapshot.root_instance,
            rows: snapshot
                .rows
                .iter()
                .map(|r| (r.favorite.clone(), r.artifact, r.version))
                .collect(),
        };
    }
    let read = &state.toolbar_favorites_read;
    if read.pending || (read.lease.is_none() && Lease::live(state).is_some()) {
        Rows::Pending
    } else {
        Rows::Unavailable
    }
}

pub(super) fn can_refresh(state: &AppState) -> bool {
    scoped(state) && showing(state) && Lease::live(state).is_some()
}

pub(super) fn manual_refresh(state: &mut AppState) {
    if !state.toolbar_favorites_read.pending {
        refresh(state);
    }
}

pub(crate) fn refresh(state: &mut AppState) {
    if !scoped(state) || !showing(state) {
        return;
    }
    retire_dock(state);
    let Some(lease) = Lease::live(state) else {
        return;
    };
    let generation = state.toolbar_favorites_read.generation;
    let pending = state.desktop.begin_job(AdapterJob::ReadToolbarFavorites {
        generation,
        owner: lease.owner.clone(),
    });
    let read = &mut state.toolbar_favorites_read;
    read.lease = Some(lease);
    read.pending = pending;
    if !pending {
        read.result = Some(Err(ToolbarFavoritesError::Unavailable));
    }
}

pub(crate) fn deliver(
    state: &mut AppState,
    generation: u64,
    result: Result<ToolbarFavoritesSnapshot, ToolbarFavoritesError>,
) {
    let read = &state.toolbar_favorites_read;
    if !read.pending || read.generation != generation {
        return;
    }
    let live = Lease::live(state);
    let valid = showing(state)
        && read
            .lease
            .as_ref()
            .zip(live.as_ref())
            .is_some_and(|(saved, now)| saved.current(state) && saved.owner == now.owner);
    if !valid {
        retire_dock(state);
        return;
    }
    let read = &mut state.toolbar_favorites_read;
    read.pending = false;
    read.result = Some(match result {
        Ok(snapshot) if live.as_ref().is_some_and(|l| snapshot.owner == l.owner) => Ok(snapshot),
        Ok(_) => Err(ToolbarFavoritesError::SessionChanged),
        Err(error) => Err(error),
    });
}

impl FavoriteRow {
    pub(crate) fn saved(&self, state: &AppState) -> Option<FavoriteSpec> {
        match self {
            Self::Legacy(shown) if !scoped(state) => state
                .host_favorites()
                .into_iter()
                .find(|favorite| favorite.id == shown.id)
                .filter(|favorite| favorite == shown),
            Self::Scoped {
                generation,
                root,
                artifact,
                version,
            } if scoped(state) && *generation == state.toolbar_favorites_read.generation => {
                let snapshot =
                    snapshot(state).filter(|snapshot| &snapshot.root_instance == root)?;
                snapshot
                    .rows
                    .iter()
                    .find(|row| &row.artifact == artifact && &row.version == version)
                    .map(|row| row.favorite.clone())
            }
            _ => None,
        }
    }

    pub(super) fn open(&self, state: &mut AppState, tx: &mut Tx) {
        if let Some(saved) = self.saved(state) {
            super::open_toolbar_favorite(state, tx, saved);
        }
    }

    pub(super) fn delete(&self, state: &mut AppState) {
        let Some(saved) = self.saved(state) else {
            return;
        };
        let refresh_scoped = scoped(state);
        match state.desktop.delete_favorite(&saved.id) {
            Ok(()) => {
                state.favorite_error = None;
                if refresh_scoped {
                    refresh(state);
                }
            }
            Err(_) => state.favorite_error = Some(t("common.error").to_owned()),
        }
    }
}

struct Request {
    owner: QueryEditorViewport,
    connection: String,
    favorite: FavoriteRow,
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
        self.favorite.saved(state)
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
        self.current
            .as_ref()
            .is_some_and(|live| Rc::ptr_eq(live, request))
    }
}

pub(super) fn open_menu(
    state: &mut AppState,
    owner: &QueryEditorViewport,
    connection: &str,
    favorite: &FavoriteRow,
    point: PointerPress,
) {
    let request = Request {
        owner: owner.clone(),
        connection: connection.to_owned(),
        favorite: favorite.clone(),
        point,
    };
    if request.saved(state).is_none() {
        return;
    }
    state.dismiss_query_point_menus();
    state.set_query_snippet_menu_owner(None);
    state.query_favorite_menu.current = Some(Rc::new(request));
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .query_favorite_menu
        .current
        .as_ref()
        .is_some_and(|request| request.owns(state))
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let read = &state.toolbar_favorites_read;
    let live = if scoped(state) && showing(state) {
        Lease::live(state)
    } else {
        None
    };
    let changed = match (read.lease.as_ref(), live.as_ref()) {
        (Some(saved), Some(now)) => !saved.current(state) || saved.owner != now.owner,
        (None, None) => false,
        _ => true,
    };
    if changed {
        if live.is_some() {
            refresh(state);
        } else {
            retire_dock(state);
        }
    }
    if state.toolbar_favorites_read.pending {
        tx.wake_after(std::time::Duration::from_millis(40));
    }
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
    changed || stale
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
enum Action {
    Open,
    Apply,
    Copy,
}

pub(crate) fn can_apply(state: &AppState) -> bool {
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
    state.remember_saved_query(sql);
    state.results.focused = false;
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
        Action::Open => super::open_toolbar_favorite(state, tx, saved),
        Action::Apply => apply_to_editor(state, tx, &saved.sql),
        Action::Copy => {
            tx.copy(saved.sql);
            tx.focus(TRIGGER, tx.by_keys());
        }
    }
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state
        .query_favorite_menu
        .current
        .as_ref()
        .filter(|r| r.owns(state))
    else {
        return;
    };
    let open = Rc::clone(request);
    let apply = Rc::clone(request);
    let copy = Rc::clone(request);
    let close = Rc::clone(request);
    let _ = context_menu::<AppState>(
        MENU,
        rune::el().size(0.0, 0.0).a11y_hidden(),
        Some(request.point),
    )
    .min_width(180.0)
    .item(
        Item::new(t("query.openInNewTab"))
            .on_select_tx(move |s, tx| select(s, tx, &open, Action::Open)),
    )
    .item(
        Item::new(t("query.applySql"))
            .disabled(!can_apply(state))
            .on_select_tx(move |s, tx| select(s, tx, &apply, Action::Apply)),
    )
    .item(
        Item::new(t("common.copySql"))
            .on_select_tx(move |s, tx| select(s, tx, &copy, Action::Copy)),
    )
    .on_close(move |s| dismiss(s, &close))
    .build(kit(dark), layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, TablePage, WorkspaceApi};

    #[test]
    fn delayed_dismiss_cannot_take_the_new_menu_and_wrong_route_is_retired() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("fixture".into());
        state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(QuerySidebarPanel::Favorites);
        let make = || {
            Rc::new(Request {
                owner: state.query_editor_viewport().unwrap(),
                connection: "fixture".into(),
                favorite: FavoriteRow::Legacy(FavoriteSpec {
                    id: "one".into(),
                    title: "Saved".into(),
                    connection: "fixture".into(),
                    sql: "SELECT 1".into(),
                }),
                point: PointerPress { x: 10.0, y: 20.0 },
            })
        };
        let first = make();
        let second = make();
        state.query_favorite_menu.current = Some(second.clone());
        dismiss(&mut state, &first);
        assert!(state.query_favorite_menu.matches(&second));
        assert!(state.query_favorite_menu.restore.is_none());
        assert!(active(&state));
        state.close_query_sidebar();
        assert!(!active(&state));
        assert!(state.query_favorite_menu.current.is_none());
        assert!(state.query_favorite_menu.restore.is_none());
        assert!(!poll(&mut state, &mut Tx::default()));

        // Leaving the workspace without closing the dock still needs the
        // polling fallback to retire a menu from the previous route.
        state.select_query_sidebar(QuerySidebarPanel::Favorites);
        state.query_favorite_menu.current = Some(second.clone());
        assert!(active(&state));
        state.active = crate::types::Section::Settings;
        assert!(!active(&state));
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(!state.query_favorite_menu.matches(&second));
        assert!(state.query_favorite_menu.restore.is_none());
    }

    struct Probe {
        owner: Rc<std::cell::RefCell<Option<ToolbarFavoritesOwner>>>,
        jobs: Rc<std::cell::RefCell<Vec<u64>>>,
    }

    datazen_ui_api::default_desktop_ports!(Probe, except SqlWorkspacePort);

    impl datazen_ui_api::ports::ConnectionPort for Probe {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            panic!("favorites probe unexpectedly listed connections")
        }
    }

    impl datazen_ui_api::ports::SqlWorkspacePort for Probe {
        fn supports_native_toolbar_favorites(&self) -> bool {
            true
        }

        fn native_toolbar_favorites_owner(&self) -> Option<ToolbarFavoritesOwner> {
            self.owner.borrow().clone()
        }

        fn favorites(&self) -> Result<Vec<FavoriteSpec>, String> {
            panic!("scoped UI must not call the legacy Favorites list")
        }
    }

    impl datazen_ui_api::ports::TablePort for Probe {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("favorites probe unexpectedly read a table")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("favorites probe unexpectedly committed cells")
        }
    }

    impl datazen_ui_api::DesktopAdapter for Probe {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            if let AdapterJob::ReadToolbarFavorites { generation, owner } = job {
                assert!(self.owner.borrow().as_ref() == Some(&owner));
                self.jobs.borrow_mut().push(generation);
                return true;
            }
            false
        }
    }

    #[test]
    fn scoped_rows_fail_closed_on_owner_or_generation_change_without_touching_history() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("fixture".into());
        state.active = crate::types::Section::Workspace;
        state.open_query_tab("Query").unwrap();
        let owner = ToolbarFavoritesOwner {
            connection_id: "fixture".into(),
            session_generation: 11,
            attachment_token: "synthetic-admission".into(),
        };
        let holder = Rc::new(std::cell::RefCell::new(Some(owner.clone())));
        let jobs = Rc::new(std::cell::RefCell::new(Vec::new()));
        state.desktop = Box::new(Probe {
            owner: holder.clone(),
            jobs: jobs.clone(),
        });
        use crate::query_history_state::QueryLibraryDock::*;
        state.open_query_library_dock(Favorites);
        let mut tx = Tx::default();
        assert!(poll(&mut state, &mut tx));
        assert!(matches!(rows(&state), Rows::Pending));
        assert!(!poll(&mut state, &mut tx));
        assert_eq!(jobs.borrow().len(), 1);
        let first = jobs.borrow()[0];
        let response = ToolbarFavoritesSnapshot {
            owner,
            root_instance: [7; 32],
            rows: vec![datazen_ui_api::ToolbarFavoriteRow {
                favorite: FavoriteSpec {
                    id: "one".into(),
                    title: "Saved".into(),
                    connection: "fixture".into(),
                    sql: "SELECT 1".into(),
                },
                artifact: [8; 32],
                version: [9; 32],
            }],
        };
        deliver(&mut state, first, Ok(response.clone()));
        let row = FavoriteRow::Scoped {
            generation: first,
            root: [7; 32],
            artifact: [8; 32],
            version: [9; 32],
        };
        assert!(row.saved(&state).is_some());

        state.open_query_library_dock(History);
        assert!(
            row.saved(&state).is_some(),
            "independent History must not rebase Favorites"
        );
        manual_refresh(&mut state);
        assert!(state.query_library_dock_is_open(History));
        assert!(row.saved(&state).is_none());
        deliver(&mut state, first, Ok(response.clone()));
        assert!(matches!(rows(&state), Rows::Pending));
        let second = jobs.borrow()[1];
        deliver(&mut state, second, Err(ToolbarFavoritesError::RootChanged));
        assert!(matches!(rows(&state), Rows::Unavailable));

        *holder.borrow_mut() = None;
        assert!(poll(&mut state, &mut tx));
        assert!(matches!(rows(&state), Rows::Unavailable));
        *holder.borrow_mut() = Some(response.owner.clone());
        assert!(poll(&mut state, &mut tx));
        let third = jobs.borrow()[2];
        state.close_query_library_dock(Favorites);
        state.open_query_library_dock(Favorites);
        deliver(&mut state, third, Ok(response.clone()));
        assert!(matches!(rows(&state), Rows::Pending));
        assert!(row.saved(&state).is_none());
        assert!(state.query_library_dock_is_open(History));

        // The navigator search owns a fresh read, independent of the editor dock.
        state.open_sql_search();
        let library_generation = *jobs.borrow().last().unwrap();
        assert_ne!(third, library_generation);
        deliver(&mut state, third, Ok(response.clone()));
        assert!(matches!(rows(&state), Rows::Pending));
        deliver(&mut state, library_generation, Ok(response));
        let library_row = FavoriteRow::Scoped {
            generation: library_generation,
            root: [7; 32],
            artifact: [8; 32],
            version: [9; 32],
        };
        assert_eq!(library_row.saved(&state).unwrap().title, "Saved");
        assert!(row.saved(&state).is_none());
        *holder.borrow_mut() = None;
        assert!(library_row.saved(&state).is_none());
    }
}
