//! Real mounted Basic report refresh policy, independent of the opt-in path.

use super::*;
use datazen::dashboard::domain::types::RefreshMode;
use datazen_ui::{AppState, app_poll, view};
use rune::{Env, Runtime};

#[test]
fn on_open_chart_runs_on_mount_but_manual_chart_waits_for_refresh() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let db = dir.join("live.db");
    let mut adapter = opened_sqlite_adapter(dir, "live.db", true);
    let automatic = adapter
        .save_dashboard_widget("Automatic", "SELECT 'On-open' AS label, 39 AS value")
        .unwrap();
    let manual = adapter
        .save_dashboard_widget("Manual", "SELECT 'Manual row' AS label, 85 AS value")
        .unwrap();
    let scope = crate::dashboards::host_scope();
    let board_id = crate::dashboards::DEFAULT_DASHBOARD_ID;
    let mut board =
        dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), board_id).unwrap();
    let widget = board
        .widgets
        .iter_mut()
        .find(|w| crate::dashboards::widget_ui_id(&w.id) == automatic)
        .unwrap();
    assert_eq!(widget.refresh.mode, RefreshMode::Manual);
    widget.refresh.mode = RefreshMode::OnOpen;
    let automatic_id = widget.id.clone();
    assert!(board.widgets.iter().any(|w| {
        crate::dashboards::widget_ui_id(&w.id) == manual && w.refresh.mode == RefreshMode::Manual
    }));
    dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), board).unwrap();
    assert_eq!(
        adapter.native_dashboard_on_open_reports(board_id),
        vec![automatic_id]
    );

    let original = std::fs::read(&db).unwrap();
    let board_before = std::fs::read(dir.join("dashboards.json")).unwrap();
    let workflow_before = report_history_files(dir)[2].clone();
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.state.desktop = Box::new(adapter);
    rt.poll = Some(app_poll);
    let generation_before = rt.state.widget_bars_generation;
    report_click(&mut rt, "rail-dashboards");
    report_wait(&mut rt, &format!("widget-chart-{automatic}"));
    assert!(rt.state.widget_bars_generation > generation_before);
    assert_eq!(rt.state.widget_bars.len(), 1);
    assert_eq!(
        rt.state.widget_bars[&automatic].bars.as_deref(),
        Some(&[("On-open".into(), 39)][..])
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| { !e.exiting && e.text.as_deref() == Some("On-open 39") })
    );
    assert!(!rt.state.widget_bars.contains_key(&manual));
    assert!(rt.find(&format!("widget-chart-notice-{manual}")).is_some());
    assert!(rt.find(&format!("widget-chart-{manual}")).is_none());
    assert_eq!(std::fs::read(&db).unwrap(), original);
    assert_eq!(
        std::fs::read(dir.join("dashboards.json")).unwrap(),
        board_before
    );
    assert_eq!(report_history_files(dir)[2], workflow_before);

    report_click(&mut rt, "widget-refresh");
    report_wait(&mut rt, &format!("widget-chart-{manual}"));
    assert_eq!(
        rt.state.widget_bars[&manual].bars.as_deref(),
        Some(&[("Manual row".into(), 85)][..])
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| { !e.exiting && e.text.as_deref() == Some("Manual row 85") })
    );
    assert_eq!(std::fs::read(&db).unwrap(), original);
    assert_eq!(
        std::fs::read(dir.join("dashboards.json")).unwrap(),
        board_before
    );
    assert_eq!(report_history_files(dir)[2], workflow_before);
}
