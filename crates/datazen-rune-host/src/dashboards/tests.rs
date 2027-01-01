use super::*;
use datazen::dashboard::application::create::create_widget_from_sql;
use datazen::workflow::domain::repository::encode_definition;

fn temp_path(tag: &str, file: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "datazen-rune-dashboards-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(file)
}

#[test]
fn fresh_hidden_workflow_append_preserves_unknown_rows_and_rejects_stale_disk() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workflows.json");
    let raw = r#"{"id":"keep","name":"keep","description":"","visibility":"user","definitionYaml":"existing","createdAt":"t","updatedAt":"t","unknown":{"v":1.00}}"#;
    std::fs::write(&path, format!("[{raw}]")).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let record = WorkflowDefinitionRecord {
        id: "dash-wf-one".into(),
        name: "one".into(),
        description: String::new(),
        definition_yaml: "synthetic".into(),
        visibility: WorkflowVisibility::DashboardHidden,
        created_at: "t".into(),
        updated_at: "t".into(),
    };
    store.upsert_workflow(&host_scope(), &record).unwrap();
    let new = std::fs::read_to_string(&path).unwrap();
    assert!(new.contains(raw));
    let updated = new.replace(r#""name":"keep""#, r#""name":"external edit""#);
    assert_ne!(new, updated);
    std::fs::write(&path, &updated).unwrap();
    let mut next = record;
    next.id = "dash-wf-two".into();
    assert!(store.upsert_workflow(&host_scope(), &next).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), updated);
    assert!(store
        .get_workflow(&host_scope(), &next.id)
        .unwrap()
        .is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn native_dashboard_writers_refuse_contention_and_stale_cached_documents() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let older = FileDashboardStore::open(&path).unwrap();
    let newer = FileDashboardStore::open(&path).unwrap();
    let gate = writer_gate::Gate::acquire(&path).unwrap();
    assert!(newer.create_first_board("blocked").is_err());
    assert!(!path.exists());
    drop(gate);
    let winner = newer.create_first_board("winner").unwrap();
    let disk = std::fs::read(&path).unwrap();
    let stale = dashboard_rules::dashboard_to_record(&empty_dashboard("stale", "loser"));
    assert!(older.upsert_dashboard_row(&host_scope(), &stale).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), disk);
    assert!(older.list_dashboard_rows(&host_scope()).unwrap().is_empty());
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(reopened.native_board().unwrap(), Some(winner));
}

#[test]
fn dashboard_publishers_refuse_duplicate_keys_even_if_last_value_matches_cache() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let store = FileDashboardStore::open(&path).unwrap();
    let board = store.create_first_board("winner").unwrap();
    let canonical = std::fs::read_to_string(&path).unwrap();
    let duplicate = canonical.replacen(
        r#""name": "winner""#,
        r#""name": "different", "name": "winner""#,
        1,
    );
    assert_ne!(duplicate, canonical);
    std::fs::write(&path, &duplicate).unwrap();
    let row = dashboard_rules::dashboard_to_record(&empty_dashboard("new", "not added"));
    assert!(store.upsert_dashboard_row(&host_scope(), &row).is_err());
    use datazen_ui_api::native_dashboard_board_rename::{Error, Request};
    assert_eq!(
        store.rename_native_board(Request {
            expected: board,
            name: "not renamed".into()
        }),
        Err(Error::InvalidCatalog)
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), duplicate);
}

#[cfg(target_os = "linux")]
#[test]
fn native_dashboard_writer_refuses_substituted_lock() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let lock = root.path().join(".datazen-dashboard-writer-v1.lock");
    let first = writer_gate::Gate::acquire(&path).unwrap();
    std::fs::rename(&lock, root.path().join("parked-lock")).unwrap();
    let second = writer_gate::Gate::acquire(&path).unwrap();
    assert!(first.verify(&path).is_err());
    assert!(second.verify(&path).is_ok());
}

