use super::*;

#[test]
fn basic_draft_rejects_same_id_reconnect_or_namespace_or_revision_change() {
    let original = QueuedSqlOwner {
        connection: "same".into(),
        generation: 1,
        handle_id: "prior".into(),
        pool_id: "prior".into(),
    };
    let successor = QueuedSqlOwner {
        connection: "same".into(),
        generation: 2,
        handle_id: "next".into(),
        pool_id: "next".into(),
    };
    assert!(same_basic_dashboard_sql_source(
        &original,
        "main",
        4,
        Some(&original),
        Some("main"),
        4
    ));
    assert!(!same_basic_dashboard_sql_source(
        &original,
        "main",
        4,
        Some(&successor),
        Some("main"),
        4
    ));
    assert!(!same_basic_dashboard_sql_source(
        &original,
        "main",
        4,
        Some(&original),
        Some("other"),
        4
    ));
    assert!(!same_basic_dashboard_sql_source(
        &original,
        "main",
        4,
        Some(&original),
        Some("main"),
        5
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn basic_draft_commit_checks_gate_cancels_and_rejects_same_id_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let mut adapter = opened_adapter(dir);
    let board = adapter.create_first_native_dashboard("Synthetic").unwrap();
    let board_path = dir.join("dashboards.json");
    let workflow_path = dir.join("workflows.json");
    let original_board = std::fs::read(&board_path).unwrap();
    let original_workflows = std::fs::read(&workflow_path).ok();
    let db_path = dir.join("live.db");
    let original_db = std::fs::read(&db_path).unwrap();
    let not_sql = "deliberately not executable!";
    let assert_no_write = || {
        assert_eq!(std::fs::read(&board_path).unwrap(), original_board);
        assert_eq!(std::fs::read(&workflow_path).ok(), original_workflows);
        assert_eq!(std::fs::read(&db_path).unwrap(), original_db);
    };

    let canceled = adapter
        .prepare_native_basic_dashboard_sql_draft(&board.id)
        .unwrap();
    adapter.cancel_native_basic_dashboard_sql_draft(&canceled);
    assert!(adapter
        .commit_basic_dashboard_sql_draft(&canceled, "Test", not_sql)
        .is_err());
    assert_no_write();

    let stale = adapter
        .prepare_native_basic_dashboard_sql_draft(&board.id)
        .unwrap();
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: "live".into()
    }));
    poll_open(&mut adapter).unwrap();
    assert!(adapter
        .commit_basic_dashboard_sql_draft(&stale, "Test", not_sql)
        .unwrap_err()
        .contains("source changed"));
    assert_no_write();
    adapter.cancel_native_basic_dashboard_sql_draft(&stale);

    let lease = adapter
        .prepare_native_basic_dashboard_sql_draft(&board.id)
        .unwrap();
    let gate = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(".datazen-dashboard-writer-v1.lock"))
        .unwrap();
    gate.try_lock().unwrap();
    assert!(adapter
        .commit_basic_dashboard_sql_draft(&lease, "Test", not_sql)
        .unwrap_err()
        .contains("preflight failed"));
    assert_no_write();
    drop(gate);

    adapter
        .commit_basic_dashboard_sql_draft(&lease, "Test", not_sql)
        .unwrap();
    assert!(adapter
        .commit_basic_dashboard_sql_draft(&lease, "Test", not_sql)
        .is_err());
    let saved = dashboard_rules::get_dashboard(
        &crate::dashboards::host_scope(),
        adapter.dashboard_store.as_ref(),
        &board.id,
    )
    .unwrap();
    let [widget] = saved.widgets.as_slice() else {
        panic!("exactly one report should be saved");
    };
    let recipe = futures_executor::block_on(
        adapter
            .workflows
            .get(&crate::dashboards::host_scope(), &widget.workflow_id),
    )
    .unwrap();
    assert_eq!(recipe.database.as_deref(), Some("main"));
    assert_eq!(recipe.connection.as_deref(), Some("live"));
    assert!(
        matches!(recipe.steps.as_slice(), [WorkflowStep::Query { sql, .. }] if sql == not_sql)
    );
    assert_eq!(std::fs::read(&db_path).unwrap(), original_db);
    assert!(!dir.join("workflow-run-history.json").exists());
}

