use super::*;
use crate::dashboards::{
    dashboard_rules, empty_dashboard, visible_workflow_widget, DashboardWorkflowCapture,
    ViewMode,
};
use datazen_ui_api::NativeQueryArtifact;
use std::fs;
fn fixture(query: bool) -> (tempfile::TempDir, FileDashboardStore, Target) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let board = empty_dashboard("b", "same");
    let mut widget = visible_workflow_widget(
        &board,
        "wf",
        "same".into(),
        if query {
            ViewMode::Chart
        } else {
            ViewMode::Table
        },
        None,
    );
    widget.id = "w".into();
    let mut w = dashboard_rules::widget_to_record(&widget, &board.id, 0);
    if query {
        w.chart_config_json = Some("{}".into());
    }
    let mut doc = DashboardDocument {
        dashboards: vec![dashboard_rules::dashboard_to_record(&board)],
        widgets: vec![w],
        ..DashboardDocument::default()
    };
    let source = if query {
        let displayed = NativeQueryArtifact {
            execution_id: "e".into(),
            artifact_id: "a".into(),
            statement_index: 0,
            columns: vec!["x".into()],
            row_count: 1,
            writable_keys: vec![],
        };
        doc.query_captures.push(serde_json::from_value(serde_json::json!({"boardId":"b","widgetId":"w","workflowId":"wf","source":displayed})).unwrap());
        Source::QueryChart {
            expected: super::super::native_chart_config::revision(
                &doc.widgets[0],
                &doc.query_captures[0],
            )
            .unwrap(),
        }
    } else {
        doc.workflow_captures.push(DashboardWorkflowCapture {
            board_id: "b".into(),
            widget_id: "w".into(),
            workflow_id: "wf".into(),
            run_id: "r".into(),
        });
        Source::WorkflowTable { run_id: "r".into() }
    };
    let mut raw = serde_json::to_value(doc).unwrap();
    raw["widgets"][0]["opaque"] = serde_json::json!({"key":"retained"});
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    (
        dir,
        store,
        Target {
            board_id: "b".into(),
            widget_id: "w".into(),
            workflow_id: "wf".into(),
            source,
        },
    )
}
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
#[test]
fn actual_manual_report_create_splices_one_board_row_and_refuses_stale() {
    let (_dir, store, existing) = fixture(false);
    let scope = host_scope();
    let raw = fs::read(&store.path).unwrap();
    let stale = store
        .prepare_manual_report(&scope, &existing.board_id)
        .unwrap();
    let cancelled = store
        .prepare_manual_report(&scope, &existing.board_id)
        .unwrap();
    drop(cancelled);
    assert_eq!(fs::read(&store.path).unwrap(), raw);
    let invalid = store
        .prepare_manual_report(&scope, &existing.board_id)
        .unwrap();
    assert_eq!(
        store.commit_manual_report(&scope, invalid, "new-source", "same", || false),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(&store.path).unwrap(), raw);
    let submitted = store
        .prepare_manual_report(&scope, &existing.board_id)
        .unwrap();
    let id = store
        .commit_manual_report(&scope, submitted, "new-source", "same", || true)
        .unwrap();
    assert_eq!(
        store.commit_manual_report(&scope, stale, "some-other-source", "bad", || true),
        Err(Error::Stale)
    );
    let after = fs::read_to_string(&store.path).unwrap();
    let reopened = FileDashboardStore::open(&store.path).unwrap();
    let doc = reopened.state.lock().unwrap();
    let row = doc.widgets.iter().find(|r| r.id == id).unwrap();
    assert_eq!(
        (&row.dashboard_id, &row.workflow_id, &row.title),
        (
            &existing.board_id,
            &"new-source".to_owned(),
            &"same".to_owned()
        )
    );
    assert_eq!(row.view_mode, "table");
    assert_eq!(row.refresh_mode, "manual");
    assert_eq!(doc.workflow_captures.len(), 1);
    let splice = format!(",{}", serde_json::to_string(row).unwrap());
    assert_eq!(after.replacen(&splice, "", 1).as_bytes(), raw);
}

#[test]
fn projected_title_eligibility_refused_at_checked_commit_without_writing() {
    let (_dir, store, mut target) = fixture(false);
    let mut doc = store.state.lock().unwrap();
    doc.workflow_captures.clear();
    fs::write(&store.path, serde_json::to_vec(&*doc).unwrap()).unwrap();
    drop(doc);
    target.source = Source::Projection {
        ticket: datazen_ui_api::native_dashboard_workflow_widget::Ticket([8; 32]),
    };
    let scope = host_scope();
    let lease = store.prepare_widget_title(&scope, target).unwrap().0;
    let before = fs::read(&store.path).unwrap();
    let invoked = std::cell::Cell::new(false);
    assert_eq!(
        store.commit_widget_title_checked(&scope, lease, "revoked", || {
            invoked.set(true);
            false
        }),
        Err(Error::Stale)
    );
    assert!(invoked.get());
    assert_eq!(fs::read(&store.path).unwrap(), before);
}

#[test]
fn both_roles_noop_write_stale_and_rebound() {
    for query in [false, true] {
        let (_dir, store, target) = fixture(query);
        let scope = host_scope();
        let open = || {
            store
                .prepare_widget_title(&scope, target.clone())
                .unwrap()
                .0
        };
        let before = std::fs::read(&store.path).unwrap();
        assert_eq!(
            store.commit_widget_title(&scope, open(), "same"),
            Ok(Outcome::Unchanged)
        );
        assert_eq!(std::fs::read(&store.path).unwrap(), before);
        let stale = open();
        assert_eq!(
            store.commit_widget_title(&scope, open(), "new"),
            Ok(Outcome::Updated)
        );
        assert_eq!(
            store.commit_widget_title(&scope, stale, "new"),
            Err(Error::Stale)
        );
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&store.path).unwrap()).unwrap();
        assert_eq!(after["widgets"][0]["opaque"]["key"], "retained");
        let mut rebound = target.clone();
        match &mut rebound.source {
            Source::LegacyReport | Source::SavedSqlReport => unreachable!(),
            Source::Projection { .. } => panic!("fixture is retained"),
            Source::WorkflowTable { run_id } => *run_id = "other".into(),
            Source::QueryChart { expected } => {
                *expected =
                    datazen_ui_api::NativeDashboardQueryChartConfigRevision::from_host_revision(
                        "stale".into(),
                    )
            }
        }
        assert!(matches!(
            store.prepare_widget_title(&scope, rebound),
            Err(Error::Stale)
        ));
    }
}