fn definition(name: &str, sql: &str) -> WorkflowDefinition {
    WorkflowDefinition {
        database: None,
        id: name.to_owned(),
        name: name.to_owned(),
        description: "test".into(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        steps: vec![WorkflowStep::Query {
            id: "q1".into(),
            sql: sql.to_owned(),
            connection: None,
            database: None,
            timeout_secs: None,
            on_error: None,
        }],
        blocks: Vec::new(),
        output: None,
        timeout_secs: None,
        error_handling: None,
        schedule: None,
        visibility: WorkflowVisibility::User,
    }
}

#[test]
fn a_workflow_round_trips_through_the_registry_over_the_file() {
    let path = temp_path("workflows", "workflows.json");
    let registry = WorkflowRegistry::new(
        Arc::new(FileWorkflowStore::open(&path).unwrap()),
        Vec::new(),
    );
    let scope = host_scope();
    futures_executor::block_on(registry.save(&scope, &definition("etl", "SELECT 1")))
        .expect("the save lands");

    // A fresh registry over the same file reads it back: persistence,
    // not a session cache.
    let registry = WorkflowRegistry::new(
        Arc::new(FileWorkflowStore::open(&path).unwrap()),
        Vec::new(),
    );
    let listed = futures_executor::block_on(registry.list_definitions(&scope));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "etl");
    assert_eq!(
        listed[0].steps,
        vec![WorkflowStep::Query {
            id: "q1".into(),
            sql: "SELECT 1".into(),
            connection: None,
            database: None,
            timeout_secs: None,
            on_error: None,
        }],
        "the stored YAML round-trips as the same definition"
    );
}

#[test]
fn a_widget_created_through_the_use_case_survives_a_reopen() {
    let workflows = temp_path("widget", "workflows.json");
    let dashboards = temp_path("widget", "dashboards.json");
    let registry = WorkflowRegistry::new(
        Arc::new(FileWorkflowStore::open(&workflows).unwrap()),
        Vec::new(),
    );
    let store = Arc::new(FileDashboardStore::open(&dashboards).unwrap());
    let host = HostWidgets::new(Arc::new(registry), Arc::clone(&store));
    let scope = host_scope();

    let result = futures_executor::block_on(create_widget_from_sql(
        &scope,
        &host,
        DEFAULT_DASHBOARD_ID,
        "live",
        "SELECT label, n FROM facts",
        Some("Facts".into()),
        form_view_mode(),
        None,
    ))
    .expect("the widget is created through the use case");
    assert_eq!(result.widget.title, "Facts");

    // A fresh store over the same files (a restarted process) still
    // lists the widget and its hidden workflow.
    let reopened = FileDashboardStore::open(&dashboards).unwrap();
    let widgets = reopened
        .list_widget_rows(&scope, DEFAULT_DASHBOARD_ID)
        .expect("the dashboard row is there");
    assert_eq!(widgets.len(), 1, "the widget survived the reopen");
    assert_eq!(widgets[0].title, "Facts");
    assert_eq!(widgets[0].workflow_id, result.widget.workflow_id);

    let reopened_registry = WorkflowRegistry::new(
        Arc::new(FileWorkflowStore::open(&workflows).unwrap()),
        Vec::new(),
    );
    let hidden =
        futures_executor::block_on(reopened_registry.get(&scope, &result.widget.workflow_id))
            .expect("the hidden workflow survived");
    assert_eq!(hidden.visibility, WorkflowVisibility::DashboardHidden);
    assert!(encode_definition(&hidden)
        .expect("the definition encodes")
        .contains("SELECT label, n FROM facts"));
}

