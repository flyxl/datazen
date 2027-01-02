use std::{borrow::Cow, rc::Rc};

use datazen_ui_api::{
    AdapterJob, FavoriteSpec, ToolbarFavoriteRow, ToolbarFavoritesError, ToolbarFavoritesOwner,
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
                state.connection.desktop_connection.as_deref() == Some(owner.connection_id.as_str())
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
    generation: u64,
    lease: Option<Lease>,
    pending: bool,
    result: Option<Result<ToolbarFavoritesSnapshot, ToolbarFavoritesError>>,
}

pub(crate) enum Rows<'a> {
    Legacy(Vec<FavoriteSpec>),
    Pending,
    Unavailable,
    Scoped {
        generation: u64,
        root: [u8; 32],
        rows: &'a [ToolbarFavoriteRow],
    },
}

impl<'a> Rows<'a> {
    pub(crate) fn entries(self) -> impl Iterator<Item = (Cow<'a, FavoriteSpec>, FavoriteRow)> {
        let (legacy, scoped) = match self {
            Self::Legacy(rows) => (Some(rows), None),
            Self::Scoped {
                generation,
                root,
                rows,
            } => (None, Some((generation, root, rows))),
            Self::Pending | Self::Unavailable => (None, None),
        };
        legacy
            .into_iter()
            .flatten()
            .map(|row| (Cow::Owned(row.clone()), FavoriteRow::Legacy(row)))
            .chain(scoped.into_iter().flat_map(|(generation, root, rows)| {
                rows.iter().map(move |row| {
                    (
                        Cow::Borrowed(&row.favorite),
                        FavoriteRow::Scoped {
                            generation,
                            root,
                            artifact: row.artifact,
                            version: row.version,
                        },
                    )
                })
            }))
    }
}

pub(crate) fn retire_dock(state: &mut AppState) {
    state.query.query_favorite_menu.clear();
    let generation = state.query.toolbar_favorites_read.generation.wrapping_add(1);
    state.query.toolbar_favorites_read = ScopedRead {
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
    let read = &state.query.toolbar_favorites_read;
    let lease = read.lease.as_ref()?;
    let live = Lease::live(state)?;
    if !showing(state) || !lease.current(state) || lease.owner != live.owner {
        return None;
    }
    read.result.as_ref()?.as_ref().ok()
}

pub(crate) fn rows(state: &AppState) -> Rows<'_> {
    if !scoped(state) {
        return Rows::Legacy(state.host_favorites());
    }
    if let Some(snapshot) = snapshot(state) {
        return Rows::Scoped {
            generation: state.query.toolbar_favorites_read.generation,
            root: snapshot.root_instance,
            rows: &snapshot.rows,
        };
    }
    let read = &state.query.toolbar_favorites_read;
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
    if !state.query.toolbar_favorites_read.pending {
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
    let generation = state.query.toolbar_favorites_read.generation;
    let pending = state.desktop.begin_job(AdapterJob::ReadToolbarFavorites {
        generation,
        owner: lease.owner.clone(),
    });
    let read = &mut state.query.toolbar_favorites_read;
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
    let read = &state.query.toolbar_favorites_read;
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
    let read = &mut state.query.toolbar_favorites_read;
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
            } if scoped(state) && *generation == state.query.toolbar_favorites_read.generation => {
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
                state.query.favorite_error = None;
                if refresh_scoped {
                    refresh(state);
                }
            }
            Err(_) => state.query.favorite_error = Some(t("common.error").to_owned()),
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
            && state.connection.desktop_connection.as_deref() == Some(self.connection.as_str())
            && state.query_sidebar_shows(QuerySidebarPanel::Favorites)
            && state.query.active_editor.sql.composition().is_none()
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
    state.query.query_favorite_menu.current = Some(Rc::new(request));
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .query.query_favorite_menu
        .current
        .as_ref()
        .is_some_and(|request| request.owns(state))
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let read = &state.query.toolbar_favorites_read;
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
    if state.query.toolbar_favorites_read.pending {
        tx.wake_after(std::time::Duration::from_millis(40));
    }
    let stale = state.query.query_favorite_menu.current.is_some() && !active(state);
    if stale {
        state.query.query_favorite_menu.clear();
    }
    if let Some(request) = state.query.query_favorite_menu.restore.take() {
        if tx.by_keys() && request.owns(state) {
            tx.focus(TRIGGER, true);
        }
        return true;
    }
    changed || stale
}

fn dismiss(state: &mut AppState, request: &Rc<Request>) {
    if !state.query.query_favorite_menu.matches(request) {
        return;
    }
    state.query.query_favorite_menu.current = None;
    if request.owns(state) {
        state.query.query_favorite_menu.restore = Some(Rc::clone(request));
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
        && state.connection.connect_loading.is_none()
        && !state.connection.connection_dialog_open
        && !state.connection.import_dialog_open
        && state.query.sql_close_request.is_none()
        && state.shell.running_close_request.is_none()
        && state.query.query_database_picker_tab.is_none()
        && !state.query.query_database_switch.busy()
        && !state.query_review_pending()
        && !state.global_query_history_active()
}

fn apply_to_editor(state: &mut AppState, tx: &mut Tx, sql: &str) {
    if !can_apply(state) {
        return;
    }
    if state.query.active_editor.sql.doc() != sql {
        let end = state.query.active_editor.sql.doc().len();
        state.query.active_editor.sql.push_history();
        state.query.active_editor.sql.replace_range(0, end, sql);
        state.query.active_editor.sql.set_main_caret(sql.len());
    }
    state.remember_saved_query(sql);
    state.query.active_editor.results.focused = false;
    state.query.active_editor.sql.focus();
    tx.focus("sql-editor-scroll", tx.by_keys());
}

fn select(state: &mut AppState, tx: &mut Tx, request: &Rc<Request>, action: Action) {
    if !state.query.query_favorite_menu.matches(request) {
        return;
    }
    let saved = request.saved(state);
    state.query.query_favorite_menu.clear();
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
        .query.query_favorite_menu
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
mod tests;
