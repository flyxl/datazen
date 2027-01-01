use super::*;

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
#[test]
fn explicit_workflow_widget_fifo_records_only_current_readonly_main() {
    use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
    use std::os::unix::fs::PermissionsExt;
    let temporary = tempfile::tempdir().unwrap();
    let base = temporary.path().canonicalize().unwrap();
    let dir = base.join("datazen-native");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let database = dir.join("live.db");
    create_sqlite_file(&database);
    let fixture_write = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    fixture_write.block_on(async {
        let driver = datazen_driver_bundle::file::driver();
        let config = sqlite_config("fixture", Some(database.to_string_lossy().into_owned()));
        let handle = driver.connect(&config).await.unwrap();
        driver
            .execute(
                &handle,
                "ALTER TABLE users RENAME COLUMN id TO customer_number",
            )
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
    });
    let before = std::fs::read(&database).unwrap();
    let connections = dir.join("connections.json");
    let mut config = sqlite_config("live", Some(database.to_string_lossy().into_owned()));
    config.read_only = true;
    save_connection(&connections, config);
    std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &connections,
        override_present: false,
        xdg_data_home: Some(base.as_os_str()),
        home: None,
    })
    .unwrap();
    let widget = uuid::Uuid::new_v4().to_string();
    let sibling = uuid::Uuid::new_v4().to_string();
    let unsupported = uuid::Uuid::new_v4().to_string();
    let date = "2026-01-01T00:00:00Z";
    let path = dir.join("workflows.json");
    let yaml = r#"id: wf
name: Fixture
description: ''
connection: live
database: main
steps:
  - type: query
    id: step
    sql: 'SELECT "customer_number" FROM main."users" ORDER BY "customer_number" ASC LIMIT 3'
