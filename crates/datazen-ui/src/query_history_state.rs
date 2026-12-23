//! Connection-scoped history for the live query sidebar.
use crate::state_def::AppState;
use crate::types::{QuerySidebarPanel, Section};
use crate::views::query::query_sidebar_section::HistoryScope;
use datazen_ui_api::{
    AdapterJob, QueryHistorySnapshot, TabKind, ToolbarQueryHistoryEntry, ToolbarQueryHistoryScope,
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
        self.result_focused = false;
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
        self.active == Section::Workspace
            && self
                .tabs
                .selected()
                .is_some_and(|tab| tab.kind == TabKind::Query)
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
        if self
            .splitter_preview
            .as_ref()
            .is_some_and(|(key, _)| key == crate::constants::QUERY_SIDEBAR_WIDTH_KEY)
        {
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

    pub(crate) fn toggle_query_sidebar(&mut self, panel: QuerySidebarPanel) {
        if !self.current_query_accepts_library_action() {
            return;
        }
        if self.query_library_docks.is_some() {
            if let Some(dock) = QueryLibraryDock::from_sidebar(panel) {
                self.toggle_query_library_dock(dock);
                return;
            }
        }
        if self.query_sidebar_shows(panel) {
            self.close_query_sidebar();
        } else {
            self.select_query_sidebar(panel);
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

    #[cfg(test)]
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
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn toolbar_search_rejects_old_generation_and_old_live_text_before_poll() {
        use datazen_ui_api::{ToolbarQueryHistoryEffectiveScope, WorkspaceApi};

        let mut s = AppState::default();
        s.workspace.connect("local").unwrap();
        s.desktop_connection = Some("history-owner".into());
        s.open_query_tab("Query").unwrap();
        s.select_query_sidebar(QuerySidebarPanel::History);
        assert!(!s.uses_toolbar_history_search());
        s.query_history.search.text = "older".into();
        let mut tx = rune::Tx::default();
        assert!(s.tick_toolbar_history_search(1.0, &mut tx));
        assert!(s.query_history.toolbar.due.is_some());
        assert!(!s.query_history.pending); // Not before the debounce deadline.
        s.query_history.toolbar.due = None;
        s.query_history.pending = true;
        let generation = s.query_history.generation;
        let result = || {
            Ok(ToolbarQueryHistorySearchPage {
                effective_scope: ToolbarQueryHistoryEffectiveScope::All,
                groups: vec![],
                connection_total: 0,
                matched_total: 0,
                entries: vec![],
            })
        };
        s.deliver_toolbar_history_search(generation.wrapping_sub(1), result());
        assert!(s.query_history.pending);
        s.query_history.search.text = "newer".into();
        s.deliver_toolbar_history_search(generation, result());
        assert!(s.query_history.pending);
        assert!(s.current_toolbar_history_search().is_none());
        assert!(s.tick_toolbar_history_search(1.1, &mut tx));
        assert_ne!(s.query_history.generation, generation);
        s.query_history.toolbar.due = None;
        s.query_history.pending = true;
        s.deliver_toolbar_history_search(s.query_history.generation, result());
        assert!(!s.query_history.pending);
        assert!(s.current_toolbar_history_search().is_some());
        let mut search = TextEdit::new("older than fifty");
        search.anchor = 10;
        search.focus = 3;
        s.query_history.search = search;
        let retired = s.query_history.generation;
        s.close_query_sidebar();
        s.select_query_sidebar(QuerySidebarPanel::History);
        assert!(s.uses_toolbar_history_search());
        assert_eq!(
            (
                &*s.query_history.search.text,
                s.query_history.search.anchor,
                s.query_history.search.focus
            ),
            ("older than fifty", 10, 3)
        );
        assert!(s.tick_toolbar_history_search(2.0, &mut tx));
        s.deliver_toolbar_history_search(retired, result());
        assert!(s.current_toolbar_history_search().is_none());
        s.query_history.search.clear();
        assert!(s.uses_toolbar_history_search()); // Clearing is still full range.
        assert!(s.current_toolbar_history_search().is_none());
        s.close_query_sidebar();
        assert!(!s.uses_toolbar_history_search());
        s.query_history.scope = HistoryScope::All;
        s.select_query_sidebar(QuerySidebarPanel::History);
        s.close_query_sidebar();
        s.select_query_sidebar(QuerySidebarPanel::History);
        assert!(s.uses_toolbar_history_search()); // Retained explicit All.
    }

    #[test]
    fn toolbar_history_applies_one_undo_to_exact_live_draft() {
        use datazen_ui_api::{QueryHistoryRecord, ToolbarQueryHistoryEntry, WorkspaceApi};

        let mut s = AppState::default();
        s.active = Section::Workspace;
        s.workspace.connect("local").unwrap();
        s.desktop_connection = Some("history-owner".into());
        let tab = s.open_query_tab("Query").unwrap();
        s.select_query_sidebar(QuerySidebarPanel::History);
        s.query_history.pending = false;
        let saved = "  SELECT '历史';\n";
        s.query_history.result = Some(Ok(QueryHistorySnapshot {
            current_database: None,
            total: 1,
            entries: vec![ToolbarQueryHistoryEntry {
                record: QueryHistoryRecord {
                    id: "real-id".into(),
                    database: None,
                    executed_at: "2026-01-01T00:00:00Z".into(),
                    sql: saved.into(),
                    success: true,
                    error_message: None,
                },
                execution_time_ms: 0,
                rows_affected: None,
            }],
        }));
        let owner = s.query_editor_viewport().unwrap();
        let generation = s.query_history.generation;
        let mut tx = rune::Tx::default();
        s.sql = crate::sql_editor::SqlEditor::from_doc("original draft");
        s.sql.set_main_selection(8, 1);
        let before = s.sql.selection().clone();

        assert!(!s.apply_toolbar_history(&owner, "other", generation, "real-id", &mut tx));
        assert!(!s.apply_toolbar_history(
            &owner,
            "history-owner",
            generation.wrapping_add(1),
            "real-id",
            &mut tx
        ));
        assert!(!s.apply_toolbar_history(
            &owner,
            "history-owner",
            generation,
            "not-real-id",
            &mut tx
        ));
        assert_eq!(s.sql.doc(), "original draft");
        assert_eq!(s.sql.selection(), &before);
        assert!(s.apply_toolbar_history(&owner, "history-owner", generation, "real-id", &mut tx));
        assert_eq!(s.sql.doc(), saved);
        assert_eq!(s.tabs.selected().unwrap().id, tab);
        assert!(s.apply_toolbar_history(&owner, "history-owner", generation, "real-id", &mut tx));
        assert!(s.sql.undo());
        assert_eq!(s.sql.doc(), "original draft");
        assert_eq!(s.sql.selection(), &before);
        assert!(
            !s.sql.undo(),
            "same-text activation must not add an undo record"
        );
        assert!(s.sql.redo());
        assert_eq!(s.sql.doc(), saved);
        s.open_query_tab("Other").unwrap();
        assert!(!s.apply_toolbar_history(&owner, "history-owner", generation, "real-id", &mut tx));
        assert_eq!(s.sql.doc(), "");
    }

    #[test]
    fn independent_docks_keep_live_history_across_favorites_and_retire_only_on_close() {
        use QueryLibraryDock::{Favorites, History};

        let mut state = AppState::default();
        state.active = Section::Workspace;
        let tab = state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(QuerySidebarPanel::History);
        assert!(
            state.query_library_docks.is_none(),
            "legacy callers have not opted in"
        );
        state.query_history.scope = HistoryScope::All;
        state.query_history.search = TextEdit::new("persistent search");
        state.query_history.pending = true;
        let read = state.query_history.generation;
        state.set_query_snippet_menu_owner(Some(tab));

        state.close_query_library_dock(Favorites);
        assert!(
            state.query_library_docks.is_none(),
            "inactive close has no effect"
        );
        state.open_query_library_dock(Favorites);
        assert!(state.query_sidebar_shows(QuerySidebarPanel::History));
        assert!(state.query_library_dock_is_open(Favorites));
        state.open_query_library_dock(History); // idempotent reveal
        state.toggle_query_library_dock(Favorites);
        assert!(!state.query_library_dock_is_open(Favorites));
        assert!(state.query_library_dock_is_open(History));
        assert!(state.query_history.pending);
        assert_eq!(state.query_history.generation, read);
        assert_eq!(state.query_history.scope, HistoryScope::All);
        assert_eq!(state.query_history.search.text, "persistent search");
        assert_eq!(state.query_snippet_menu_owner(), Some(tab));
        state
            .query_history
            .deliver(read, Err("current response".into()));
        assert_eq!(
            state
                .query_history
                .result
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap_err(),
            "current response"
        );

        state.open_query_library_dock(Favorites);
        state.close_query_library_dock(History);
        assert!(state.query_library_dock_is_open(Favorites));
        assert!(!state.query_library_dock_is_open(History));
        assert_ne!(state.query_history.generation, read);
        let retired = state.query_history.generation;
        state.close_query_library_dock(History);
        assert_eq!(state.query_history.generation, retired);
        state
            .query_history
            .deliver(read, Err("late response".into()));
        assert!(state.query_history.result.is_none());

        state.select_query_sidebar(QuerySidebarPanel::Snippets);
        assert!(state.query_library_docks.is_none());
        assert!(state.query_sidebar_shows(QuerySidebarPanel::Snippets));
        assert!(!state.query_library_dock_is_open(Favorites));
        assert_eq!(state.query_snippet_menu_owner(), Some(tab));
    }

    #[test]
    fn other_dock_and_navigator_reveal_preserve_loaded_history_row_anchor() {
        use datazen_ui_api::{QueryHistoryRecord, ToolbarQueryHistoryEntry, WorkspaceApi};

        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("history-owner".into());
        state.open_query_tab("Query").unwrap();
        state.open_query_library_dock(QueryLibraryDock::History);
        let owner = state.query_editor_viewport().unwrap();
        let generation = state.query_history.generation;
        state.query_history.pending = false;
        state.query_history.result = Some(Ok(QueryHistorySnapshot {
            current_database: None,
            total: 1,
            entries: vec![ToolbarQueryHistoryEntry {
                record: QueryHistoryRecord {
                    id: "stable".into(),
                    database: None,
                    executed_at: "2026-01-01T00:00:00Z".into(),
                    sql: "unexecuted".into(),
                    success: true,
                    error_message: None,
                },
                execution_time_ms: 0,
                rows_affected: None,
            }],
        }));
        state.query_history.row_menu = Some(HistoryMenu {
            owner,
            connection: "history-owner".into(),
            generation,
            id: "stable".into(),
            point: rune::PointerPress { x: 10.0, y: 20.0 },
        });

        state.open_query_library_dock(QueryLibraryDock::Favorites);
        state.select_query_sidebar(QuerySidebarPanel::History);
        assert!(state.query_library_dock_is_open(QueryLibraryDock::Favorites));
        assert_eq!(state.active_history_menu().unwrap().id, "stable");
        assert_eq!(state.history_record_sql("stable"), Some("unexecuted"));
        state.close_query_library_dock(QueryLibraryDock::Favorites);
        assert_eq!(state.active_history_menu().unwrap().generation, generation);
        state.close_query_library_dock(QueryLibraryDock::History);
        assert!(state.query_history.row_menu.is_none());
    }

    #[test]
    fn closing_or_switching_the_visible_history_retires_its_pending_reply() {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.open_query_tab("History scope").unwrap();
        state.toggle_query_sidebar(QuerySidebarPanel::History);
        assert!(state.query_sidebar_shows(QuerySidebarPanel::History));
        state.query_history.scope = HistoryScope::All;
        state.query_history.search = TextEdit::new("known statement");

        // Simulate the already-started read's reply arriving after the actual
        // close action; the current query/editor does not change.
        state.query_history.pending = true;
        let closed = state.query_history.generation;
        state.toggle_query_sidebar(QuerySidebarPanel::History);
        assert!(!state.query_sidebar_open);
        state
            .query_history
            .deliver(closed, Err("late close".into()));
        assert!(state.query_history.result.is_none());

        state.toggle_query_sidebar(QuerySidebarPanel::History);
        assert_ne!(state.query_history.generation, closed);
        assert_eq!(state.query_history.scope, HistoryScope::All);
        assert_eq!(state.query_history.search.text, "known statement");
        state.query_history.pending = true;
        let switched = state.query_history.generation;
        state.toggle_query_sidebar(QuerySidebarPanel::Snippets);
        assert!(state.query_sidebar_shows(QuerySidebarPanel::Snippets));
        state
            .query_history
            .deliver(switched, Err("late switch".into()));
        assert!(state.query_history.result.is_none());
    }
}
