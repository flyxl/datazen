//! Connection-scoped history for the live query sidebar.
use crate::state_def::AppState;
use crate::types::{QuerySidebarPanel, Section};
use crate::views::query::query_sidebar_section::HistoryScope;
use rune::TextEdit;
use datazen_ui_api::{AdapterJob, QueryHistorySnapshot, TabKind};

#[derive(Default)]
pub(crate) struct QueryHistoryState {
    pub(crate) generation: u32,
    pub(crate) row_menu: Option<HistoryMenu>,
    pub(crate) row_epoch: u64,
    pub pending: bool,
    pub scope: HistoryScope,
    pub search: TextEdit,
    pub result: Option<Result<QueryHistorySnapshot, String>>,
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
        let page = self.query_history.result.as_ref()?.as_ref().ok()?;
        let mut rows = page.entries.iter().map(|row| &row.record).filter(|row| row.id == id);
        let first = rows.next()?;
        (!id.is_empty() && rows.next().is_none()).then_some(first.sql.as_str())
    }

    pub(crate) fn owns_history_row(&self, request: &HistoryMenu) -> bool {
        self.owns_history_selection(&request.owner, &request.connection, request.generation, &request.id)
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
        let Some(sql) = self.history_record_sql(id).map(str::to_owned) else { return false };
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
        self.query_history.row_menu.as_ref().filter(|request| self.owns_history_row(request))
    }
}
impl QueryHistoryState {
    pub fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = false;
        self.row_menu = None;
        self.result = None;
    }

    pub fn reset_context(&mut self) {
        self.reset();
        self.scope = HistoryScope::Current;
        self.search.clear();
    }

    pub fn deliver(&mut self, generation: u32, result: Result<QueryHistorySnapshot, String>) {
        if self.pending && generation == self.generation {
            self.pending = false;
            self.result = Some(result);
        }
    }
}

impl AppState {
    fn current_query_accepts_library_action(&self) -> bool {
        self.active == Section::Workspace
            && self.tabs.selected().is_some_and(|tab| tab.kind == TabKind::Query)
    }

    pub(crate) fn query_sidebar_shows(&self, panel: QuerySidebarPanel) -> bool {
        self.query_sidebar_open && self.query_sidebar_panel == panel
    }

    pub(crate) fn toggle_query_sidebar(&mut self, panel: QuerySidebarPanel) {
        if !self.current_query_accepts_library_action() {
            return;
        }
        if self.query_sidebar_shows(panel) {
            self.close_query_sidebar();
        } else {
            self.select_query_sidebar(panel);
        }
    }

    pub(crate) fn close_query_sidebar(&mut self) {
        if !self.current_query_accepts_library_action() || !self.query_sidebar_open {
            return;
        }
        if self.query_sidebar_shows(QuerySidebarPanel::History) {
            self.query_history.reset();
        }
        self.query_sidebar_open = false;
        // Cancel only this region's transient drag if another input closes
        // its pane, leaving the user's saved width and other splits alone.
        if self.splitter_preview.as_ref()
            .is_some_and(|(key, _)| key == crate::constants::QUERY_SIDEBAR_WIDTH_KEY)
        {
            self.splitter_preview = None;
        }
    }

    pub(crate) fn select_query_sidebar(&mut self, panel: QuerySidebarPanel) {
        if !self.current_query_accepts_library_action() {
            return;
        }
        if self.query_sidebar_shows(QuerySidebarPanel::History) && panel != QuerySidebarPanel::History {
            self.query_history.reset();
        }
        self.query_sidebar_open = true;
        self.query_sidebar_panel = panel;
        self.refresh_query_history_if_open();
    }

    pub(crate) fn refresh_query_history_if_open(&mut self) {
        if !self.query_sidebar_shows(QuerySidebarPanel::History) {
            return;
        }
        self.query_history.reset();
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!s.apply_toolbar_history(&owner, "history-owner", generation.wrapping_add(1), "real-id", &mut tx));
        assert!(!s.apply_toolbar_history(&owner, "history-owner", generation, "not-real-id", &mut tx));
        assert_eq!(s.sql.doc(), "original draft");
        assert_eq!(s.sql.selection(), &before);
        assert!(s.apply_toolbar_history(&owner, "history-owner", generation, "real-id", &mut tx));
        assert_eq!(s.sql.doc(), saved);
        assert_eq!(s.tabs.selected().unwrap().id, tab);
        assert!(s.apply_toolbar_history(&owner, "history-owner", generation, "real-id", &mut tx));
        assert!(s.sql.undo());
        assert_eq!(s.sql.doc(), "original draft");
        assert_eq!(s.sql.selection(), &before);
        assert!(!s.sql.undo(), "same-text activation must not add an undo record");
        assert!(s.sql.redo());
        assert_eq!(s.sql.doc(), saved);
        s.open_query_tab("Other").unwrap();
        assert!(!s.apply_toolbar_history(&owner, "history-owner", generation, "real-id", &mut tx));
        assert_eq!(s.sql.doc(), "");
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
        state.query_history.deliver(closed, Err("late close".into()));
        assert!(state.query_history.result.is_none());

        state.toggle_query_sidebar(QuerySidebarPanel::History);
        assert_ne!(state.query_history.generation, closed);
        assert_eq!(state.query_history.scope, HistoryScope::All);
        assert_eq!(state.query_history.search.text, "known statement");
        state.query_history.pending = true;
        let switched = state.query_history.generation;
        state.toggle_query_sidebar(QuerySidebarPanel::Snippets);
        assert!(state.query_sidebar_shows(QuerySidebarPanel::Snippets));
        state.query_history.deliver(switched, Err("late switch".into()));
        assert!(state.query_history.result.is_none());
    }
}