"#;
    let unsupported_yaml = yaml
        .replacen("id: wf", "id: wf-unsupported", 1)
        .replace("\"customer_number\"", "\"missing\"");
    let mut workflow = serde_json::json!([{"id":"wf","name":"Fixture","description":"",
        "visibility":"user","definitionYaml":yaml,"createdAt":date,"updatedAt":date},
        {"id":"wf-unsupported","name":"Unsupported","description":"",
            "visibility":"user","definitionYaml":unsupported_yaml,"createdAt":date,"updatedAt":date}]);
    std::fs::write(&path, serde_json::to_vec(&workflow).unwrap()).unwrap();
    std::fs::write(dir.join("dashboards.json"), serde_json::to_vec(&serde_json::json!({
        "dashboards":[{"id":"b","name":"Board","createdAt":date,"updatedAt":date,"layoutCols":12,
            "layoutRowHeight":4,"enabled":true,"refreshPaused":false}],
        "widgets":[{"id":widget,"dashboardId":"b","title":"Widget","workflowId":"wf","viewMode":"table",
            "layoutX":0,"layoutY":0,"layoutW":6,"layoutH":4,"refreshMode":"manual","enabled":true,
            "sortOrder":0,"createdAt":date,"updatedAt":date},
            {"id":sibling,"dashboardId":"b","title":"Widget","workflowId":"wf","viewMode":"table",
            "layoutX":6,"layoutY":0,"layoutW":6,"layoutH":4,"refreshMode":"manual","enabled":true,
            "sortOrder":1,"createdAt":date,"updatedAt":date},
            {"id":unsupported,"dashboardId":"b","title":"Unsupported","workflowId":"wf-unsupported","viewMode":"table",
            "layoutX":0,"layoutY":4,"layoutW":6,"layoutH":4,"refreshMode":"manual","enabled":true,
            "sortOrder":2,"createdAt":date,"updatedAt":date}]
    })).unwrap()).unwrap();
    let mut adapter = LiveAdapter::with_file_repository(
        Arc::new(FileConnectionRepository::open(&connections).unwrap()),
        &dir,
    )
    .with_startup_diagnostics(anchor);
    assert!(adapter
        .request_native_workflow_widget_run("b", &widget, "wf")
        .is_none());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("read-only SQLite opens");
    assert!(adapter
        .request_native_workflow_widget_run("wrong", &widget, "wf")
        .is_none());
    assert!(adapter
        .request_native_workflow_widget_capability("wrong", &widget, "wf")
        .is_none());
    for (target, workflow_id, qualified) in [
        (&widget, "wf", true),
        (&unsupported, "wf-unsupported", false),
    ] {
        let mut capability = adapter
            .request_native_workflow_widget_capability("b", target, workflow_id)
            .expect("admitted saved recipe");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            match capability.try_recv() {
                Ok(value) => {
                    assert_eq!(value, qualified);
                    break;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                    if std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                Err(error) => panic!("unexpected metadata qualification: {error}"),
            }
        }
    }
    assert_eq!(std::fs::read(&database).unwrap(), before);
    assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with("workflow-widget-run-v2-")
    }));
    use workflow_widget_ui::{Operation, Outcome, ProjectionTable, Target};
    fn delivered(adapter: &mut LiveAdapter, target: &Target, operation: Operation) -> Outcome {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some((origin, action, result)) =
                adapter.poll_native_dashboard_workflow_widget()
            {
                assert_eq!(&origin, target);
                assert_eq!(action, operation);
                return result;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Dashboard UI mailbox timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let target = Target {
        board: "b".into(),
        widget: widget.clone(),
        workflow: "wf".into(),
    };
    let expected_scope = adapter
        .native_dashboard_workflow_widget_scope(&target)
        .unwrap();
    assert!(!adapter
        .begin_native_dashboard_workflow_widget(&target, Operation::Run(expected_scope)));
    assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::Check));
    let Outcome::Qualified(ticket) = delivered(&mut adapter, &target, Operation::Check) else {
        panic!("explicit metadata Check should qualify this real SQLite table")
    };
    assert_eq!(ticket, expected_scope);
    assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket)));
    assert!(!adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket)));
    let Outcome::Completed { execution, table } =
        delivered(&mut adapter, &target, Operation::Run(ticket))
    else {
        panic!("explicit Run should publish and return rows")
    };
    assert_eq!(
        table,
        ProjectionTable {
            column: "customer_number".into(),
            rows: vec![0, 1, 2],
            series: vec![]
        }
    );
    assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::History(ticket)));
    let Outcome::History(index) = delivered(&mut adapter, &target, Operation::History(ticket))
    else {
        panic!("history must reopen real saved records")
    };
    assert_eq!(index.len(), 1);
    assert_eq!(index[0].execution, execution);
    let detail = Operation::Detail(ticket, execution.clone());
    assert!(adapter.begin_native_dashboard_workflow_widget(&target, detail.clone()));
    assert_eq!(
        delivered(&mut adapter, &target, detail),
        Outcome::Detail {
            execution: execution.clone(),
            table: table.clone()
        }
    );
    let execution = uuid::Uuid::parse_str(&execution).unwrap();
    let event = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("workflow-widget-run-v2-")
                && name.ends_with(&format!("-{execution}.json"))
        })
        .expect("actual ledger event")
        .path();
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(event).unwrap()).unwrap();
    assert_eq!(record["integer_rows"], serde_json::json!([0, 1, 2]));
    assert_eq!(
        adapter.read_native_workflow_widget_terminal("b", &widget, "wf", execution),
        Some(vec![0, 1, 2])
    );
    let history = adapter
        .list_native_workflow_widget_terminals("b", &widget, "wf")
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].execution, execution);
    assert_eq!(history[0].row_count, 3);
    assert!(adapter
        .list_native_workflow_widget_terminals("b", &sibling, "wf")
        .unwrap()
        .is_empty());
    assert!(adapter
        .read_native_workflow_widget_terminal("wrong", &widget, "wf", execution)
        .is_none());
    assert!(adapter
        .read_native_workflow_widget_terminal("b", &sibling, "wf", execution)
        .is_none());
    assert!(adapter
        .read_native_workflow_widget_terminal("b", &widget, "wf", uuid::Uuid::new_v4())
        .is_none());
    assert_eq!(std::fs::read(&database).unwrap(), before);
    // Reopen from the actual stores and session, not a cached receipt.
    drop(adapter);
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &connections,
        override_present: false,
        xdg_data_home: Some(base.as_os_str()),
        home: None,
    })
    .unwrap();
    let mut adapter = LiveAdapter::with_file_repository(
        Arc::new(FileConnectionRepository::open(&connections).unwrap()),
        &dir,
    )
    .with_startup_diagnostics(anchor);
    assert!(adapter
        .read_native_workflow_widget_terminal("b", &widget, "wf", execution)
        .is_none());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("same read-only SQLite store reopens");
    assert!(!adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket)));
    assert_eq!(
        adapter
            .list_native_workflow_widget_terminals("b", &widget, "wf")
            .unwrap()
            .first()
            .unwrap()
            .execution,
        execution
    );
    assert_eq!(
        adapter.read_native_workflow_widget_terminal("b", &widget, "wf", execution),
        Some(vec![0, 1, 2])
    );
    // A valid UI Check must not authorize a later Run when the physical
    // file was substituted while the profile/session IDs remained stable.
    assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::Check));
    let Outcome::Qualified(ticket2) = delivered(&mut adapter, &target, Operation::Check) else {
        panic!("original file should qualify before substitution")
    };
    let parked = dir.join("parked-fixture.db");
    std::fs::rename(&database, &parked).unwrap();
    create_sqlite_file(&database);
    assert!(!adapter.native_dashboard_workflow_widget_qualified(ticket2));
    assert!(!adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket2)));
    assert!(
        !adapter.begin_native_dashboard_workflow_widget(&target, Operation::History(ticket2))
    );
    assert!(!adapter.begin_native_dashboard_workflow_widget(
        &target,
        Operation::Detail(ticket2, execution.to_string())
    ));
    assert_eq!(std::fs::read(&parked).unwrap(), before);
    assert_eq!(
        std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with("workflow-widget-run-v2-"))
            .count(),
        1
    );
    std::fs::rename(&database, dir.join("substitute-fixture.db")).unwrap();
    std::fs::rename(&parked, &database).unwrap();
    workflow[0]["definitionYaml"] = format!("{yaml}\n").into();
    std::fs::write(path, serde_json::to_vec(&workflow).unwrap()).unwrap();
    assert!(adapter
        .read_native_workflow_widget_terminal("b", &widget, "wf", execution)
        .is_none());
    assert!(adapter
        .request_native_workflow_widget_run("b", &widget, "wf")
        .is_none());
    // Restore the original definition but replace the SQLite file
    // behind the same saved path. A new session must not inherit the result.
    drop(adapter);
    workflow[0]["definitionYaml"] = yaml.into();
    std::fs::write(
        dir.join("workflows.json"),
        serde_json::to_vec(&workflow).unwrap(),
    )
    .unwrap();
    std::fs::rename(&database, dir.join("original.db")).unwrap();
    create_sqlite_file(&database);
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &connections,
        override_present: false,
        xdg_data_home: Some(base.as_os_str()),
        home: None,
    })
    .unwrap();
    let mut adapter = LiveAdapter::with_file_repository(
        Arc::new(FileConnectionRepository::open(&connections).unwrap()),
        &dir,
    )
    .with_startup_diagnostics(anchor);
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 3,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("same path now opens a different SQLite file");
    assert!(adapter
        .list_native_workflow_widget_terminals("b", &widget, "wf")
        .unwrap()
        .is_empty());
    assert!(adapter
        .read_native_workflow_widget_terminal("b", &widget, "wf", execution)
        .is_none());
    assert_eq!(
        std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with("workflow-widget-run-v2-"))
            .count(),
        1
    );
}