#[test]
fn native_dashboard_layout_reorders_resizes_and_rejects_stale_write() {
    use datazen_ui_api::native_dashboard_layout::{Placement, Request, WidgetLayout};

    let root = tempfile::tempdir().unwrap();
    let workflows = root.path().join("workflows.json");
    let dashboards = root.path().join("dashboards.json");
    let registry = Arc::new(WorkflowRegistry::new(
        Arc::new(FileWorkflowStore::open(&workflows).unwrap()),
        Vec::new(),
    ));
    let store = Arc::new(FileDashboardStore::open(&dashboards).unwrap());
    let host = HostWidgets::new(Arc::clone(&registry), Arc::clone(&store));
    let scope = host_scope();

    let mut ids = Vec::new();
    for title in ["First report", "Second report"] {
        let result = futures_executor::block_on(create_widget_from_sql(
            &scope,
            &host,
            DEFAULT_DASHBOARD_ID,
            "isolated",
            "SELECT 1 AS value",
            Some(title.into()),
            form_view_mode(),
            None,
        ))
        .expect("the isolated widget is created without running its query");
        ids.push(result.widget.id);
    }

    let before = store
        .list_widget_rows(&scope, DEFAULT_DASHBOARD_ID)
        .expect("the two saved widgets are readable");
    assert_eq!(before.len(), 2);
    let expected = before
        .iter()
        .map(|widget| Placement {
            widget_id: widget.id.clone(),
            layout: WidgetLayout {
                x: widget.layout_x,
                y: widget.layout_y,
                w: widget.layout_w,
                h: widget.layout_h,
            },
        })
        .collect::<Vec<_>>();
    let reordered = datazen_ui_api::native_dashboard_layout::repack(
        vec![expected[1].clone(), expected[0].clone()],
        12,
    )
    .expect("the requested layout packs within the board");
    store
        .set_native_dashboard_layout(Request {
            board_id: DEFAULT_DASHBOARD_ID.into(),
            expected: expected.clone(),
            placements: reordered.clone(),
        })
        .expect("the layout write commits");

    let reopened = FileDashboardStore::open(&dashboards).unwrap();
    let after = reopened
        .list_widget_rows(&scope, DEFAULT_DASHBOARD_ID)
        .expect("a fresh store reads the committed layout");
    assert_eq!(
        after
            .iter()
            .map(|widget| widget.id.as_str())
            .collect::<Vec<_>>(),
        vec![ids[1].as_str(), ids[0].as_str()]
    );
    for (widget, placement) in after.iter().zip(&reordered) {
        assert_eq!(widget.id, placement.widget_id);
        assert_eq!(
            (
                widget.layout_x,
                widget.layout_y,
                widget.layout_w,
                widget.layout_h
            ),
            (
                placement.layout.x,
                placement.layout.y,
                placement.layout.w,
                placement.layout.h,
            )
        );
    }

    let bytes = std::fs::read(&dashboards).unwrap();
    assert_eq!(
        reopened.set_native_dashboard_layout(Request {
            board_id: DEFAULT_DASHBOARD_ID.into(),
            expected,
            placements: reordered,
        }),
        Err(datazen_ui_api::native_dashboard_layout::Error::Stale)
    );
    assert_eq!(std::fs::read(&dashboards).unwrap(), bytes);
}

#[test]
fn widget_ui_ids_are_stable_and_workflow_ids_slug_cleanly() {
    assert_eq!(
        widget_ui_id("6f2c1b4a-9d3e-4f5a-8b7c-1d2e3f4a5b6c"),
        0x6f2c1b4a9d3e4f5a
    );
    assert_eq!(
        widget_ui_id("short"),
        0,
        "an id without 16 hex characters reads 0"
    );
    assert_eq!(workflow_id_for("Nightly Backup", &[]), "nightly-backup");
    // A name with no slug characters falls back to the hash spelling.
    let hashed = workflow_id_for("  数据同步  ", &[]);
    assert!(
        hashed.starts_with("wf-"),
        "the hashed id spells wf-…, got {hashed}"
    );
    // A slug another workflow owns gets the hash suffix.
    let taken = vec!["nightly-backup".to_owned()];
    assert_ne!(workflow_id_for("nightly backup", &taken), "nightly-backup");
}