#[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
#[test]
fn basic_selected_board_add_does_not_fall_through_to_default_or_write_on_stale_target() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let mut adapter = opened_adapter(dir);
    let a = adapter.create_first_native_dashboard("A/default").unwrap();
    adapter
        .save_dashboard_widget("A kept", "SELECT 'A' AS label, 1 AS value")
        .unwrap();
    let scope = crate::dashboards::host_scope();
    let mut b = dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &a.id)
        .unwrap();
    b.id = "48ad585e-a70b-4fb8-8906-2948e3c9df8f".to_owned();
    b.name = "B/selected".into();
    b.widgets.clear();
    let b_id = b.id.clone();
    dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), b).unwrap();
    let host = crate::dashboards::HostWidgets::new(
        Arc::clone(&adapter.workflows),
        Arc::clone(&adapter.dashboard_store),
    )
    .with_report_database(Some("main".into()));
    let original_b = futures_executor::block_on(create_widget_from_sql(
        &scope,
        &host,
        &b_id,
        "live",
        "SELECT 'B' AS label, 2 AS value",
        Some("B kept".into()),
        ViewMode::Chart,
        None,
    ))
    .unwrap();
    drop(host);
    let board_path = dir.join("dashboards.json");
    let recipes = dir.join("workflows.json");
    let read_board = || {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&board_path).unwrap())
            .unwrap()
    };
    let before = read_board();
    let before_recipes = std::fs::read(&recipes).unwrap();
    let before_db = std::fs::read(dir.join("live.db")).unwrap();
    let lease = adapter
        .prepare_selected_basic_dashboard_sql_draft(&b_id)
        .unwrap();
    adapter
        .save_native_basic_dashboard_sql_draft(&lease, "B new", "intentionally not executed")
        .unwrap();
    let after = read_board();
    assert_eq!(after["dashboards"], before["dashboards"]);
    let new_rows = after["widgets"].as_array().unwrap();
    assert_eq!(&new_rows[..2], before["widgets"].as_array().unwrap());
    assert_eq!(new_rows.len(), 3);
    assert_eq!(new_rows[2]["dashboardId"], b_id);
    assert_eq!(new_rows[2]["sortOrder"], 1);
    assert_eq!(new_rows[2]["title"], "B new");
    assert_eq!(new_rows[1]["id"], original_b.widget.id);
    let stored_workflows = std::fs::read(&recipes).unwrap();
    let old: Vec<serde_json::Value> = serde_json::from_slice(&before_recipes).unwrap();
    let new: Vec<serde_json::Value> = serde_json::from_slice(&stored_workflows).unwrap();
    assert_eq!(&new[..old.len()], old.as_slice());
    assert_eq!(new.len(), old.len() + 1);
    let created_workflow_id = new_rows[2]["workflowId"].as_str().unwrap();
    let created =
        futures_executor::block_on(adapter.workflows.get(&scope, created_workflow_id)).unwrap();
    assert_eq!(created.database.as_deref(), Some("main"));
    assert_eq!(created.connection.as_deref(), Some("live"));
    assert!(matches!(created.steps.as_slice(),
        [WorkflowStep::Query { sql, .. }] if sql == "intentionally not executed"));

    let changed = adapter
        .prepare_selected_basic_dashboard_sql_draft(&b_id)
        .unwrap();
    let b = adapter
        .resolve_native_dashboard_board(&b_id)
        .unwrap()
        .unwrap();
    let rename = adapter
        .rename_native_dashboard_board(datazen_ui_api::native_dashboard_board_rename::Request {
            expected: b,
            name: "B changed".into(),
        })
        .unwrap();
    assert!(matches!(
        rename,
        datazen_ui_api::native_dashboard_board_rename::Outcome::Renamed(_)
    ));
    let rename_snapshot = std::fs::read(&board_path).unwrap();
    assert!(adapter
        .save_native_basic_dashboard_sql_draft(&changed, "Never", "SELECT 7")
        .is_err());
    assert_eq!(std::fs::read(&recipes).unwrap(), stored_workflows);
    assert_eq!(std::fs::read(&board_path).unwrap(), rename_snapshot);
    adapter.cancel_native_basic_dashboard_sql_draft(&changed);

    let deleted = adapter
        .prepare_selected_basic_dashboard_sql_draft(&b_id)
        .unwrap();
    let b = adapter
        .resolve_native_dashboard_board(&b_id)
        .unwrap()
        .unwrap();
    let review = adapter
        .prepare_native_dashboard_delete(&datazen_ui_api::native_dashboard_delete::Target {
            board: b,
            widget: None,
        })
        .unwrap();
    adapter.confirm_native_dashboard_delete(&review).unwrap();
    assert!(adapter
        .resolve_native_dashboard_board(&b_id)
        .unwrap()
        .is_none());
    let deleted_snapshot = std::fs::read(&board_path).unwrap();
    assert!(adapter
        .save_native_basic_dashboard_sql_draft(&deleted, "Never", "SELECT 7")
        .is_err());
    assert_eq!(std::fs::read(&recipes).unwrap(), stored_workflows);
    assert_eq!(std::fs::read(&board_path).unwrap(), deleted_snapshot);
    assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), before_db);
    assert!(!dir.join("workflow-run-history.json").exists());
    assert_eq!(
        dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &a.id)
            .unwrap()
            .widgets
            .len(),
        1
    );
}