#[test]
fn widget_fifo_reports_stale_sql_pool_before_resolving_widget() {
    let dir = temp_dir("widget-superseded-pool");
    let mut adapter = opened_adapter(&dir);
    let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
    owner.pool_id.push_str("-superseded");
    adapter
        .jobs
        .lock()
        .unwrap()
        .send(HostJob::WidgetBars {
            generation: 20,
            id: 999,
            session: QueuedSqlAdmission::ExactSql(Some(owner)),
        })
        .unwrap();
    for _ in 0..300 {
        for answer in adapter.poll_jobs() {
            if let AdapterDelivery::WidgetBarsRead {
                generation: 20,
                id: 999,
                bars,
            } = answer
            {
                assert_eq!(
                    bars.unwrap_err(),
                    "The SQL connection changed before the widget could run."
                );
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("missing stale widget reply");
}

#[test]
fn ordinary_widget_uses_its_saved_source_not_the_active_other_profile() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let db_a = dir.join("first.db");
    let db_b = dir.join("second.db");
    // Identical table and SELECT in two databases. Without the new
    // constraint each widget would return the other source's data.
    for (file, label, number) in [(&db_a, "A-actual", 11), (&db_b, "B-actual", 77)] {
        let db = rusqlite::Connection::open(file).unwrap();
        db.execute("CREATE TABLE chart (label TEXT,value INTEGER)", [])
            .unwrap();
        db.execute("INSERT INTO chart VALUES (?1,?2)", (label, number))
            .unwrap();
    }
    let original_a = std::fs::read(&db_a).unwrap();
    let original_b = std::fs::read(&db_b).unwrap();
    let connections = dir.join("connections.json");
    for (id, path) in [("profile-A", &db_a), ("profile-B", &db_b)] {
        let mut cfg = sqlite_config(id, Some(path.to_string_lossy().into_owned()));
        cfg.read_only = true;
        save_connection(&connections, cfg);
    }
    let mut adapter = LiveAdapter::with_file_repository(
        Arc::new(FileConnectionRepository::open(&connections).unwrap()),
        dir,
    );
    assert!(
        !adapter.supports_native_legacy_dashboard_report(),
        "ordinary route only"
    );
    let open = |adapter: &mut LiveAdapter, generation, id: &str| {
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation,
            id: id.into()
        }));
        poll_open(adapter).expect("separate real SQLite profile");
    };
    let read = |adapter: &mut LiveAdapter, generation, id| {
        assert!(adapter.begin_job(AdapterJob::WidgetBars { generation, id }));
        poll_bars(adapter, id)
    };
    let sql = "SELECT label, value FROM chart";
    open(&mut adapter, 1, "profile-A");
    let a = adapter
        .save_dashboard_widget("Repeated title", sql)
        .unwrap();
    assert_eq!(
        read(&mut adapter, 2, a).unwrap(),
        vec![("A-actual".into(), 11)]
    );
    open(&mut adapter, 3, "profile-B");
    let b = adapter
        .save_dashboard_widget("Repeated title", sql)
        .unwrap();
    let wrong = read(&mut adapter, 4, a).unwrap_err();
    assert!(wrong.contains("saved SQL connection"));
    assert!(!wrong.contains("B-actual"));
    assert_eq!(
        read(&mut adapter, 5, b).unwrap(),
        vec![("B-actual".into(), 77)]
    );
    open(&mut adapter, 6, "profile-A");
    assert!(read(&mut adapter, 7, b)
        .unwrap_err()
        .contains("saved SQL connection"));
    assert_eq!(
        read(&mut adapter, 8, a).unwrap(),
        vec![("A-actual".into(), 11)]
    );
    assert!(
        std::fs::read(db_a).unwrap() == original_a
            && std::fs::read(db_b).unwrap() == original_b
    );
}

