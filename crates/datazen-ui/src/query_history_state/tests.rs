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
    state.select_query_sidebar(QuerySidebarPanel::History);
    assert!(state.query_sidebar_shows(QuerySidebarPanel::History));
    state.query_history.scope = HistoryScope::All;
    state.query_history.search = TextEdit::new("known statement");

    // Simulate the already-started read's reply arriving after the actual
    // close action; the current query/editor does not change.
    state.query_history.pending = true;
    let closed = state.query_history.generation;
    state.close_query_sidebar();
    assert!(!state.query_sidebar_open);
    state
        .query_history
        .deliver(closed, Err("late close".into()));
    assert!(state.query_history.result.is_none());

    state.select_query_sidebar(QuerySidebarPanel::History);
    assert_ne!(state.query_history.generation, closed);
    assert_eq!(state.query_history.scope, HistoryScope::All);
    assert_eq!(state.query_history.search.text, "known statement");
    state.query_history.pending = true;
    let switched = state.query_history.generation;
    state.select_query_sidebar(QuerySidebarPanel::Snippets);
    assert!(state.query_sidebar_shows(QuerySidebarPanel::Snippets));
    state
        .query_history
        .deliver(switched, Err("late switch".into()));
    assert!(state.query_history.result.is_none());
}
