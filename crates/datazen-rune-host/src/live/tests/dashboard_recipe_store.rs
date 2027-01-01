use super::*;

#[test]
fn stock_sql_add_saves_selected_recipe_without_executing_or_rewriting_neighbors() {
    use datazen_ui_api::native_dashboard_sql_add::{Error, Prepared, Request};
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("synthetic.db");
    create_sqlite_file(&database);
    let settings = dir.path().join("connections.json");
    save_connection(
        &settings,
        sqlite_config("synthetic", Some(database.to_string_lossy().into_owned())),
    );
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&settings).unwrap()),
        dir.path(),
    );
    let board = adapter.create_first_native_dashboard("My board").unwrap();
    assert!(adapter.prepare_native_dashboard_sql_add(&board.id).is_err());
    adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "synthetic".into(),
    });
    poll_open(&mut adapter).unwrap();
    let req = |p: Prepared| Request {
        lease: p.lease,
        board_id: p.board_id,
        connection_id: p.connection_id,
        database: p.database_options.default.unwrap(),
        sql: "deliberately not executable!".into(),
        title: Some("Saved report".into()),
        view_mode: datazen_ui_api::dashboard_types::ViewMode::Table,
        chart_config: Some(datazen_ui_api::ChartConfig {
            show_grid: false,
            ..Default::default()
        }),
    };
    let path = dir.path().join("dashboards.json");
    let original = std::fs::read(&path).unwrap();
    let mut wrong = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
    wrong.connection_id = "some-other-profile".into();
    assert_eq!(
        adapter.save_native_dashboard_sql_add(wrong),
        Err(Error::Stale)
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);
    let old = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
    let fresh = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
    adapter.release_native_dashboard_sql_add(&old.lease);
    assert_eq!(
        adapter.save_native_dashboard_sql_add(old),
        Err(Error::Stale)
    );
    let id = adapter
        .save_native_dashboard_sql_add(fresh.clone())
        .unwrap();
    assert_eq!(
        adapter.save_native_dashboard_sql_add(fresh),
        Err(Error::Stale)
    );
    let get =
        || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap();
    let first = get()["widgets"][0].clone();
    let next = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
    assert_ne!(adapter.save_native_dashboard_sql_add(next).unwrap(), id);
    assert_eq!(get()["widgets"][0], first);
    let stored = dashboard_rules::get_dashboard(
        &crate::dashboards::host_scope(),
        adapter.dashboard_store.as_ref(),
        &board.id,
    )
    .unwrap();
    let first = &stored.widgets[0];
    assert_eq!(first.id, id);
    assert_eq!(first.title, "Saved report");
    assert_eq!(first.view_mode, ViewMode::Table);
    assert!(!first.chart_config.as_ref().unwrap().show_grid);
    let workflow = futures_executor::block_on(
        adapter
            .workflows
            .get(&crate::dashboards::host_scope(), &first.workflow_id),
    )
    .unwrap();
    assert_eq!(workflow.database.as_deref(), Some("main"));
    let encoded = serde_json::to_string(&workflow).unwrap();
    assert!(encoded.contains("deliberately not executable!"));
    let reopened = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&settings).unwrap()),
        dir.path(),
    );
    let readback = reopened
        .dashboard_store
        .read_native_dashboard(reopened.workflows.store(), &board.id)
        .unwrap()
        .unwrap();
    use datazen_ui_api::NativeDashboardWidgetSource;
    assert_eq!(
        readback.widgets[0].source,
        NativeDashboardWidgetSource::IdleSqlTable
    );
    assert_eq!(readback.widgets[0].captured_run_id, None);
    assert!(!dir.path().join("workflow-run-history.json").exists());
}

#[test]
fn stock_sql_add_requires_a_catalog_choice_without_a_verified_default() {
    use datazen_ui_api::native_dashboard_sql_add::{Error, Request};
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_adapter(dir.path());
    let board = adapter
        .create_first_native_dashboard("Synthetic board")
        .unwrap();
    {
        let mut session = adapter.session.lock().unwrap();
        session.dashboard_save_database_verified = false;
        session.dashboard_databases.push("reporting".into());
    }
    let draft = adapter.prepare_native_dashboard_sql_add(&board.id).unwrap();
    assert_eq!(draft.database_options.names, ["main", "reporting"]);
    assert!(draft.database_options.default.is_none());
    let mut request = Request {
        lease: draft.lease,
        board_id: draft.board_id,
        connection_id: draft.connection_id,
        database: "not-in-catalog".into(),
        sql: "SELECT 'report', 7".into(),
        title: Some("Report".into()),
        view_mode: datazen_ui_api::dashboard_types::ViewMode::Chart,
        chart_config: None,
    };
    assert_eq!(
        adapter.save_native_dashboard_sql_add(request.clone()),
        Err(Error::InvalidInput)
    );
    request.database = "reporting".into();
    let id = adapter.save_native_dashboard_sql_add(request).unwrap();
    let readback = adapter.read_native_dashboard(&board.id).unwrap().unwrap();
    let widget = readback
        .widgets
        .iter()
        .find(|widget| widget.id == id)
        .unwrap();
    let definition = futures_executor::block_on(
        adapter
            .workflows
            .get(&crate::dashboards::host_scope(), &widget.workflow_id),
    )
    .unwrap();
    assert_eq!(definition.database.as_deref(), Some("reporting"));
    let session = adapter.session.lock().unwrap();
    assert_eq!(
        session.database.as_deref(),
        Some("main"),
        "saving leaves the active database alone"
    );
    let queued = QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&session));
    let source = LegacyWidgetSource {
        queued: &queued,
        connection: definition.connection.as_deref(),
        database: definition.database.as_deref(),
        query_connection: None,
        query_database: None,
    };
    assert_eq!(
        source.target_database(&session).unwrap().as_deref(),
        Some("reporting")
    );
}

