use super::*;
use crate::dashboards::{
    dashboard_rules, empty_dashboard, host_scope, DashboardDocument, FileDashboardStore,
    FileWorkflowStore,
};
use datazen::dashboard::domain::repository::DashboardRepository;
use datazen_ui_api::{
    native_dashboard_widget_edit::{Error, PendingTarget},
    NativeDashboardWidgetSource,
};
use std::fs;

#[test]
fn pending_presentation_uses_guarded_exact_revision_and_does_not_rebind_results() {
    use datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let original = DashboardDocument {
        dashboards: vec![dashboard_rules::dashboard_to_record(&empty_dashboard(
            "board", "Fixture",
        ))],
        ..DashboardDocument::default()
    };
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    let sql = r#"SELECT "id","amount","fee" FROM main."customers" ORDER BY "id" ASC LIMIT 2"#;
    let profile = [42; 32];
    let binding = projection_binding(profile, "exact", "conn", sql).unwrap();
    let draft = store
        .prepare_pending_query(PendingTarget {
            board: "board".into(),
            widget: None,
        })
        .unwrap()
        .0;
    let widget = store
        .commit_pending_query(draft, "conn", &binding, "Report", sql, || true)
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    let doc: DashboardDocument = serde_json::from_slice(&bytes).unwrap();
    let recipe = doc.pending_query_reports[0].recipe_id.clone();
    let before = store
        .pending_projection("board", &widget, &recipe, profile, "exact")
        .unwrap();
    let open = || {
        store
            .prepare_pending_presentation("board", &widget, &recipe)
            .unwrap()
    };
    let chart = ProjectionPresentation {
        display: ProjectionDisplay::Chart,
        x_axis: Some("id".into()),
        y_axes: vec!["fee".into(), "amount".into()],
    };
    let (stale, first) = open();
    assert!(first.is_none());
    let refused = ProjectionPresentation {
        y_axes: vec!["fake".into()],
        ..chart.clone()
    };
    assert_eq!(
        store.commit_pending_presentation(open().0, refused, || true),
        Err(Error::Refused)
    );
    assert_eq!(
        store.commit_pending_presentation(open().0, chart.clone(), || false),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        store.commit_pending_presentation(open().0, chart.clone(), || true),
        Ok(true)
    );
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        store.pending_projection("board", &widget, &recipe, profile, "exact"),
        Some(before.clone())
    );
    assert_eq!(
        store.commit_pending_presentation(stale, chart.clone(), || true),
        Err(Error::Stale)
    );
    assert_eq!(
        store.commit_pending_presentation(open().0, chart.clone(), || true),
        Ok(false)
    );
    assert_eq!(fs::read(&path).unwrap(), saved);
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened
            .prepare_pending_presentation("board", &widget, &recipe)
            .unwrap()
            .1,
        Some(chart.clone())
    );
    let edit = || {
        store
            .prepare_pending_query(PendingTarget {
                board: "board".into(),
                widget: Some(widget.clone()),
            })
            .unwrap()
            .0
    };
    let compatible = sql.replace("LIMIT 2", "LIMIT 1");
    let next = projection_binding(profile, "exact", "conn", &compatible).unwrap();
    assert_eq!(
        store.commit_pending_query(edit(), "conn", &next, "Report", &compatible, || true),
        Ok(widget.clone())
    );
    assert_eq!(open().1, Some(chart));
    assert_ne!(
        store.pending_projection("board", &widget, &recipe, profile, "exact"),
        Some(before)
    );
    let incompatible = compatible.replace(",\"amount\"", "");
    let narrowed = projection_binding(profile, "exact", "conn", &incompatible).unwrap();
    assert_eq!(
        store.commit_pending_query(edit(), "conn", &narrowed, "Report", &incompatible, || true),
        Ok(widget.clone())
    );
    assert!(open().1.is_none());
    assert!(!fs::read_dir(root.path()).unwrap().flatten().any(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with("workflow-widget-run-")
    }));
}