#[test]
fn ordinary_widget_source_mounted_light_explicit_refusals_and_recovery() {
    use datazen_ui::{app_poll, view, AppState};
    use rune::{Env, Runtime};
    fn wait(
        rt: &mut Runtime<AppState>,
        ready: impl Fn(&Runtime<AppState>) -> bool,
        stage: &str,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !ready(rt) {
            rt.frame(1.0 / 60.0);
            assert!(
                std::time::Instant::now() < deadline,
                "Dashboard mounted timeout: {stage}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    fn dashboard(rt: &mut Runtime<AppState>) {
        // Saved reports use manual refresh by default.
        for key in ["rail-dashboards", "widget-refresh"] {
            wait(rt, |r| r.find(key).is_some(), key);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(1.0 / 60.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..6 {
                rt.frame(1.0 / 60.0);
            }
        }
    }
    fn shows(r: &Runtime<AppState>, key: &str, text: &str) -> bool {
        r.elements()
            .iter()
            .any(|e| !e.exiting && e.path.contains(key) && e.text.as_deref() == Some(text))
    }
    for size in [(960.0, 640.0), (1440.0, 900.0)] {
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path();
        let (db_a, db_b) = (dir.join("a.db"), dir.join("b.db"));
        let store = dir.join("connections.json");
        for (path, id, label, n) in [
            (&db_a, "profile-A", "A-only", 23),
            (&db_b, "profile-B", "B-only", 97),
        ] {
            let db = rusqlite::Connection::open(path).unwrap();
            db.execute("CREATE TABLE chart(label TEXT,value INTEGER)", [])
                .unwrap();
            db.execute("INSERT INTO chart VALUES (?1,?2)", (label, n))
                .unwrap();
            drop(db);
            let mut config = sqlite_config(id, Some(path.to_string_lossy().into_owned()));
            config.read_only = true;
            save_connection(&store, config);
        }
        let make = || {
            LiveAdapter::with_file_repository(
                Arc::new(FileConnectionRepository::open(&store).unwrap()),
                dir,
            )
        };
        let open = |adapter: &mut LiveAdapter, generation, id: &str| {
            assert!(adapter.begin_job(AdapterJob::OpenConnection {
                generation,
                id: id.into()
            }));
            poll_open(adapter).unwrap();
        };
        let sql = "SELECT label, value FROM chart";
        let mut setup = make();
        open(&mut setup, 1, "profile-A");
        let a = setup.save_dashboard_widget("Same title", sql).unwrap();
        let current = setup.save_dashboard_widget("Saved source", sql).unwrap();
        let unbound = setup.save_dashboard_widget("Unbound", sql).unwrap();
        open(&mut setup, 2, "profile-B");
        let b = setup.save_dashboard_widget("Same title", sql).unwrap();
        let board = setup.native_dashboard_board().unwrap().unwrap();
        let reports = setup
            .read_native_dashboard(&board.id)
            .unwrap()
            .unwrap()
            .widgets;
        drop(setup);
        // Historical reports stored a connection without a database. Current
        // reports have both and refresh their saved target independently.
        let workflows = dir.join("workflows.json");
        let mut records: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&workflows).unwrap()).unwrap();
        for native_id in [a, b, unbound] {
            let report = reports
                .iter()
                .find(|widget| {
                    widget.source
                        == datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart {
                            native_id,
                        }
                })
                .unwrap();
            let row = records
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["id"] == report.workflow_id)
                .unwrap();
            let mut spec: serde_yaml::Value =
                serde_yaml::from_str(row["definitionYaml"].as_str().unwrap()).unwrap();
            let fields = spec.as_mapping_mut().unwrap();
            fields.remove(serde_yaml::Value::String("database".into()));
            if native_id == unbound {
                fields.remove(serde_yaml::Value::String("connection".into()));
            }
            row["definitionYaml"] = serde_yaml::to_string(&spec).unwrap().into();
        }
        let workflow_bytes = serde_json::to_vec(&records).unwrap();
        std::fs::write(&workflows, &workflow_bytes).unwrap();
        let dashboard_bytes = std::fs::read(dir.join("dashboards.json")).unwrap();
        let a_bytes = std::fs::read(&db_a).unwrap();
        let b_bytes = std::fs::read(&db_b).unwrap();
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            size,
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.state.desktop = Box::new(make());
        rt.state.sync_desktop_connections();
        rt.poll = Some(app_poll);
        let wrong = "请先打开此报表保存的 SQL 连接，再运行报表。";
        let missing = "此报表没有保存 SQL 连接。请打开所需连接，然后保存一份新报表。";
        let a_notice = format!("widget-chart-notice-{a}");
        let b_notice = format!("widget-chart-notice-{b}");
        let unbound_notice = format!("widget-chart-notice-{unbound}");
        let current_chart = format!("widget-chart-{current}");
        let a_chart = format!("widget-chart-{a}");
        let b_chart = format!("widget-chart-{b}");
        rt.state.open_connection("profile-B");
        wait(
            &mut rt,
            |r| r.state.connection_is_open("profile-B"),
            "real B opens",
        );
        dashboard(&mut rt);
        wait(
            &mut rt,
            |r| {
                shows(r, &current_chart, "A-only 23")
                    && shows(r, &a_notice, wrong)
                    && shows(r, &unbound_notice, missing)
                    && r.find(&b_chart).is_some()
            },
            "B owns only its chart and A/unbound localized refusal",
        );
        assert!(rt.find(&a_chart).is_none(), "A cannot display B data");
        assert!(
            rt.find(&format!("widget-chart-{unbound}")).is_none(),
            "unbound record does not run on B"
        );
        rt.state.open_connection("profile-A");
        wait(
            &mut rt,
            |r| r.state.connection_is_open("profile-A"),
            "real A reopens",
        );
        dashboard(&mut rt);
        wait(
            &mut rt,
            |r| {
                shows(r, &current_chart, "A-only 23")
                    && shows(r, &b_notice, wrong)
                    && shows(r, &unbound_notice, missing)
                    && r.find(&a_chart).is_some()
            },
            "A recovers only its original chart",
        );
        assert!(rt.find(&b_chart).is_none(), "B cannot display A data");
        assert!(
            std::fs::read(&db_a).unwrap() == a_bytes
                && std::fs::read(&db_b).unwrap() == b_bytes
        );
        assert!(
            std::fs::read(workflows).unwrap() == workflow_bytes
                && std::fs::read(dir.join("dashboards.json")).unwrap() == dashboard_bytes
        );
        println!(
            "Ordinary Dashboard Light {}x{} exact profile refusal, unbound guidance, and recovery",
            size.0, size.1
        );
    }
}

