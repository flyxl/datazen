//! Connection-scoped history for the live query sidebar.
use crate::state_def::AppState;
use crate::types::{QuerySidebarPanel, Section};
use crate::views::query::query_sidebar_section::HistoryScope;
use datazen_ui_api::{
    AdapterJob, QueryHistorySnapshot, ToolbarQueryHistoryEntry, ToolbarQueryHistoryScope,
    ToolbarQueryHistorySearchError, ToolbarQueryHistorySearchPage,
    ToolbarQueryHistorySearchRequest, TOOLBAR_QUERY_HISTORY_SEARCH_MAX_BYTES,
};
use rune::TextEdit;

#[derive(Default)]
pub(crate) struct QueryHistoryState {
    pub(crate) generation: u32,
    pub(crate) row_menu: Option<HistoryMenu>,
    pub(crate) row_epoch: u64,
    pub pending: bool,
    pub scope: HistoryScope,
    pub search: TextEdit,
    pub result: Option<Result<QueryHistorySnapshot, String>>,
    toolbar: ToolbarSearch,
}

pub(crate) type SearchResult =
    Result<ToolbarQueryHistorySearchPage, ToolbarQueryHistorySearchError>;

#[derive(Default)]
struct ToolbarSearch {
    opted_in: bool,
    initial_scope: HistoryScope,
    initial_text: String,
    lease: Option<SearchLease>,
    due: Option<f64>,
    response: Option<SearchResult>,
}

struct SearchLease {
    editor: crate::query_editor_tabs::QueryEditorViewport,
    session: Option<u32>,
    attachment: Option<String>,
    request: ToolbarQueryHistorySearchRequest,
}

pub(crate) struct HistoryMenu {
    pub(crate) owner: crate::query_editor_tabs::QueryEditorViewport,
    pub(crate) connection: String,
    pub(crate) generation: u32,
    pub(crate) id: String,
    pub(crate) point: rune::PointerPress,
}

impl AppState {
    pub(crate) fn history_record_sql(&self, id: &str) -> Option<&str> {
        let entries: &[ToolbarQueryHistoryEntry] = if self.uses_toolbar_history_search() {
            &self
                .current_toolbar_history_search()?
                .as_ref()
                .ok()?
                .entries
        } else {
            &self.query_history.result.as_ref()?.as_ref().ok()?.entries
        };
        let mut rows = entries
            .iter()
            .map(|row| &row.record)
            .filter(|row| row.id == id);
        let first = rows.next()?;
        (!id.is_empty() && rows.next().is_none()).then_some(first.sql.as_str())
    }

    pub(crate) fn owns_history_row(&self, request: &HistoryMenu) -> bool {
        self.owns_history_selection(
            &request.owner,
            &request.connection,
            request.generation,
            &request.id,
        )
    }

    fn owns_history_selection(
        &self,
        owner: &crate::query_editor_tabs::QueryEditorViewport,
        connection: &str,
        generation: u32,
        id: &str,
    ) -> bool {
        owner.owns_current_query(self)
            && self.query_sidebar_shows(QuerySidebarPanel::History)
            && !self.query_history.pending
            && self.query_history.generation == generation
            && self.desktop_connection.as_deref() == Some(connection)
            && self.history_record_sql(id).is_some()
    }

    pub(crate) fn can_apply_toolbar_history(&self) -> bool {
        self.sql.composition().is_none()
            && !self.native_query_selected()
            && self.query_loading.is_none()
    }

    /// Apply only to the editor and History generation that rendered this row.
    /// The history lookup deliberately uses the stable ID, not a painted index/preview.
    pub(crate) fn apply_toolbar_history(
        &mut self,
        owner: &crate::query_editor_tabs::QueryEditorViewport,
        connection: &str,
        generation: u32,
        id: &str,
        tx: &mut rune::Tx,
    ) -> bool {
        if !self.session_open()
            || !self.owns_history_selection(owner, connection, generation, id)
            || !self.can_apply_toolbar_history()
        {
            return false;
        }
        let Some(sql) = self.history_record_sql(id).map(str::to_owned) else {
            return false;
        };
        if self.sql.doc() != sql {
            // Snapshot before any range/caret change, as the formatter does.
            // Undo restores the old document and its actual selection in one step.
            let end = self.sql.doc().len();
            self.sql.push_history();
            self.sql.replace_range(0, end, &sql);
            self.sql.set_main_caret(sql.len());
        }
        self.results.focused = false;
        self.sql.focus();
        tx.focus("sql-editor-scroll", false);
        true
    }