#[test]
fn stock_sql_add_saves_and_refreshes_on_the_selected_board() {
    use datazen_ui_api::native_dashboard_sql_add::Request;
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_adapter(dir.path());
    let first = adapter
        .create_first_native_dashboard("First board")
        .unwrap();
    let scope = crate::dashboards::host_scope();
    let mut selected =
        dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &first.id)
            .unwrap();
    selected.id = uuid::Uuid::new_v4().to_string();
    selected.name = "Selected board".into();
    let selected_id = selected.id.clone();
    dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), selected)
        .unwrap();

    let draft = adapter
        .prepare_native_dashboard_sql_add(&selected_id)
        .unwrap();
    let id = adapter
        .save_native_dashboard_sql_add(Request {
            lease: draft.lease,
            board_id: draft.board_id,
            connection_id: draft.connection_id,
            database: draft.database_options.default.unwrap(),
            sql: "SELECT 'selected', 19".into(),
            title: Some("Selected report".into()),
            view_mode: datazen_ui_api::dashboard_types::ViewMode::Chart,
            chart_config: None,
        })
        .unwrap();
    assert!(adapter
        .read_native_dashboard(&first.id)
        .unwrap()
        .unwrap()
        .widgets
        .is_empty());
    let board = adapter
        .read_native_dashboard(&selected_id)
        .unwrap()
        .unwrap();
    let [widget] = board.widgets.as_slice() else {
        panic!("expected the one saved report");
    };
    let native_id = crate::dashboards::widget_ui_id(&id);
    assert_eq!(
        widget.source,
        datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart { native_id }
    );
    assert!(adapter.begin_job(AdapterJob::WidgetBars {
        generation: 2,
        id: native_id
    }));
    assert_eq!(
        poll_bars(&mut adapter, native_id).unwrap(),
        [("selected".into(), 19)]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn stock_sql_add_final_publish_failure_keeps_old_board_and_does_not_retry_hidden_recipe() {
    use datazen_ui_api::native_dashboard_sql_add::{Error, Request};
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("synthetic.db");
    create_sqlite_file(&database);
    let settings = dir.path().join("connections.json");
    save_connection(
        &settings,
        sqlite_config("synthetic", Some(database.to_string_lossy().into_owned())),
    );
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&settings).unwrap()),
        dir.path(),
    );
    let board = adapter.create_first_native_dashboard("Synthetic").unwrap();
    adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "synthetic".into(),
    });
    poll_open(&mut adapter).unwrap();
    let p = adapter.prepare_native_dashboard_sql_add(&board.id).unwrap();
    let req = Request {
        lease: p.lease,
        board_id: p.board_id,
        connection_id: p.connection_id,
        database: p.database_options.default.unwrap(),
        sql: "not executed".into(),
        title: None,
        view_mode: datazen_ui_api::dashboard_types::ViewMode::Table,
        chart_config: None,
    };
    let dashboard = dir.path().join("dashboards.json");
    let before = std::fs::read(&dashboard).unwrap();
    let workflow = dir.path().join("workflows.json");
    let records_before = std::fs::read(&workflow)
        .map(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).unwrap())
        .unwrap_or_default();
    // The board writer is busy after the domain has written the hidden recipe.
    // Only the synthetic test takes the same local lock as the real board writer.
    let gate = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.path().join(".datazen-dashboard-writer-v1.lock"))
        .unwrap();
    gate.try_lock().unwrap();
    assert_eq!(
        adapter.save_native_dashboard_sql_add(req.clone()),
        Err(Error::PersistFailed)
    );
    assert_eq!(std::fs::read(&dashboard).unwrap(), before);
    let recipes = std::fs::read(&workflow).unwrap();
    let records: Vec<serde_json::Value> = serde_json::from_slice(&recipes).unwrap();
    assert_eq!(records.len(), records_before.len() + 1);
    assert!(records.last().unwrap()["id"]
        .as_str()
        .unwrap()
        .starts_with("dash-wf-"));
    drop(gate);
    assert_eq!(
        adapter.save_native_dashboard_sql_add(req),
        Err(Error::Stale)
    );
    assert_eq!(std::fs::read(&workflow).unwrap(), recipes);
    assert_eq!(std::fs::read(&dashboard).unwrap(), before);
}
