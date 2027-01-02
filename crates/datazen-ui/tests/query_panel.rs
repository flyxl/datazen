
#[path = "query_panel/workspace.rs"]
mod workspace;

use datazen_ui::pane_keys::{pane_key, resolve_focused_pane_id, DEFAULT_PANE_ID};

use datazen_ui_api::QueryApi;
use workspace::{click, rect, settle, with_query};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

#[test]
fn pane_routing_and_root_regions() {
    let panel = "panel-test";
    assert_eq!(pane_key(panel, Some("p2")), "panel-test::p2");
    assert_eq!(pane_key(panel, None), panel);
    assert_eq!(pane_key(panel, Some(DEFAULT_PANE_ID)), panel);
    assert_eq!(resolve_focused_pane_id(Some("p2")), "p2");
    assert_eq!(resolve_focused_pane_id(None), DEFAULT_PANE_ID);

    with_query("SELECT 1", DESIGN, true, |rt| {
        for key in [
            "query-tab",
            "query-toolbar",
            "query-main",
            "query-editor-pane",
            "sql-run",
            "query-idle-hint",
        ] {
            assert!(rt.presented(key).is_some(), "idle: {key}");
        }
        assert!(rt.find("query-sidebar").is_none());
        assert!(rt.find("query-results-host").is_none());
        click(rt, "query-library-favorites-toggle");
        assert!(rt.presented("query-sidebar").is_some());
        let [x, _, w, _] = rect(rt, "query-main");
        let [sidebar_x, ..] = rect(rt, "query-sidebar-pane");
        assert!(x + w <= sidebar_x + 0.5);
        click(rt, "query-library-favorites-toggle");
        assert!(rt.find("query-sidebar-pane").is_none());

        rt.update(|s, _| s.query.query_loading = Some(s.query.query_generation));
        settle(rt);
        for key in ["query-results-host", "query-loading", "sql-cancel"] {
            assert!(rt.presented(key).is_some(), "running: {key}");
        }
        assert!(rt.find("query-idle-hint").is_none());
        assert!(rt.find("sql-run").is_none());
    });
}

#[test]
fn execute_cancel_journey() {
    with_query("select 1", DESIGN, false, |rt| {
        assert!(rt.state.query.active_editor.results.grid.is_none());
        assert!(rt.state.query.active_editor.results.tabs.is_empty());
        let owner = rt.state.tabs.selected().unwrap().id;
        click(rt, "sql-run");
        assert_eq!(rt.state.tabs.selected().unwrap().id, owner);
        assert_eq!(rt.state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "1");
        assert_eq!(rt.state.query.active_editor.results.tabs.len(), 1);
        assert!(rt.find("query-idle-hint").is_none());
        assert!(rt.presented("result-cell-0-0").is_some());
        let generation = rt.state.query.query_generation;
        click(rt, "sql-cancel");
        assert_ne!(rt.state.query.query_generation, generation);
        assert!(rt.state.query.query_loading.is_none());
        let late = rt
            .state
            .workspace
            .execute("SELECT * FROM CUSTOMERS")
            .unwrap();
        rt.state.deliver_query_result(generation, late);
        settle(rt);
        assert_eq!(rt.state.query.active_editor.results.tabs.len(), 1);
        assert_eq!(rt.state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "1");
        assert_eq!(rt.state.tabs.selected().unwrap().id, owner);
    });
}

#[test]
fn error_and_running_states_replace_the_idle_hint_until_the_owning_tab_closes() {
    with_query("SELECT 1", MIN, false, |rt| {
        assert!(rt.find("query-idle-hint").is_some());
        rt.update(|s, _| s.query.query_loading = Some(s.query.query_generation));
        settle(rt);
        assert!(rt.find("query-idle-hint").is_none());
        assert!(rt.find("query-loading").is_some());
        rt.update(|s, _| s.query.query_loading = None);
        settle(rt);
        assert!(rt.find("query-idle-hint").is_some());
        click(rt, "sql-run");
        assert!(rt.find("query-idle-hint").is_none());
        let selected = rt.state.query.active_editor.results.selected.unwrap();
        rt.update(move |s, _| {
            let tab = s
                .query.active_editor.results
                .tabs
                .iter_mut()
                .find(|tab| tab.id == selected)
                .unwrap();
            tab.error_key = Some("query.session.executionFailed");
        });
        settle(rt);
        assert!(rt.find("result-workspace-error").is_some());
        assert!(rt.find("query-idle-hint").is_none());
        rt.update(move |s, _| {
            assert!(s.close_query_result_tab(selected));
        });
        settle(rt);
        assert!(rt.state.query.active_editor.results.tabs.is_empty());
        assert!(rt.find("result-workspace-error").is_none());
        assert!(rt.find("query-idle-hint").is_some());
    });
}
