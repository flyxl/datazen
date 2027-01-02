use super::*;
use NativeWorkflowDashboardBindError as Error;

fn record(id: &str, visibility: WorkflowVisibility) -> WorkflowDefinitionRecord {
    WorkflowDefinitionRecord {
        id: id.into(),
        name: "Existing Workflow".into(),
        description: String::new(),
        visibility,
        definition_yaml: "exact retained definition".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
    }
}

fn two_boards() -> DashboardDocument {
    DashboardDocument {
        dashboards: vec![
            dashboard_rules::dashboard_to_record(&empty_dashboard("default", "Same")),
            dashboard_rules::dashboard_to_record(&empty_dashboard("ops", "Same")),
        ],
        widgets: Vec::new(),
        workflow_captures: Vec::new(),
        query_captures: Vec::new(),
        pending_query_reports: Vec::new(),
    }
}

fn existing(id: &str) -> NativeWorkflowDashboardTarget {
    NativeWorkflowDashboardTarget::Existing { id: id.into() }
}

#[test]
fn workflow_run_scope_reads_current_incarnation_and_never_adopts_replacement() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let workflows = root.path().join("workflows.json");
    let visible = record("saved-id", WorkflowVisibility::User);
    std::fs::write(&workflows, serde_json::to_vec(&[visible]).unwrap()).unwrap();
    std::fs::write(&path, serde_json::to_vec(&two_boards()).unwrap()).unwrap();
    let registry = FileWorkflowStore::open(&workflows).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    let a = store
        .bind_visible_workflow(&registry, existing("ops"), "saved-id", None)
        .unwrap();
    let b = store
        .bind_visible_workflow(&registry, existing("ops"), "saved-id", None)
        .unwrap();
    let original = store
        .workflow_table_lifetime("ops", &a.widget_id, "saved-id")
        .unwrap();
    assert_ne!(
        store.workflow_table_lifetime("ops", &b.widget_id, "saved-id"),
        Some(original.clone())
    );
    assert!(store
        .workflow_table_lifetime("default", &a.widget_id, "saved-id")
        .is_none());
    assert!(store
        .workflow_table_lifetime("ops", &a.widget_id, "other")
        .is_none());
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened.workflow_table_lifetime("ops", &a.widget_id, "saved-id"),
        Some(original.clone())
    );
    let mut document: DashboardDocument =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let row = document
        .widgets
        .iter_mut()
        .find(|w| w.id == a.widget_id)
        .unwrap();
    row.created_at = "2020-01-01T00:00:00Z".into();
    let changed = serde_json::to_vec(&document).unwrap();
    std::fs::write(&path, &changed).unwrap();
    assert!(reopened
        .workflow_table_lifetime("ops", &a.widget_id, "saved-id")
        .is_none());
    let replaced = FileDashboardStore::open(&path).unwrap();
    assert_ne!(
        replaced.workflow_table_lifetime("ops", &a.widget_id, "saved-id"),
        Some(original)
    );
    assert!(replaced
        .workflow_table_lifetime("ops", &a.widget_id, "saved-id")
        .is_some());
    assert_eq!(std::fs::read(&path).unwrap(), changed);
}

#[test]
fn binds_the_exact_existing_board_and_creates_a_distinct_new_board() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let workflows = root.path().join("workflows.json");
    let visible = record("saved-id", WorkflowVisibility::User);
    let workflow_bytes = serde_json::to_vec(&[visible]).unwrap();
    std::fs::write(&workflows, &workflow_bytes).unwrap();
    std::fs::write(&path, serde_json::to_vec(&two_boards()).unwrap()).unwrap();
    let registry = FileWorkflowStore::open(&workflows).unwrap();
    let dashboards = FileDashboardStore::open(&path).unwrap();

    let a = dashboards
        .bind_visible_workflow(&registry, existing("ops"), "saved-id", Some("run-a"))
        .unwrap();
    let b = dashboards
        .bind_visible_workflow(
            &registry,
            NativeWorkflowDashboardTarget::New {
                name: " Same ".into(),
            },
            "saved-id",
            Some("run-b"),
        )
        .unwrap();
    assert_eq!(a.board.id, "ops");
    assert_ne!(b.board.id, "default");
    assert_ne!(b.board.id, "ops");
    assert_eq!(b.board.name, "Same");
    assert_ne!(a.widget_id, b.widget_id);

    let reopened = FileDashboardStore::open(&path).unwrap();
    let scope = host_scope();
    assert!(dashboard_rules::get_dashboard(&scope, &reopened, "default")
        .unwrap()
        .widgets
        .is_empty());
    assert_eq!(reopened.list_native_dashboard_boards().unwrap().len(), 3);
    assert!(reopened
        .read_native_dashboard(&registry, "not-found")
        .unwrap()
        .is_none());
    assert!(reopened
        .read_native_dashboard(&registry, "default")
        .unwrap()
        .unwrap()
        .widgets
        .is_empty());
    for (binding, run_id) in [(a, "run-a"), (b, "run-b")] {
        let readback = reopened
            .read_native_dashboard(&registry, &binding.board.id)
            .unwrap()
            .unwrap();
        assert_eq!(readback.board, binding.board);
        assert_eq!(readback.widgets.len(), 1);
        assert_eq!(readback.widgets[0].id, binding.widget_id);
        assert_eq!(
            readback.widgets[0].source,
            NativeDashboardWidgetSource::SavedWorkflowTable
        );
        assert_eq!(readback.widgets[0].workflow_id, "saved-id");
        assert_eq!(readback.widgets[0].captured_run_id.as_deref(), Some(run_id));
        assert!(reopened
            .has_exact_capture(&binding.board.id, &binding.widget_id, "saved-id", run_id)
            .unwrap());
        assert!(!reopened
            .has_exact_capture("default", &binding.widget_id, "saved-id", run_id)
            .unwrap());
        assert!(!reopened
            .has_exact_capture(&binding.board.id, &binding.widget_id, "different", run_id)
            .unwrap());
        assert!(!reopened
            .has_exact_capture(
                &binding.board.id,
                &binding.widget_id,
                "saved-id",
                "other-run"
            )
            .unwrap());
        let board =
            dashboard_rules::get_dashboard(&scope, &reopened, &binding.board.id).unwrap();
        assert_eq!(board.widgets.len(), 1);
        let widget = &board.widgets[0];
        assert_eq!(widget.id, binding.widget_id);
        assert_eq!(widget.workflow_id, "saved-id");
        assert_eq!(widget.title, "Existing Workflow");
        assert_eq!(widget.view_mode, ViewMode::Table);
        assert_eq!(
            widget.refresh.mode,
            datazen::dashboard::domain::types::RefreshMode::Manual
        );
    }
    assert_eq!(std::fs::read(&workflows).unwrap(), workflow_bytes);
    assert!(!root.path().join("workflow-history.json").exists());
    assert_eq!(entries_without_writer_lock(root.path()), 2);
}