#[test]
fn ordinary_widget_source_refuses_unbound_and_explicit_other_namespace() {
    let dir = temp_dir("widget-source-admission");
    let adapter = opened_adapter(&dir);
    let queued = QueuedSqlAdmission::capture(&adapter.session);
    let live = adapter.session.lock().unwrap();
    let mut source = LegacyWidgetSource {
        queued: &queued,
        connection: Some("live"),
        database: None,
        query_connection: None,
        query_database: None,
    };
    assert!(
        source.target_database(&live).is_ok(),
        "old saved same-profile has no explicit namespace"
    );
    source.connection = None;
    assert!(source
        .target_database(&live)
        .unwrap_err()
        .contains("no saved SQL connection"));
    source.connection = Some("live");
    source.database = Some("foreign-namespace");
    assert!(source
        .target_database(&live)
        .unwrap_err()
        .contains("saved SQL database"));
    source.database = Some("main");
    source.query_database = Some("foreign-namespace");
    assert!(source
        .target_database(&live)
        .unwrap_err()
        .contains("saved SQL database"));
    source.query_database = None;
    source.query_connection = Some("other-profile");
    assert!(source
        .target_database(&live)
        .unwrap_err()
        .contains("saved SQL connection"));
    source.query_connection = None;
    assert!(
        source.target_database(&live).is_ok(),
        "exact explicit main on same profile"
    );
}

#[test]
fn dashboard_save_does_not_bind_an_unselected_catalog_fallback() {
    let catalog = ["sales".to_owned(), "inventory".to_owned()];
    assert!(!session_open::dashboard_save_namespace_is_verified(
        None,
        Some("sales"),
        &catalog
    ));
    assert!(!session_open::dashboard_save_namespace_is_verified(
        Some("deleted"),
        Some("sales"),
        &catalog
    ));
    assert!(!session_open::dashboard_save_namespace_is_verified(
        Some("invented"),
        Some("invented"),
        &catalog
    ));
    assert!(!session_open::dashboard_save_namespace_is_verified(None, None, &[]));
    assert!(session_open::dashboard_save_namespace_is_verified(
        Some("inventory"),
        Some("inventory"),
        &catalog
    ));
    assert!(session_open::dashboard_save_namespace_is_verified(
        None,
        Some("sales"),
        &catalog[..1]
    ));
}
