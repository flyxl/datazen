use super::*;
use datazen_ui_api::{QueryHistoryRecord, QueryHistorySnapshot, WorkspaceApi};
use rune::PointerPress;

#[test]
fn no_match_retains_the_loaded_snapshot_truncation_notice() {
    let mut state = AppState::default();
    state.active = crate::types::Section::Workspace;
    state.workspace.connect("local").unwrap();
    state.connection.desktop_connection = Some("history-owner".into());
    state.open_query_tab("Query").unwrap();
    state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
    let record = ToolbarQueryHistoryEntry {
        record: QueryHistoryRecord {
            id: "actual-loaded-row".into(),
            database: None,
            executed_at: "2026-01-01T00:00:00Z".into(),
            sql: "SELECT 1".into(),
            success: true,
            error_message: None,
        },
        execution_time_ms: 5,
        rows_affected: Some(1),
    };
    state.query.query_history.search = rune::TextEdit::new("absent statement");
    state.query.query_history.pending = false;
    state.query.query_history.result = Some(Ok(QueryHistorySnapshot {
        current_database: None,
        entries: vec![record.clone()],
        total: 80,
    }));

    let mut rt = rune::Runtime::new(
        state,
        |s, _| panel_with_search_mode(s, tok::theme(false), false, false),
        (960.0, 640.0),
        rune::Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("query-no-history-match").is_some());
    assert!(rt.find("query-history-truncated").is_some());
    assert!(rt.find("query-history-list").is_none());
    for key in [
        "query-history-search",
        "history-scope-current",
        "history-scope-all",
    ] {
        assert!(
            rt.find(key).is_some(),
            "existing history always permits changing {key}"
        );
    }

    rt.update(|state, _| {
        state
            .query.query_history
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .total = 1;
    });
    rt.frame(0.0);
    assert!(rt.find("query-no-history-match").is_some());
    assert!(rt.find("query-history-truncated").is_none());

    rt.update(|state, _| {
        let retired = state.query.query_history.generation;
        state.query.query_history.reset();
        state.query.query_history.pending = true;
        state.query.query_history.deliver(
            retired,
            Ok(QueryHistorySnapshot {
                current_database: None,
                entries: vec![record],
                total: 80,
            }),
        );
    });
    rt.frame(0.0);
    assert!(rt.find("query-history-loading").is_some());
    assert!(rt.find("query-history-truncated").is_none());
    assert!(rt.find("query-history-search").is_some());

    rt.update(|state, _| {
        state.query.query_history.pending = false;
        state.query.query_history.result = Some(Err("synthetic read failure".into()));
    });
    rt.frame(0.0);
    assert!(rt.find("query-history-error").is_some());
    assert!(rt.find("query-history-truncated").is_none());
    assert!(rt.find("query-history-search").is_some());

    rt.update(|state, _| {
        state.query.query_history.result = Some(Ok(QueryHistorySnapshot {
            current_database: None,
            entries: Vec::new(),
            total: 0,
        }));
    });
    rt.frame(0.0);
    assert!(rt.find("query-history-empty").is_some());
    assert!(rt.find("query-history-truncated").is_none());
    for key in [
        "query-history-search",
        "history-scope-current",
        "history-scope-all",
    ] {
        assert!(
            rt.find(key).is_none(),
            "an unchanged empty connection has no {key}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn typed_no_matches_does_not_report_unfiltered_inventory_as_hidden_matches() {
    use datazen_ui_api::{ToolbarQueryHistoryGroup, ToolbarQueryHistorySearchPage};
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.connection.desktop_connection = Some("history-owner".into());
    state.open_query_tab("Query").unwrap();
    state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
    state.query.query_history.search = rune::TextEdit::new("does not match");
    state.install_toolbar_history_search_fixture(Ok(ToolbarQueryHistorySearchPage {
        effective_scope: ToolbarQueryHistoryEffectiveScope::Current("main".into()),
        groups: vec![ToolbarQueryHistoryGroup {
            database: Some("main".into()),
            total: 80,
        }],
        connection_total: 80,
        matched_total: 0,
        entries: vec![],
    }));
    let mut rt = rune::Runtime::new(
        state,
        crate::view,
        (960.0, 640.0),
        rune::Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("query-no-history-match").is_some());
    assert!(rt.find("query-history-truncated").is_none());
    assert!(rt.find("history-scope-fallback-hint").is_none());
    assert!(rt.find("query-history-list").is_none());
    for key in [
        "query-history-search",
        "history-scope-current",
        "history-scope-all",
    ] {
        assert!(
            rt.find(key).is_some(),
            "search's empty match must not hide {key}"
        );
    }
    rt.update(|state, _| {
        state.install_toolbar_history_search_fixture(Ok(ToolbarQueryHistorySearchPage {
            effective_scope: ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent,
            groups: vec![],
            connection_total: 0,
            matched_total: 0,
            entries: vec![],
        }));
    });
    rt.frame(0.0);
    assert!(rt.find("query-history-empty").is_some());
    assert!(rt.find("history-scope-fallback-hint").is_none());
    for key in [
        "query-history-search",
        "history-scope-current",
        "history-scope-all",
    ] {
        assert!(
            rt.find(key).is_none(),
            "confirmed empty history hides {key}"
        );
    }
}

#[test]
fn metadata_preserves_reported_zero_and_omits_unknown_and_unexpected_timestamp() {
    let mut entry = ToolbarQueryHistoryEntry {
        record: QueryHistoryRecord {
            id: "entry".into(),
            database: None,
            sql: String::new(),
            executed_at: "/not/a/timestamp".into(),
            success: false,
            error_message: Some("existing legacy error".into()),
        },
        execution_time_ms: 0,
        rows_affected: None,
    };
    assert_eq!(toolbar_metadata(&entry), vec!["0ms".to_owned()]);
    entry.rows_affected = Some(0);
    let reported = t("query.historyRows").replace("{count}", "0");
    assert_eq!(
        toolbar_metadata(&entry),
        vec!["0ms".to_owned(), reported.clone()]
    );
    entry.execution_time_ms = 372;
    entry.record.executed_at = "2026-01-01T00:00:00Z".into();
    let local = format_last_connected(Some(&entry.record.executed_at));
    assert_eq!(
        toolbar_metadata(&entry),
        vec!["372ms".to_owned(), reported.clone(), local]
    );
}

#[test]
fn delayed_history_dismissal_cannot_close_its_successor() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.connection.desktop_connection = Some("history-owner".into());
    state.open_query_tab("Query").unwrap();
    state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
    state.query.query_history.pending = false;
    state.query.query_history.result = Some(Ok(QueryHistorySnapshot {
        current_database: None,
        total: 1,
        entries: vec![ToolbarQueryHistoryEntry {
            record: QueryHistoryRecord {
                id: "actual-history-id".into(),
                database: None,
                executed_at: "2026-01-01T00:00:00Z".into(),
                sql: "SELECT 1".into(),
                success: true,
                error_message: None,
            },
            execution_time_ms: 0,
            rows_affected: None,
        }],
    }));
    let point = PointerPress { x: 10.0, y: 20.0 };
    let owner = state.query_editor_viewport().unwrap();
    let generation = state.query.query_history.generation;
    let request = || HistoryMenu {
        owner: owner.clone(),
        generation,
        point,
        connection: "history-owner".into(),
        id: "actual-history-id".into(),
    };
    state.query.query_history.row_epoch = 5;
    state.query.query_history.row_menu = Some(request());
    assert!(state.active_history_menu().is_some());
    let delayed = |s: &mut AppState| dismiss(s, 5);
    state.dismiss_query_point_menus();
    state.query.query_editor_tabs.context_point = Some(point);
    delayed(&mut state);
    assert_eq!(state.query.query_editor_tabs.context_point, Some(point));

    state.dismiss_query_point_menus();
    state.query.query_history.row_epoch = 6;
    state.query.query_history.row_menu = Some(request());
    delayed(&mut state);
    assert!(state.active_history_menu().is_some());
    dismiss(&mut state, 6);
    assert!(state.query.query_history.row_menu.is_none());
}

#[test]
fn duplicate_adapter_history_ids_remain_unactionable() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.connection.desktop_connection = Some("history-owner".into());
    state.open_query_tab("Query").unwrap();
    state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
    state.query.query_history.pending = false;
    let row = |sql: &str| ToolbarQueryHistoryEntry {
        record: QueryHistoryRecord {
            id: "duplicate".into(),
            database: None,
            executed_at: "2026-01-01T00:00:00Z".into(),
            sql: sql.into(),
            success: true,
            error_message: None,
        },
        execution_time_ms: 0,
        rows_affected: None,
    };
    state.query.query_history.result = Some(Ok(QueryHistorySnapshot {
        current_database: None,
        total: 2,
        entries: vec![row("SELECT 1"), row("SELECT 2")],
    }));
    let owner = state.query_editor_viewport().unwrap();
    let generation = state.query.query_history.generation;
    let before = state.query.active_editor.sql.doc().to_owned();
    assert!(state.history_record_sql("duplicate").is_none());
    assert!(!state.apply_toolbar_history(
        &owner,
        "history-owner",
        generation,
        "duplicate",
        &mut Tx::default()
    ));
    assert_eq!(state.query.active_editor.sql.doc(), before);
    assert!(!state.owns_history_row(&HistoryMenu {
        owner,
        generation,
        point: PointerPress { x: 10., y: 20. },
        connection: "history-owner".into(),
        id: "duplicate".into()
    }));
}