#[test]
fn refuses_wrong_targets_hidden_workflows_and_stale_files_without_writes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let workflows = root.path().join("workflows.json");
    let records = [
        record("saved-id", WorkflowVisibility::User),
        record("hidden-id", WorkflowVisibility::DashboardHidden),
    ];
    let workflow_bytes = serde_json::to_vec(&records).unwrap();
    let dashboard_bytes = serde_json::to_vec(&two_boards()).unwrap();
    std::fs::write(&workflows, &workflow_bytes).unwrap();
    std::fs::write(&path, &dashboard_bytes).unwrap();
    let registry = FileWorkflowStore::open(&workflows).unwrap();
    let dashboards = FileDashboardStore::open(&path).unwrap();
    for (target, id, error) in [
        (existing("Same"), "saved-id", Error::BoardNotFound),
        (existing("OPS"), "saved-id", Error::BoardNotFound),
        (existing("ops"), "missing", Error::WorkflowNotFound),
        (existing("ops"), "hidden-id", Error::WorkflowNotVisible),
        (
            NativeWorkflowDashboardTarget::New { name: " ".into() },
            "saved-id",
            Error::InvalidBoardName,
        ),
    ] {
        assert_eq!(
            dashboards.bind_visible_workflow(&registry, target, id, None),
            Err(error)
        );
        assert_eq!(std::fs::read(&path).unwrap(), dashboard_bytes);
    }

    let mut diverged = two_boards();
    diverged.dashboards[1].name = "Changed by another process".into();
    let external = serde_json::to_vec(&diverged).unwrap();
    std::fs::write(&path, &external).unwrap();
    assert_eq!(
        dashboards.bind_visible_workflow(
            &registry,
            NativeWorkflowDashboardTarget::New {
                name: "Do not create".into()
            },
            "saved-id",
            None
        ),
        Err(Error::CatalogChanged),
    );
    assert_eq!(dashboards.list_native_dashboard_boards().unwrap().len(), 2);
    assert_eq!(std::fs::read(&path).unwrap(), external);
    assert_eq!(std::fs::read(&workflows).unwrap(), workflow_bytes);
    assert_eq!(entries_without_writer_lock(root.path()), 2);
}

#[test]
fn binding_projection_preserves_board_scope_stable_ties_and_checked_widget_order() {
    let mut document = two_boards();
    let board = empty_dashboard("ops", "Same");
    let make_row = |id: &str, dashboard: &str, order: i32| {
        let mut widget = visible_workflow_widget(
            &board,
            "saved-id",
            id.into(),
            ViewMode::Table,
            None,
        );
        widget.id = id.into();
        dashboard_rules::widget_to_record(&widget, dashboard, order)
    };
    assert_eq!(document.binding_widget_order("ops"), Ok(0));
    assert!(matches!(
        document.binding_board("missing"),
        Err(Error::BoardNotFound)
    ));
    document.widgets = vec![
        make_row("first-tie", "ops", 7),
        make_row("foreign", "default", i32::MAX),
        make_row("earlier", "ops", 2),
        make_row("second-tie", "ops", 7),
    ];
    let before = document.widgets.clone();
    let projected = document.binding_board("ops").unwrap();
    assert_eq!(projected.id, "ops");
    assert_eq!(projected.name, "Same");
    assert_eq!(
        projected.widgets.iter().map(|widget| widget.id.as_str()).collect::<Vec<_>>(),
        ["earlier", "first-tie", "second-tie"],
    );
    assert_eq!(
        document.binding_board("default").unwrap().widgets[0].id,
        "foreign",
    );
    assert_eq!(document.binding_widget_order("ops"), Ok(8));
    assert_eq!(
        document.binding_widget_order("default"),
        Err(Error::InvalidCatalog),
    );
    assert_eq!(document.widgets, before);
    document.widgets[0].view_mode = "not-a-view-mode".into();
    assert!(matches!(
        document.binding_board("ops"),
        Err(Error::InvalidCatalog)
    ));
}