    pub(crate) fn active_history_menu(&self) -> Option<&HistoryMenu> {
        self.query_history
            .row_menu
            .as_ref()
            .filter(|request| self.owns_history_row(request))
    }
}
impl QueryHistoryState {
    pub fn reset(&mut self) {
        self.invalidate_projection();
        self.toolbar.opted_in = false;
        self.toolbar.initial_scope = self.scope;
        self.toolbar.initial_text.clone_from(&self.search.text);
    }

    fn invalidate_projection(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.toolbar.lease = None;
        self.toolbar.due = None;
        self.toolbar.response = None;
        self.pending = false;
        self.row_menu = None;
        self.result = None;
    }

    pub fn reset_context(&mut self) {
        self.scope = HistoryScope::Current;
        self.search.clear();
        self.reset();
    }

    pub fn deliver(&mut self, generation: u32, result: Result<QueryHistorySnapshot, String>) {
        if self.pending && generation == self.generation {
            self.pending = false;
            self.result = Some(result);
        }
    }
}

/// The two independent docks. Saved Snippets retains its legacy drawer;
/// the Query toolbar's transient Snippets popup has its own owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QueryLibraryDock {
    Favorites,
    History,
}

impl QueryLibraryDock {
    fn from_sidebar(panel: QuerySidebarPanel) -> Option<Self> {
        match panel {
            QuerySidebarPanel::Favorites => Some(Self::Favorites),
            QuerySidebarPanel::History => Some(Self::History),
            QuerySidebarPanel::Snippets => None,
        }
    }