#[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
#[test]
fn basic_selected_sql_drawer_mounted_saves_only_selected_and_reopens_idle() {
    use datazen_ui::{app_poll, view, AppState};
    use datazen_ui_api::NativeDashboardWidgetSource;
    use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
    fn settle(rt: &mut Runtime<AppState>) {
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
    }
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        settle(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("unmounted {key}"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }
    fn type_text(rt: &mut Runtime<AppState>, key: &str, value: &str) {
        click(rt, key);
        rt.ime(Ime::Commit(value.into()));
        settle(rt);
    }
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let mut adapter = opened_adapter(dir);
    let a = adapter.create_first_native_dashboard("Same name").unwrap();
    let scope = crate::dashboards::host_scope();
    let mut b = dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &a.id)
        .unwrap();
    b.id = "48ad585e-a70b-4fb8-8906-2948e3c9df8f".into();
    let b_id = b.id.clone();
    dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), b).unwrap();
    let old_a = adapter.read_native_dashboard(&a.id).unwrap().unwrap();
    let board_path = dir.join("dashboards.json");
    let recipe_path = dir.join("workflows.json");
    let before_board = std::fs::read(&board_path).unwrap();
    let before_recipes = std::fs::read(&recipe_path).ok();
    let before_db = std::fs::read(dir.join("live.db")).unwrap();
    let unchanged = || {
        assert_eq!(std::fs::read(&board_path).unwrap(), before_board);
        assert_eq!(std::fs::read(&recipe_path).ok(), before_recipes);
        assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), before_db);
    };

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
    click(&mut rt, "rail-dashboards");
    click(&mut rt, &format!("dashboard-exact-board-{b_id}"));
    click(&mut rt, "dashboard-exact-basic-add");
    for by_escape in [false, true] {
        assert!(rt.find("widget-editor-drawer-panel").is_some());
        type_text(&mut rt, "dashboard-basic-draft-title", "Discard this");
        if by_escape {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            settle(&mut rt);
        } else {
            click(&mut rt, "dashboard-basic-draft-cancel");
        }
        assert!(rt.find("widget-editor-drawer-panel").is_none());
        unchanged();
        // Exact Add opener regains focus; Enter reopens B without a click.
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        settle(&mut rt);
    }
    assert!(rt.find("widget-editor-drawer-panel").is_some());
    type_text(&mut rt, "dashboard-basic-draft-title", "B only");
    type_text(
        &mut rt,
        "dashboard-basic-draft-sql",
        "INSERT INTO users(name) VALUES ('unexpected')",
    );
    let gate = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(".datazen-dashboard-writer-v1.lock"))
        .unwrap();
    gate.try_lock().unwrap();
    click(&mut rt, "dashboard-basic-draft-save");
    assert!(rt.find("dashboard-basic-draft-error").is_some());
    assert!(rt.find("widget-editor-drawer-panel").is_some());
    unchanged();
    drop(gate);
    click(&mut rt, "dashboard-basic-draft-save");
    assert!(rt.find("widget-editor-drawer-panel").is_none());
    drop(rt);

    let reopened = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
        dir,
    );
    let new_a = reopened.read_native_dashboard(&a.id).unwrap().unwrap();
    assert_eq!(old_a.board, new_a.board);
    assert!(new_a.widgets.is_empty());
    let board_b = reopened.read_native_dashboard(&b_id).unwrap().unwrap();
    let [saved] = board_b.widgets.as_slice() else {
        panic!("expected one B report");
    };
    assert_eq!(saved.title, "B only");
    assert!(matches!(
        saved.source,
        NativeDashboardWidgetSource::IdleSqlTable
    ));
    assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), before_db);
    assert!(!dir.join("workflow-run-history.json").exists());
}