#[test]
fn pending_save_edit_and_legacy_calls_never_fabricate_or_inherit_capture() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let wpath = root.path().join("workflows.json");
    fs::write(&wpath, b"[]").unwrap();
    let board = dashboard_rules::dashboard_to_record(&empty_dashboard("board", "Fixture"));
    let original = DashboardDocument {
        dashboards: vec![board.clone()],
        ..DashboardDocument::default()
    };
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    let open_new = || {
        store
            .prepare_pending_query(PendingTarget {
                board: "board".into(),
                widget: None,
            })
            .unwrap()
            .0
    };
    let unmodified = fs::read(&path).unwrap();
    drop(open_new());
    assert_eq!(fs::read(&path).unwrap(), unmodified);
    assert_eq!(
        store.commit_pending_query(
            open_new(),
            "conn",
            &"a".repeat(64),
            "Draft",
            "SELECT 1",
            || false
        ),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(&path).unwrap(), unmodified);
    let id = store
        .commit_pending_query(
            open_new(),
            "conn",
            &"a".repeat(64),
            "Draft",
            "SELECT 1",
            || true,
        )
        .unwrap();
    let saved = fs::read(&path).unwrap();
    let original_revision = {
        let doc: DashboardDocument = serde_json::from_slice(&saved).unwrap();
        assert!(doc.query_captures.is_empty() && doc.workflow_captures.is_empty());
        doc.pending_query_reports[0].revision.clone()
    };
    let owner = FileWorkflowStore::open(&wpath).unwrap();
    let read = store
        .read_native_dashboard(&owner, "board")
        .unwrap()
        .unwrap();
    assert_eq!(
        read.widgets[0].source,
        NativeDashboardWidgetSource::PendingQueryReport
    );
    assert!(read.widgets[0].captured_run_id.is_none());
    assert!(store
        .query_run_scope("board", &id, &read.widgets[0].workflow_id)
        .is_none());
    let open_edit = || {
        store
            .prepare_pending_query(PendingTarget {
                board: "board".into(),
                widget: Some(id.clone()),
            })
            .unwrap()
            .0
    };
    assert_eq!(
        store.commit_pending_query(
            open_edit(),
            "conn",
            &"a".repeat(64),
            "Draft",
            "SELECT 1",
            || true
        ),
        Ok(id.clone())
    );
    assert_eq!(fs::read(&path).unwrap(), saved);
    let stale = open_edit();
    assert_eq!(
        store.commit_pending_query(
            open_edit(),
            "conn",
            &"b".repeat(64),
            "Draft",
            "SELECT 2",
            || true
        ),
        Ok(id.clone())
    );
    assert_eq!(
        store.commit_pending_query(stale, "conn", &"a".repeat(64), "Old", "SELECT 1", || true),
        Err(Error::Stale)
    );
    let updated = fs::read(&path).unwrap();
    let parsed: DashboardDocument = serde_json::from_slice(&updated).unwrap();
    let new = &parsed.pending_query_reports[0];
    assert_ne!(new.revision, original_revision);
    assert_eq!(new.sql, "SELECT 2");
    assert!(parsed.query_captures.is_empty() && parsed.workflow_captures.is_empty());
    let mut bad = parsed.widgets[0].clone();
    bad.workflow_id = "unrelated existing capture".into();
    assert!(store.upsert_widget_row(&host_scope(), &bad).is_err());
    assert_eq!(fs::read(&path).unwrap(), updated);
    let mut harmless = board.clone();
    harmless.name = "updated board title".into();
    store
        .upsert_dashboard_row(&host_scope(), &harmless)
        .unwrap();
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened
            .read_native_dashboard(&owner, "board")
            .unwrap()
            .unwrap()
            .widgets[0]
            .source,
        NativeDashboardWidgetSource::PendingQueryReport
    );
    assert_eq!(
        reopened
            .prepare_pending_query(PendingTarget {
                board: "board".into(),
                widget: Some(id)
            })
            .unwrap()
            .2,
        "SELECT 2"
    );
    assert_eq!(fs::read(&wpath).unwrap(), b"[]");
}