    fn sidebar(self) -> QuerySidebarPanel {
        match self {
            Self::Favorites => QuerySidebarPanel::Favorites,
            Self::History => QuerySidebarPanel::History,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct QueryLibraryDocks {
    favorites: bool,
    history: bool,
}

impl QueryLibraryDocks {
    fn is_open(self, dock: QueryLibraryDock) -> bool {
        match dock {
            QueryLibraryDock::Favorites => self.favorites,
            QueryLibraryDock::History => self.history,
        }
    }

    fn set(&mut self, dock: QueryLibraryDock, open: bool) {
        match dock {
            QueryLibraryDock::Favorites => self.favorites = open,
            QueryLibraryDock::History => self.history = open,
        }
    }
}

impl AppState {
    fn current_query_accepts_library_action(&self) -> bool {
        self.active == Section::Workspace && self.tabs.selected_query().is_some()
    }

    pub(crate) fn query_sidebar_shows(&self, panel: QuerySidebarPanel) -> bool {
        if let Some(docks) = self.query_library_docks {
            return QueryLibraryDock::from_sidebar(panel).is_some_and(|dock| docks.is_open(dock));
        }
        self.query_sidebar_open && self.query_sidebar_panel == panel
    }

    pub(crate) fn query_sidebar_has_splitter(&self) -> bool {
        self.current_query_accepts_library_action()
            && (self.query_sidebar_shows(QuerySidebarPanel::Favorites)
                ^ self.query_sidebar_shows(QuerySidebarPanel::History)
                || self.query_sidebar_shows(QuerySidebarPanel::Snippets))
    }

    fn invalidate_query_sidebar_drag(&mut self) {
        self.query_sidebar_drag_epoch = self.query_sidebar_drag_epoch.wrapping_add(1);
        if self.splitter_preview.as_ref().is_some_and(|(key, _)| {
            key == crate::constants::QUERY_SIDEBAR_WIDTH_KEY
                || key == crate::constants::QUERY_HISTORY_HEIGHT_KEY
        }) {
            self.splitter_preview = None;
        }
    }

    /// Opt-in renderer API; the old exclusive drawer must not call this.
    pub(crate) fn query_library_dock_is_open(&self, dock: QueryLibraryDock) -> bool {
        self.query_sidebar_shows(dock.sidebar())
    }

    fn adopt_query_library_docks(&mut self) -> &mut QueryLibraryDocks {
        if self.query_library_docks.is_none() {
            let favorites = self.query_library_dock_is_open(QueryLibraryDock::Favorites);
            let history = self.query_library_dock_is_open(QueryLibraryDock::History);
            self.query_library_docks = Some(QueryLibraryDocks { favorites, history });
            self.query_sidebar_open = false;
        }
        self.query_library_docks
            .as_mut()
            .expect("docks were just adopted")
    }

    pub(crate) fn open_query_library_dock(&mut self, dock: QueryLibraryDock) {
        if !self.current_query_accepts_library_action() {
            return;
        }
        let was_open = self.query_library_dock_is_open(dock);
        if !was_open {
            self.invalidate_query_sidebar_drag();
        }
        self.adopt_query_library_docks().set(dock, true);
        if dock == QueryLibraryDock::History && !was_open {
            self.refresh_query_history_if_open();
        }
    }

    pub(crate) fn close_query_library_dock(&mut self, dock: QueryLibraryDock) {
        if !self.current_query_accepts_library_action() || !self.query_library_dock_is_open(dock) {
            return;
        }
        self.invalidate_query_sidebar_drag();
        self.adopt_query_library_docks().set(dock, false);
        self.retire_query_library_dock(dock);
    }

    pub(crate) fn toggle_query_library_dock(&mut self, dock: QueryLibraryDock) {
        if self.query_library_dock_is_open(dock) {
            self.close_query_library_dock(dock);
        } else {
            self.open_query_library_dock(dock);
        }
    }

    fn retire_query_library_dock(&mut self, dock: QueryLibraryDock) {
        match dock {
            QueryLibraryDock::Favorites => {
                crate::views::workspace::query_favorite_ui::retire_dock(self)
            }
            QueryLibraryDock::History => {
                self.retire_toolbar_history_clear();
                self.query_history.reset();
            }
        }
    }

    // The saved-only Snippets drawer and the old whole-drawer close retain
    // exclusive semantics. Do not use the latter for an individual dock X.
    fn retire_query_library_docks(&mut self) {
        let Some(docks) = self.query_library_docks.take() else {
            return;
        };
        for dock in [QueryLibraryDock::Favorites, QueryLibraryDock::History] {
            if docks.is_open(dock) {
                self.retire_query_library_dock(dock);
            }
        }
    }

    pub(crate) fn close_query_sidebar(&mut self) {
        if !self.current_query_accepts_library_action()
            || (!self.query_sidebar_open && self.query_library_docks.is_none())
        {
            return;
        }
        if self.query_library_docks.is_none()
            && self.query_sidebar_shows(QuerySidebarPanel::History)
        {
            self.retire_query_library_dock(QueryLibraryDock::History);
        }
        if self.query_library_docks.is_none()
            && self.query_sidebar_shows(QuerySidebarPanel::Favorites)
        {
            crate::views::workspace::query_favorite_ui::retire_dock(self);
        }
        self.retire_query_library_docks();
        self.query_sidebar_open = false;
        // Cancel only this region's transient drag if another input closes
        // its pane, leaving the user's saved width and other splits alone.
        self.invalidate_query_sidebar_drag();
    }

    pub(crate) fn select_query_sidebar(&mut self, panel: QuerySidebarPanel) {
        if !self.current_query_accepts_library_action() {
            return;
        }
        // For example Navigator reveals History without toggling Favorites
        // off in the future dual renderer. Older renderers stay exclusive.
        if self.query_library_docks.is_some() {
            if let Some(dock) = QueryLibraryDock::from_sidebar(panel) {
                self.open_query_library_dock(dock);
                return;
            }
        }
        if self.query_library_docks.is_none()
            && self.query_sidebar_shows(QuerySidebarPanel::History)
            && panel != QuerySidebarPanel::History
        {
            self.retire_query_library_dock(QueryLibraryDock::History);
        }
        if self.query_library_docks.is_none()
            && self.query_sidebar_shows(QuerySidebarPanel::Favorites)
            && panel != QuerySidebarPanel::Favorites
        {
            crate::views::workspace::query_favorite_ui::retire_dock(self);
        }
        if !self.query_sidebar_shows(panel) {
            self.invalidate_query_sidebar_drag();
        }
        self.retire_query_library_docks();
        self.query_sidebar_open = true;
        self.query_sidebar_panel = panel;
        self.refresh_query_history_if_open();
    }

    pub(crate) fn refresh_query_history_if_open(&mut self) {
        if !self.query_sidebar_shows(QuerySidebarPanel::History) {
            return;
        }
        let use_search = self.uses_toolbar_history_search();
        self.query_history.invalidate_projection();
        if use_search {
            self.query_history.toolbar.opted_in = true;
            return; // The poll scheduler captures the exact selected owner.
        }
        let Some(connection_id) = self.desktop_connection.clone() else {
            return;
        };
        self.query_history.pending = self.desktop.begin_job(AdapterJob::ReadQueryHistory {
            generation: self.query_history.generation,
            connection_id,
        });
        if !self.query_history.pending {
            self.query_history.result =
                Some(Err("Query history is unavailable in this host.".into()));
        }
    }
}

impl AppState {
    pub(crate) fn uses_toolbar_history_search(&self) -> bool {
        // The bundled full-range worker is currently Linux-only. Other
        // targets keep the existing local filter over their legacy snapshot.
        if !cfg!(target_os = "linux") {
            return false;
        }
        let h = &self.query_history;
        h.toolbar.opted_in
            || h.scope == HistoryScope::All
            || !h.search.text.trim().is_empty()
            || h.scope != h.toolbar.initial_scope
            || h.search.text != h.toolbar.initial_text
            || self.should_verify_truncated_current_history()
    }

    fn should_verify_truncated_current_history(&self) -> bool {
        let Some(snapshot) = self
            .query_history
            .result
            .as_ref()
            .and_then(|result| result.as_ref().ok())
        else {
            return false;
        };
        if snapshot.total <= snapshot.entries.len() as u64 {
            return false;
        }
        // Only the real live SQL attachment can verify a potentially false
        // fallback. A generic/fixture adapter retains its legacy snapshot.
        let Some(live) = self
            .live_toolbar_history_lease()
            .filter(|lease| lease.attachment.is_some())
        else {
            return false;
        };
        let Some(database) = live
            .request
            .selected_database
            .as_deref()
            .map(str::trim)
            .filter(|db| {
                !db.is_empty() && !std::path::Path::new(db).is_absolute() && !db.contains('\\')
            })
        else {
            return false;
        };
        !snapshot
            .entries
            .iter()
            .any(|row| row.record.database.as_deref() == Some(database))
    }

    fn live_toolbar_history_lease(&self) -> Option<SearchLease> {
        if !self.session_open()
            || !self.query_sidebar_shows(QuerySidebarPanel::History)
            || self.database_row_er_foreground()
        {
            return None;
        }
        let editor = self
            .query_editor_viewport()
            .filter(|editor| editor.owns_current_query(self))?;
        let connection_id = self.desktop_connection.clone()?;
        let attachment = self
            .desktop
            .native_navigator_objects_attachment()
            .filter(|a| a.connection == connection_id);
        let selected_database = self
            .query_database_selection()
            .and_then(|(_, context)| {
                (context.current.connection_id == connection_id).then_some(context.current.database)
            })
            .or_else(|| attachment.as_ref().and_then(|a| a.default_database.clone()));
        let scope = match self.query_history.scope {
            HistoryScope::Current => ToolbarQueryHistoryScope::Current,
            HistoryScope::All => ToolbarQueryHistoryScope::All,
        };
        Some(SearchLease {
            editor,
            session: attachment
                .as_ref()
                .map(|a| a.generation)
                .or(self.navigator_value_search_session_generation),
            attachment: attachment.map(|a| a.attachment_token),
            request: ToolbarQueryHistorySearchRequest {
                connection_id,
                scope,
                selected_database,
                search: self.query_history.search.text.clone(),
            },
        })
    }

    fn matches_toolbar_history_lease(&self, saved: &SearchLease, live: &SearchLease) -> bool {
        saved.editor.owns_current_query(self)
            && saved.session == live.session
            && saved.attachment == live.attachment
            && saved.request == live.request
    }

    pub(crate) fn current_toolbar_history_search(&self) -> Option<&SearchResult> {
        let toolbar = &self.query_history.toolbar;
        let saved = toolbar.lease.as_ref()?;
        let live = self.live_toolbar_history_lease()?;
        self.matches_toolbar_history_lease(saved, &live)
            .then_some(toolbar.response.as_ref()?)
    }

    pub(crate) fn tick_toolbar_history_search(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        if !self.uses_toolbar_history_search()
            || !self.query_sidebar_shows(QuerySidebarPanel::History)
        {
            return false;
        }
        let Some(live) = self.live_toolbar_history_lease() else {
            let h = &mut self.query_history;
            if h.toolbar.lease.is_some() {
                h.invalidate_projection();
                return true;
            }
            return false;
        };
        let same = self
            .query_history
            .toolbar
            .lease
            .as_ref()
            .is_some_and(|saved| self.matches_toolbar_history_lease(saved, &live));
        let h = &mut self.query_history;
        let dirty = !same;
        if !same {
            h.invalidate_projection();
            h.toolbar.opted_in = true;
            h.toolbar.lease = Some(live);
            h.toolbar.due = Some(now + 0.15);
        }
        if h.search.is_composing() {
            // Key handling preserves the existing TextEdit, including its IME.
            // A commit or cancel causes the next input-driven poll.
            if h.pending {
                tx.wake_after(std::time::Duration::from_millis(40));
            }
            return dirty;
        }
        if let Some(due) = h.toolbar.due {
            if now < due {
                tx.wake_at(due);
                return dirty;
            }
            h.toolbar.due = None;
            let request = h
                .toolbar
                .lease
                .as_ref()
                .expect("scheduled search owns a lease")
                .request
                .clone();
            if request.search.len() <= TOOLBAR_QUERY_HISTORY_SEARCH_MAX_BYTES {
                h.pending = self
                    .desktop
                    .begin_job(AdapterJob::SearchToolbarQueryHistory {
                        generation: h.generation,
                        request,
                    });
                if !h.pending {
                    h.toolbar.response = Some(Err(ToolbarQueryHistorySearchError::Unavailable));
                }
            } else {
                h.toolbar.response = Some(Err(ToolbarQueryHistorySearchError::InvalidSearch));
            }
            if h.pending {
                tx.wake_after(std::time::Duration::from_millis(40));
            }
            return true;
        }
        if h.pending {
            tx.wake_after(std::time::Duration::from_millis(40));
        }
        dirty
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn install_toolbar_history_search_fixture(&mut self, result: SearchResult) {
        let lease = self
            .live_toolbar_history_lease()
            .expect("test owns a live toolbar");
        self.query_history.invalidate_projection();
        self.query_history.toolbar.opted_in = true;
        self.query_history.toolbar.lease = Some(lease);
        self.query_history.pending = true;
        self.deliver_toolbar_history_search(self.query_history.generation, result);
    }

    pub(crate) fn deliver_toolbar_history_search(&mut self, generation: u32, result: SearchResult) {
        let Some(live) = self.live_toolbar_history_lease() else {
            return;
        };
        let h = &self.query_history;
        if !h.pending
            || h.generation != generation
            || !h
                .toolbar
                .lease
                .as_ref()
                .is_some_and(|saved| self.matches_toolbar_history_lease(saved, &live))
        {
            return;
        }
        self.query_history.pending = false;
        self.query_history.toolbar.response = Some(result);
    }
}

#[cfg(test)]
mod tests;