#[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
#[test]
fn basic_sql_drawer_mounted_cancel_escape_and_retry_exact_save() {
    use datazen_ui::{app_poll, view, AppState};
    use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
    fn settle(rt: &mut Runtime<AppState>) {
        for _ in 0..16 {
            rt.frame(1.0 / 60.0);
        }
    }
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        settle(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("unmounted {key}"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }
    fn type_text(rt: &mut Runtime<AppState>, key: &str, value: &str) {
        click(rt, key);
        rt.ime(Ime::Commit(value.into()));
        settle(rt);
    }
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let mut adapter = opened_adapter(dir);
    let board = adapter.create_first_native_dashboard("Synthetic").unwrap();
    assert!(adapter.supports_native_basic_dashboard_sql_draft(&board.id));
    assert!(!adapter.supports_native_basic_dashboard_sql_draft("other"));
    let board_path = dir.join("dashboards.json");
    let workflow_path = dir.join("workflows.json");
    let old_board = std::fs::read(&board_path).unwrap();
    let old_workflows = std::fs::read(&workflow_path).ok();
    let original_db = std::fs::read(dir.join("live.db")).unwrap();
    let assert_unchanged = || {
        assert_eq!(std::fs::read(&board_path).unwrap(), old_board);
        assert_eq!(std::fs::read(&workflow_path).ok(), old_workflows);
    };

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
    click(&mut rt, "rail-dashboards");
    click(&mut rt, "dashboard-add-widget");
    assert!(rt.find("widget-editor-drawer-panel").is_some());
    assert!(rt.find("widget-form").is_none());
    type_text(&mut rt, "dashboard-basic-draft-title", "Discard");
    click(&mut rt, "dashboard-basic-draft-cancel");
    assert!(rt.find("widget-editor-drawer-panel").is_none());
    assert_unchanged();

    click(&mut rt, "dashboard-add-widget");
    type_text(&mut rt, "dashboard-basic-draft-title", "Escape");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.find("widget-editor-drawer-panel").is_none());
    assert_unchanged();

    click(&mut rt, "dashboard-add-widget");
    type_text(&mut rt, "dashboard-basic-draft-title", "Keep after failure");
    let query = "not executable but stored";
    type_text(&mut rt, "dashboard-basic-draft-sql", query);
    let gate = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(".datazen-dashboard-writer-v1.lock"))
        .unwrap();
    gate.try_lock().unwrap();
    click(&mut rt, "dashboard-basic-draft-save");
    assert!(rt.find("dashboard-basic-draft-error").is_some());
    assert!(rt.find("widget-editor-drawer-panel").is_some());
    assert_unchanged();
    drop(gate);
    click(&mut rt, "dashboard-basic-draft-save");
    assert!(rt.find("widget-editor-drawer-panel").is_none());
    let saved = rt.state.desktop.dashboard_widgets().unwrap();
    let [row] = saved.as_slice() else {
        panic!("expected one saved report");
    };
    assert_eq!(row.title, "Keep after failure");
    let recipes = std::fs::read_to_string(workflow_path).unwrap();
    assert!(recipes.contains(query));
    assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), original_db);
    assert!(!dir.join("workflow-run-history.json").exists());
}
