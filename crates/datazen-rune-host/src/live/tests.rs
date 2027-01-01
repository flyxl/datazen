use super::*;
use crate::store::test_support::sqlite_config;
use crate::store::FileConnectionRepository;
use datazen_ui_api::ports::{
    ApplicationPort, BackupPort, ConnectionPort, DashboardEditorPort, DashboardPort,
    DashboardQueryPort, ExportPort, LocalizationPort, PreferencesPort, QueryPort, SchemaPort,
    SqlWorkspacePort, WorkflowPort,
};
use datazen_ui_api::DesktopAdapter;
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn sqlite_close_fifo_acknowledges_only_its_owned_attachment() {
    use datazen_ui_api::native_sql_close::{Outcome, Request};

    let fixtures = temp_dir("owned-sqlite-close");
    let mut adapter = opened_adapter(&fixtures);
    let (driver, old_handle) = {
        let live = adapter.session.lock().unwrap();
        (live.driver.clone().unwrap(), live.handle.clone().unwrap())
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let config = sqlite_config(
        "live",
        Some(fixtures.join("live.db").to_string_lossy().into_owned()),
    );
    let independent = rt.block_on(driver.connect(&config)).unwrap();

    let request = Request {
        request_id: 1,
        owner: adapter.native_sql_close_owner().unwrap(),
    };
    assert_eq!(adapter.begin_native_sql_close(request.clone()), Ok(()));
    let started = std::time::Instant::now();
    let ack = loop {
        if let Some(ack) = adapter.poll_native_sql_close() {
            break ack;
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "close reply did not arrive"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(ack.request, request);
    assert_eq!(ack.outcome, Outcome::Closed);
    assert!(rt
        .block_on(driver.execute(&old_handle, "SELECT 1"))
        .is_err());
    assert!(rt
        .block_on(driver.execute(&independent, "SELECT 1"))
        .is_ok());

    // Same saved ID and public generation, genuinely new driver pool.
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("the saved profile still reopens");
    assert_ne!(adapter.native_sql_close_owner().unwrap(), request.owner);
    assert_eq!(
        adapter.begin_native_sql_close(request.clone()),
        Err(Outcome::Stale)
    );
    let (reply, receive) = std::sync::mpsc::channel();
    adapter
        .jobs
        .lock()
        .unwrap()
        .send(HostJob::CloseSql { request, reply })
        .unwrap();
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(3)).unwrap(),
        Outcome::Stale
    );
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 2,
        sql: "SELECT 23".into()
    }));
    assert_eq!(
        poll_query(&mut adapter).unwrap().rows,
        vec![vec!["23".to_owned()]]
    );
    assert!(rt
        .block_on(driver.execute(&independent, "SELECT 1"))
        .is_ok());
    rt.block_on(driver.disconnect(independent)).unwrap();
}

#[test]
fn saved_workflow_session_admission_rejects_the_same_profile_replacement() {
    let registry = host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let driver = runtime.block_on(registry.get(&"sqlite".into())).unwrap();
    // Synthetic handle identifiers; the test never connects to SQLite.
    let session = |pool: &str| LiveSession {
        connection: Some("fixture".into()),
        generation: 9,
        driver: Some(Arc::clone(&driver)),
        handle: Some(ConnectionHandle {
            id: "fixed-id".into(),
            pool_id: pool.into(),
        }),
        ..LiveSession::default()
    };
    let live = Mutex::new(session("first"));
    let baseline =
        QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&live.lock().unwrap()));
    assert!(baseline.allows(&live));
    *live.lock().unwrap() = session("successor");
    assert!(!baseline.allows(&live));
    assert!(QueuedSqlAdmission::Legacy.allows(&live));
    assert!(!QueuedSqlAdmission::ExactSql(None).allows(&live));
    *live.lock().unwrap() = LiveSession::default();
    assert!(!baseline.allows(&live));
    assert!(QueuedSqlAdmission::ExactSql(None).allows(&live));
}

#[test]
fn run_ask_job_rejects_changed_default_database_and_same_id_successor() {
    let registry = host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let driver = runtime.block_on(registry.get(&"sqlite".into())).unwrap();
    // No actual connection or SQL. Only the queued owner identity is modeled.
    let session = |db: &str, pool: &str| LiveSession {
        connection: Some("fixture".into()),
        database: Some(db.into()),
        generation: 9,
        driver: Some(Arc::clone(&driver)),
        handle: Some(ConnectionHandle {
            id: "fixed-id".into(),
            pool_id: pool.into(),
        }),
        ..LiveSession::default()
    };
    let live = Mutex::new(session("main", "first"));
    let owner = QueuedSqlAdmission::snapshot(&live.lock().unwrap()).unwrap();
    let admission = QueuedSqlAdmission::ExactAsk {
        owner,
        default_database: "main".into(),
    };
    assert!(admission.allows(&live));
    *live.lock().unwrap() = session("other", "first");
    assert!(!admission.allows(&live));
    *live.lock().unwrap() = session("main", "successor");
    assert!(!admission.allows(&live));
    *live.lock().unwrap() = LiveSession::default();
    assert!(!admission.allows(&live));
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-live-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Build a real sqlite database with two tables, through the driver
/// itself. The empty file is created first — the driver's
/// `create_if_missing` is false, so a missing file is a connect error,
/// not a fresh database (the same shape as the repo's other real-sqlite
/// fixtures). The fixture runs inside its own current-thread tokio
/// runtime, as the worker's jobs do.
fn create_sqlite_file(path: &std::path::Path) {
    create_sqlite_file_with_shared(path, None);
}

fn create_sqlite_file_with_shared(path: &std::path::Path, column: Option<&str>) {
    std::fs::File::create(path).expect("the empty database file is created");
    let registry = host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the fixture runtime starts");
    runtime.block_on(async {
        let driver = registry
            .get(&"sqlite".into())
            .await
            .expect("the sqlite driver is linked into the host");
        let config = sqlite_config("fixture", Some(path.to_string_lossy().into_owned()));
        let handle = driver.connect(&config).await.expect("the fixture database opens");
        if let Some(column) = column {
            driver.execute(&handle, &format!("CREATE TABLE shared ({column} TEXT)")).await.unwrap();
            driver.execute(&handle, &format!("INSERT INTO shared VALUES ('{column}')")).await.unwrap();
        }
        driver
            .execute(&handle, "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)")
            .await
            .expect("the users table is created");
        driver
            .execute(&handle, "CREATE TABLE events (id INTEGER PRIMARY KEY, label TEXT)")
            .await
            .expect("the events table is created");
        for index in 0..60 {
            driver
                .execute(&handle, &format!(
                    "INSERT INTO users (id, name) VALUES ({index}, 'user-{index:02}')"
                ))
                .await
                .expect("the fixture row is inserted");
        }
        driver
            .execute(&handle, "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), note TEXT)")
            .await
            .expect("the orders table with a foreign key is created");
        driver
            .execute(&handle, "CREATE UNIQUE INDEX idx_orders_note ON orders(note)")
            .await
            .expect("the unique index is created");
        crate::store::test_support::finish_sqlite_fixture(driver.as_ref(), handle).await;
    });
}

/// Save a connection over the file store, through the use case.
fn save_connection(store_path: &std::path::Path, config: datazen_driver_api::ConnectionConfig) {
    let service = ConnectionService::new(Arc::new(
        FileConnectionRepository::open(store_path).unwrap(),
    ));
    let scope = crate::host_connection_scope();
    futures_executor::block_on(service.save(&scope, config)).unwrap();
}

#[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
#[test]
fn opted_in_legacy_report_real_adapter_queue_retires_old_and_returns_exact_row() {
    use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
    use datazen_ui_api::native_legacy_dashboard_report::{ReportNumber, ReportRow, RunRequest};
    use std::os::unix::fs::PermissionsExt;
    let scratch = tempfile::tempdir().unwrap();
    let base = scratch.path().canonicalize().unwrap();
    let dir = base.join("datazen-native");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let db = dir.join("live.db");
    create_sqlite_file(&db);
    // Set up only this synthetic existing database with rollback journal,
    // independent of the report's real read-only connection and guards.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let driver = datazen_driver_bundle::file::driver();
            let cfg = sqlite_config("seed", Some(db.to_string_lossy().into_owned()));
            let h = driver.connect(&cfg).await.unwrap();
            driver
                .query(&h, "PRAGMA journal_mode=DELETE")
                .await
                .unwrap();
            driver.disconnect(h).await.unwrap();
        });
    let connections = dir.join("connections.json");
    let mut config = sqlite_config("live", Some(db.to_string_lossy().into_owned()));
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
    let mut adapter = LiveAdapter::with_file_repository(
        Arc::new(FileConnectionRepository::open(&connections).unwrap()),
        &dir,
    )
    .with_startup_diagnostics(anchor);
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("real read-only stock SQLite connection");
    let id = adapter
        .save_dashboard_widget("Same title", "SELECT '真实' AS label, -1.25 AS value")
        .unwrap();
    let second = adapter
        .save_dashboard_widget("Same title", "SELECT 'Sibling' AS label, 77 AS value")
        .unwrap();
    assert_ne!(id, second);
    let board = adapter.native_dashboard_board().unwrap().unwrap();
    let exact = adapter.read_native_dashboard(&board.id).unwrap().unwrap();
    let widget = exact
        .widgets
        .into_iter()
        .find(|widget| {
            widget.source
                == datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart {
                    native_id: id,
                }
        })
        .unwrap();
    let request = RunRequest {
        board_id: board.id,
        widget_id: widget.id,
        workflow_id: widget.workflow_id,
        generation: 2,
    };
    assert!(adapter.supports_native_legacy_dashboard_report());
    {
        let s = adapter.session.lock().unwrap();
        assert!(s.read_only, "opened session is not read-only");
        assert!(
            s.driver
                .as_ref()
                .is_some_and(|d| d.supports_retained_report()),
            "driver did not advertise report capability"
        );
        assert!(
            s.retained_report_source.is_some(),
            "driver did not retain the actual open source"
        );
        assert!(
            s.opened_report_profile.is_some(),
            "profile ticket was not bound to the actual open"
        );
        assert!(
            QueuedSqlAdmission::snapshot(&s).is_some() && s.database.is_some(),
            "SQL session ownership missing"
        );
    }
    assert!(
        adapter.dashboard_store.legacy_report_cached_shape(&request),
        "saved widget shape unavailable"
    );
    assert!(adapter.native_legacy_dashboard_report_available(&request));
    assert!(
        !adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }),
        "unbound fallback unavailable in opt-in"
    );
    let wrong = RunRequest {
        widget_id: uuid::Uuid::new_v4().to_string(),
        ..request.clone()
    };
    assert!(!adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(wrong)));
    let bytes = std::fs::read(&db).unwrap();
    assert!(adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone())));
    assert!(!adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone())));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    'result: loop {
        for answer in adapter.poll_jobs() {
            if let AdapterDelivery::NativeLegacyDashboardReportRan {
                request: actual,
                result,
            } = answer
            {
                assert_eq!(actual, request);
                assert_eq!(
                    result,
                    Ok(vec![ReportRow {
                        label: "真实".into(),
                        value: ReportNumber::Real(-1.25)
                    }])
                );
                break 'result;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "real exact report queue timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        !adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone())),
        "same request cannot rerun"
    );
    assert!(
        std::fs::read(&db).unwrap() == bytes,
        "the explicit report changed database bytes"
    );
    let histories = || {
        ["query-history.json", "workflow-run-history.json"].map(|name| {
            match std::fs::read(dir.join(name)) {
                Ok(bytes) => Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => panic!("unexpected history read error: {e}"),
            }
        })
    };
    let history_before = histories();
    // One real open remains active. Replace its database *at the same
    // pathname* with an identical copy: equal bytes are NOT identity.
    let original = dir.join("live-original.db");
    std::fs::rename(&db, &original).unwrap();
    std::fs::copy(&original, &db).unwrap();
    let replaced = RunRequest {
        generation: 3,
        ..request.clone()
    };
    assert!(adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(replaced.clone())));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    'refused: loop {
        for answer in adapter.poll_jobs() {
            if let AdapterDelivery::NativeLegacyDashboardReportRan {
                request: actual,
                result,
            } = answer
            {
                assert_eq!(actual, replaced);
                assert!(result.is_err(), "replacement must never deliver rows");
                break 'refused;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "replaced source reply timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(histories(), history_before);
    // Restore the original inode, isolate the second case: an independent
    // writer switches the same public profile ID to a different file
    // while the originally opened A handle and its generation remain live.
    std::fs::rename(&original, &db).unwrap();
    let other = dir.join("other.db");
    std::fs::copy(&db, &other).unwrap();
    let mut changed = sqlite_config("live", Some(other.to_string_lossy().into_owned()));
    changed.read_only = true;
    save_connection(&connections, changed);
    assert!(
        !adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(RunRequest {
            generation: 4,
            ..request
        })),
        "reassigned profile must not enqueue or silently reconnect"
    );
    assert!(!adapter
        .poll_jobs()
        .iter()
        .any(|d| matches!(d, AdapterDelivery::NativeLegacyDashboardReportRan { .. })));
    assert_eq!(histories(), history_before);
}

#[cfg(all(
    target_os = "linux",
    feature = "native-legacy-dashboard-report",
    feature = "native-workflow-widget-run"
))]
#[test]
fn integer_table_live_queue_publishes_reopens_and_revokes_display() {
    integer_display_case(false);
}

#[cfg(all(
    target_os = "linux",
    feature = "native-legacy-dashboard-report",
    feature = "native-workflow-widget-run"
))]
#[test]
#[ignore = "wall-clock continuity across the 60-second execution authority deadline"]
fn integer_table_archived_display_outlives_run_authority() {
    integer_display_case(true);
}

#[cfg(all(
    target_os = "linux",
    feature = "native-legacy-dashboard-report",
    feature = "native-workflow-widget-run"
))]
fn integer_display_case(wait_for_expiry: bool) {
    use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
    use datazen_ui_api::native_dashboard_integer_table::{
        Action, Outcome,
        ReportScalar::{Integer, Null, Real, Text},
        Target,
    };
    use datazen_ui_api::native_dashboard_sql_add::Request;
    use std::os::unix::fs::PermissionsExt;
    fn act(a: &mut LiveAdapter, t: &Target, op: Action) -> Outcome {
        assert!(
            a.begin_native_dashboard_integer_table(t, op.clone()),
            "explicit action refused: {op:?}"
        );
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            a.poll_jobs();
            if let Some((target, actual, result)) = a.poll_native_dashboard_integer_table() {
                assert_eq!((&target, &actual), (t, &op));
                return result;
            }
            assert!(std::time::Instant::now() < end, "queue timeout");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let dir = base.join("datazen-native");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let db = dir.join("fixture.db");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE items (id INTEGER PRIMARY KEY, qty ANY, fee ANY) STRICT;
            INSERT INTO items VALUES(1,NULL,9223372036854775807),(2,-7.25,'原始')").unwrap();
    drop(c);
    let connections = dir.join("connections.json");
    let mut config = sqlite_config("live", Some(db.to_string_lossy().into_owned()));
    config.read_only = true;
    save_connection(&connections, config);
    std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
    let open = || {
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(base.as_os_str()),
            home: None,
        })
        .unwrap();
        let mut a = LiveAdapter::with_file_repository(
            Arc::new(FileConnectionRepository::open(&connections).unwrap()),
            &dir,
        )
        .with_startup_diagnostics(anchor);
        assert!(a.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut a).unwrap();
        a
    };
    let mut a = open();
    let board = a.create_first_native_dashboard("Reports").unwrap();
    let p = a.prepare_native_dashboard_sql_add(&board.id).unwrap();
    let widget = a
        .save_native_dashboard_sql_add(Request {
            lease: p.lease,
            board_id: p.board_id,
            connection_id: p.connection_id,
            database: p.database_options.default.unwrap(),
            sql: "SELECT id, qty, fee FROM items ORDER BY id ASC LIMIT 12".into(),
            title: Some("Saved table".into()),
            view_mode: datazen_ui_api::dashboard_types::ViewMode::Table,
            chart_config: None,
        })
        .unwrap();
    let saved = a.read_native_dashboard(&board.id).unwrap().unwrap();
    let w = saved.widgets.iter().find(|w| w.id == widget).unwrap();
    let target = Target {
        board: board.id,
        widget,
        workflow: w.workflow_id.clone(),
    };
    assert!(matches!(act(&mut a,&target,Action::History),Outcome::History(v) if v.is_empty()));
    let Outcome::Published(id) = act(&mut a, &target, Action::Run) else {
        panic!("no published run")
    };
    drop(a);
    let mut a = open();
    // Change live row values in-place; archived detail must not reread this query.
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute("UPDATE items SET qty=123 WHERE id=2", [])
        .unwrap();
    drop(c);
    let Outcome::History(v) = act(&mut a, &target, Action::History) else {
        panic!("no history")
    };
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].execution, id);
    assert_eq!(v[0].row_count, 2);
    let Outcome::ScalarDetail(table) = act(&mut a, &target, Action::Detail(id.clone())) else {
        panic!("no detail")
    };
    assert_eq!(table.columns, ["id", "qty", "fee"]);
    assert_eq!(
        table.rows,
        [
            vec![Integer(1), Null, Integer(i64::MAX)],
            vec![Integer(2), Real(-7.25), Text("原始".into())]
        ]
    );
    let lease = a
        .native_dashboard_integer_table_display_lease(&target)
        .unwrap();
    assert!(a.native_dashboard_integer_table_display_current(&target, &lease));
    if wait_for_expiry {
        std::thread::sleep(std::time::Duration::from_secs(61));
        assert!(a.native_dashboard_integer_table_display_current(&target, &lease));
    }
    a.release_native_dashboard_integer_display(&target, &lease);
    assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
    assert!(matches!(act(&mut a,&target,Action::History),Outcome::History(v) if v.len()==1));
    let next = a
        .native_dashboard_integer_table_display_lease(&target)
        .unwrap();
    a.release_native_dashboard_integer_display(&target, &lease);
    let lease = next;
    assert!(a.native_dashboard_integer_table_display_current(&target, &lease));
    let recipe = dir.join("workflows.json");
    let recipe_backup = dir.join("old-workflows");
    std::fs::rename(&recipe, &recipe_backup).unwrap();
    std::fs::copy(&recipe_backup, &recipe).unwrap();
    assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
    std::fs::rename(&recipe_backup, &recipe).unwrap();
    assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
    assert!(matches!(act(&mut a,&target,Action::History),Outcome::History(v) if v.len()==1));
    let lease = a
        .native_dashboard_integer_table_display_lease(&target)
        .unwrap();
    let old = dir.join("original.db");
    std::fs::rename(&db, &old).unwrap();
    std::fs::copy(&old, &db).unwrap();
    assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
    assert!(!a.begin_native_dashboard_integer_table(&target, Action::Detail(id)));
}

// Test-only addition to live.rs's tests module; run the existing exact host owner target.
#[cfg(target_os = "linux")]
#[test]
fn legacy_dashboard_mounted_light_reports_follow_compiled_capability() {
    use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
    use datazen_ui::{app_poll, view, AppState};
    use rune::{Env, Runtime};
    use std::os::unix::fs::PermissionsExt;
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        for _ in 0..24 {
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("unmounted {key}"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
    }
    fn wait(rt: &mut Runtime<AppState>, key: &str) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rt.find(key).is_none() {
            rt.frame(1.0 / 60.0);
            assert!(std::time::Instant::now() < end, "unmounted result {key}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
    }
    for size in [(960.0, 640.0), (1440.0, 900.0)] {
        let scratch = tempfile::tempdir().unwrap();
        let base = scratch.path().canonicalize().unwrap();
        let dir = base.join("datazen-native");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let db = dir.join("live.db");
        let seed = rusqlite::Connection::open(&db).unwrap();
        seed.execute_batch("PRAGMA journal_mode=DELETE;
                CREATE TABLE legacy_report_values (id INTEGER PRIMARY KEY,label TEXT NOT NULL,value ANY NOT NULL) STRICT;
                INSERT INTO legacy_report_values VALUES (1,'Same',-3.25),(2,'Same',2),(3,'零',0),(4,'🧪 integer',9007199254740993);").unwrap();
        drop(seed);
        let connections = dir.join("connections.json");
        let mut cfg = sqlite_config("live", Some(db.to_string_lossy().into_owned()));
        cfg.read_only = true;
        save_connection(&connections, cfg);
        std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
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
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("actual named read-only SQLite connection");
        let id=adapter.save_dashboard_widget("Same title",
            r#"SELECT "label" AS label, "value" AS value FROM main."legacy_report_values" ORDER BY 1, 2 LIMIT 4"#).unwrap();
        let sibling = adapter
            .save_dashboard_widget("Same title", "SELECT 'Sibling' AS label, 77 AS value")
            .unwrap();
        assert_ne!(id, sibling);
        let original = std::fs::read(&db).unwrap();
        let board = std::fs::read(dir.join("dashboards.json")).unwrap();
        let board_info = adapter.native_dashboard_board().unwrap().unwrap();
        let selected_widget = adapter
            .read_native_dashboard(&board_info.id)
            .unwrap()
            .unwrap()
            .widgets
            .into_iter()
            .find(|w| {
                w.source
                    == datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart {
                        native_id: id,
                    }
            })
            .unwrap()
            .id;
        let opt_in = adapter.supports_native_legacy_dashboard_report();
        assert_eq!(opt_in, cfg!(feature = "native-legacy-dashboard-report"));

        let mut rt = Runtime::new(
            AppState::default(),
            view,
            size,
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.state.desktop = Box::new(adapter);
        rt.poll = Some(app_poll);
        click(&mut rt, "rail-dashboards");
        let selected = format!("dashboard-legacy-run-{id}");
        let other = format!("dashboard-legacy-run-{sibling}");
        if opt_in {
            assert!(rt.find(&format!("{selected}-idle")).is_some());
            assert!(rt.find(&format!("{other}-idle")).is_some());
            assert!(rt.find(&format!("{selected}-output-rows")).is_none());
            // A real selected card (two deliberately share a title) opens the
            // title-only drawer. Cancel must not trigger Test/Run or write history.
            let edit = format!("dashboard-widget-title-edit-{selected_widget}");
            let history = || {
                [
                    "query-history.json",
                    "workflow-run-history.json",
                    "workflows.json",
                ]
                .map(|name| match std::fs::read(dir.join(name)) {
                    Ok(bytes) => Some(bytes),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => panic!("fixture read failed: {e}"),
                })
            };
            let history_before = history();
            click(&mut rt, &edit);
            wait(&mut rt, "dashboard-widget-title-input");
            click(&mut rt, "dashboard-widget-title-cancel");
            assert!(rt.find("dashboard-widget-title-input").is_none());
            assert!(rt.find(&format!("{selected}-idle")).is_some());
            assert!(rt.find(&format!("{other}-idle")).is_some());
            assert_eq!(history(), history_before);
            assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board);
            assert_eq!(std::fs::read(&db).unwrap(), original);
            click(&mut rt, &edit);
            wait(&mut rt, "dashboard-widget-title-input");
            rt.ime(rune::Ime::Commit("Renamed proof".into()));
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }
            click(&mut rt, "dashboard-widget-title-save");
            assert!(rt.find("dashboard-widget-title-input").is_none());
            let edited_board_bytes = std::fs::read(dir.join("dashboards.json")).unwrap();
            let edited: serde_json::Value =
                serde_json::from_slice(&edited_board_bytes).unwrap();
            let prior: serde_json::Value = serde_json::from_slice(&board).unwrap();
            let updated = edited["widgets"].as_array().unwrap();
            let mut title = String::new();
            for (after, before) in updated.iter().zip(prior["widgets"].as_array().unwrap()) {
                if before["id"].as_str() == Some(selected_widget.as_str()) {
                    title = after["title"].as_str().unwrap().to_owned();
                    assert!(
                        title.contains("Renamed proof"),
                        "typed title did not reach store"
                    );
                    let mut actual = after.clone();
                    actual["title"] = before["title"].clone();
                    actual["updatedAt"] = before["updatedAt"].clone();
                    assert_eq!(&actual, before);
                } else {
                    assert_eq!(after, before);
                }
            }
            assert!(!title.is_empty());
            assert!(rt
                .elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(title.as_str())));
            assert_eq!(history(), history_before);
            assert_eq!(std::fs::read(&db).unwrap(), original);
            assert!(rt.find(&format!("{selected}-idle")).is_some());
            assert!(rt.find(&format!("{other}-idle")).is_some());
            click(&mut rt, &selected);
            wait(&mut rt, &format!("{selected}-output-row-3-value"));
            let els = rt.elements();
            let render = |index: usize, part: &str| {
                let key = format!("{selected}-output-row-{index}-{part}");
                els.iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                    .and_then(|e| e.text.as_deref())
                    .expect("actual mounted text")
            };
            for (i, (name, value)) in [
                ("Same", "-3.25"),
                ("Same", "2"),
                ("零", "0"),
                ("🧪 integer", "9007199254740993"),
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(render(i, "label"), name);
                assert_eq!(render(i, "value"), value);
            }
            assert!(
                rt.find(&format!("{other}-idle")).is_some(),
                "same-title sibling must not run"
            );
            assert_eq!(
                std::fs::read(dir.join("dashboards.json")).unwrap(),
                edited_board_bytes
            );
            drop(rt);
            let anchor = ProfileAnchor::capture(DefaultProfile {
                connections: &connections,
                override_present: false,
                xdg_data_home: Some(base.as_os_str()),
                home: None,
            })
            .unwrap();
            let adapter = LiveAdapter::with_file_repository(
                Arc::new(FileConnectionRepository::open(&connections).unwrap()),
                &dir,
            )
            .with_startup_diagnostics(anchor);
            rt = Runtime::new(
                AppState::default(),
                view,
                size,
                Env {
                    system_dark: false,
                    scale: 1.0,
                },
            );
            rt.state.desktop = Box::new(adapter);
            rt.poll = Some(app_poll);
            click(&mut rt, "rail-dashboards");
            let mounted = rt.elements();
            assert!(mounted
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(title.as_str())));
            assert!(mounted
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some("Same title")));
            assert!(rt.find(&format!("{selected}-output-rows")).is_none());
            assert_eq!(history(), history_before);
        } else {
            assert!(
                rt.find(&selected).is_none(),
                "ordinary Basic does not enable this opt-in"
            );
            wait(&mut rt, &format!("widget-chart-{sibling}"));
            wait(&mut rt, &format!("widget-chart-{id}"));
            assert!(
                rt.find(&format!("widget-chart-{id}")).is_some(),
                "ordinary Basic's old report still functions"
            );
        }
        assert_eq!(
            std::fs::read(&db).unwrap(),
            original,
            "real read-only DB bytes unchanged"
        );
        if !opt_in {
            assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board);
        }
        eprintln!(
            "Dashboard mounted Light {}x{} opt_in={opt_in} real exact row",
            size.0, size.1
        );
    }
}

#[test]
fn native_connection_open_refuses_saved_tunnel_instead_of_opening_direct() {
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("connections.json");
    let database = root.path().join("must-not-open.sqlite");
    let tunnels = root.path().join("tunnels.json");
    let known = "saved-proxy-fixture";
    std::fs::write(
        &tunnels,
        serde_json::json!([{
            "id": known, "name": "Synthetic HTTP proxy", "kind": "httpProxy",
            "httpProxy": {"host": "127.0.0.1", "port": 8080, "scheme": "http"}
        }])
        .to_string(),
    )
    .unwrap();
    let summaries = crate::live_tunnels::NativeTunnelFile::new(root.path())
        .summaries()
        .unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].id, known);
    assert_eq!(
        summaries[0].kind,
        datazen_ui_api::SavedTunnelKind::HttpProxy
    );
    for (profile, tunnel) in [
        ("known", known),
        ("missing", "absent-proxy"),
        ("invalid", ""),
    ] {
        let mut config = crate::store::test_support::sqlite_config(
            profile,
            Some(database.to_string_lossy().into_owned()),
        );
        config.tunnel_id = Some(tunnel.into());
        save_connection(&store_path, config);
    }
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
    let service = ConnectionService::new(repository);
    let registry = host_registry();
    let session = Arc::new(Mutex::new(LiveSession::default()));
    let schemas = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let before = std::fs::read(&store_path).unwrap();
    for profile in ["known", "missing", "invalid"] {
        let result = futures_executor::block_on(open_connection(
            None,
            &service,
            root.path(),
            &registry,
            &session,
            &schemas,
            &mut Default::default(),
            profile,
            1,
        ));
        assert_eq!(
            result.unwrap_err(),
            "This operation cannot open the configured tunnel."
        );
        assert!(!session.lock().unwrap().is_open());
    }
    assert!(
        !database.exists(),
        "no direct driver should have opened the file"
    );
    assert_eq!(std::fs::read(&store_path).unwrap(), before);
}

/// Poll the adapter until its open job answers (the worker thread runs
/// concurrently; a short retry window is plenty for a local file).
fn poll_open(adapter: &mut LiveAdapter) -> Result<Catalog, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::ConnectionOpened { catalog, .. } = delivery {
                return catalog;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the open job never answered");
}

mod query_tool_metadata_tests;

mod create_table_tests;

mod index_change_tests;

/// E4: the host's registry admits the basic SKU's eleven factory ids —
/// the static list is the host's whole driver declaration, and
/// `available_types` answers exactly it.
#[test]
fn basic_admitted_registry_exposes_only_the_redis_settings_descriptor() {
    let dir = tempfile::tempdir().unwrap();
    let repo =
        Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap());
    let adapter = LiveAdapter::with_data_dir(repo, dir.path());
    let engines = adapter.available_engines();
    for id in ["redis", "postgresql", "mysql", "sqlite"] {
        assert!(engines.iter().any(|engine| engine == id), "missing {id}");
    }
    let contributions = adapter.native_driver_settings_contributions();
    assert_eq!(
        contributions.as_slice(),
        &[super::native_driver_settings::admitted_contribution("redis").unwrap()]
    );
    assert_eq!(contributions[0].entries.len(), 2);
}

#[test]
fn the_host_registry_admits_the_basic_sku_eleven_factories() {
    let registry = host_registry();
    assert_eq!(
        registry.available_types(),
        vec![
            "cloudberry".to_string(),
            "doris".to_string(),
            "manticore".to_string(),
            "mariadb".to_string(),
            "mysql".to_string(),
            "ob_oracle".to_string(),
            "postgresql".to_string(),
            "questdb".to_string(),
            "redis".to_string(),
            "sqlite".to_string(),
            "starrocks".to_string(),
        ],
        "the declaration is the basic preset, sorted"
    );
}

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
fn the_live_adapter_opens_a_real_sqlite_session_and_lists_its_tables() {
    let dir = temp_dir("open");
    let database = dir.join("live.db");
    create_sqlite_file(&database);
    let store_path = dir.join("connections.json");
    save_connection(
        &store_path,
        sqlite_config("live", Some(database.to_string_lossy().into_owned())),
    );

    let mut adapter = LiveAdapter::new(Arc::new(
        FileConnectionRepository::open(&store_path).unwrap(),
    ));
    // The connection list still answers synchronously from the file.
    let listed = adapter.list_connections().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "live");
    assert_eq!(listed[0].engine, "sqlite");

    assert!(
        adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }),
        "the live host takes the open job"
    );
    let catalog = poll_open(&mut adapter).expect("the session opens");
    // sqlite: one database "main", one schema node named for the database
    // (the driver has no schema level), both tables in sqlite_master's
    // name order.
    assert_eq!(catalog.databases.len(), 1);
    assert_eq!(catalog.databases[0].name, "main");
    assert_eq!(catalog.databases[0].schemas.len(), 1);
    let schema = &catalog.databases[0].schemas[0];
    assert_eq!(schema.name, "main");
    assert_eq!(
        schema.tables,
        vec![
            "events".to_string(),
            "orders".to_string(),
            "users".to_string()
        ]
    );

    // The session stays for the reads and commits that follow (N4/N5).
    assert!(
        adapter.session().lock().unwrap().is_open(),
        "the live session is kept"
    );
}

#[test]
fn a_bad_database_file_answers_an_error_and_the_adapter_survives() {
    let dir = temp_dir("bad");
    let bad = dir.join("bad.db");
    std::fs::write(&bad, b"this is not a database").unwrap();
    let good = dir.join("good.db");
    create_sqlite_file(&good);
    let store_path = dir.join("connections.json");
    save_connection(
        &store_path,
        sqlite_config("bad", Some(bad.to_string_lossy().into_owned())),
    );
    save_connection(
        &store_path,
        sqlite_config("good", Some(good.to_string_lossy().into_owned())),
    );

    let mut adapter = LiveAdapter::new(Arc::new(
        FileConnectionRepository::open(&store_path).unwrap(),
    ));
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "bad".into()
    }));
    let error = poll_open(&mut adapter).expect_err("the bad file does not open");
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");

    // The adapter is not poisoned: the good connection opens after the
    // failure, and the session replaces the never-opened one.
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: "good".into()
    }));
    let catalog = poll_open(&mut adapter).expect("the good connection opens after the failure");
    assert_eq!(catalog.databases[0].schemas[0].tables.len(), 3);
}

#[test]
fn an_unknown_connection_answers_a_sentence() {
    let dir = temp_dir("unknown");
    let store_path = dir.join("connections.json");
    let mut adapter = LiveAdapter::new(Arc::new(
        FileConnectionRepository::open(&store_path).unwrap(),
    ));
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "nope".into()
    }));
    let error = poll_open(&mut adapter).expect_err("an unknown id is a failure");
    assert!(
        error.contains("no connection"),
        "the sentence names it: {error}"
    );
}

#[test]
fn native_table_count_uses_only_valid_fresh_driver_evidence() {
    use datazen_driver_api::CountStrategy::{Estimated, Exact, Unsupported};
    use NativeTableRowCount as Count;

    assert_eq!(
        native_table_row_count(Some(0), Some(Exact)),
        Count::Exact(0)
    );
    assert_eq!(
        native_table_row_count(Some(5_000_000_001), Some(Exact)),
        Count::Exact(5_000_000_001),
    );
    assert_eq!(
        native_table_row_count(Some(7), Some(Estimated)),
        Count::Estimated(7),
    );
    for (value, kind) in [
        (Some(8), Some(Unsupported)),
        (Some(-1), Some(Estimated)),
        (None, Some(Exact)),
        (Some(8), None),
        (None, None),
    ] {
        assert_eq!(native_table_row_count(value, kind), Count::Unknown);
    }
}

/// Poll the adapter until its read job answers.
fn poll_native_read(adapter: &mut LiveAdapter) -> Result<NativeTablePage, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::NativeTablePage { page, .. } = delivery {
                return page;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the read job never answered");
}

#[test]
fn native_table_read_carries_the_scoped_driver_column_types() {
    let root = tempfile::tempdir().expect("disposable SQLite database");
    let mut adapter = opened_adapter(root.path());
    for (generation, table, names, types) in [
        (2, "users", &["id", "name"][..], &["INTEGER", "TEXT"][..]),
        (
            3,
            "orders",
            &["id", "user_id", "note"][..],
            &["INTEGER", "INTEGER", "TEXT"][..],
        ),
    ] {
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation,
            table: table.into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let read = poll_native_read(&mut adapter).expect("the scoped table read succeeds");
        assert_eq!(read.page.table, table);
        assert_eq!(
            read.page
                .columns
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            names
        );
        assert_eq!(
            read.column_types
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            types
        );
    }
}

fn poll_read(adapter: &mut LiveAdapter) -> Result<TablePage, String> {
    poll_native_read(adapter).map(|read| {
        assert_eq!(
            read.row_count,
            NativeTableRowCount::Exact(u64::from(read.page.total_rows)),
            "the existing fixture uses the default exact count",
        );
        read.page
    })
}

/// Poll the adapter until its structure job answers (E1).
fn poll_structure(adapter: &mut LiveAdapter, table: &str) -> Result<TableStructure, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::StructureRead {
                table: answered,
                structure,
                ..
            } = delivery
            {
                if answered == table {
                    return structure;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the structure job never answered");
}

#[test]
fn bound_structure_dispatch_rejects_a_superseded_sqlite_session() {
    use datazen_ui_api::NativeStructureTarget;
    let dir = temp_dir("bound-structure");
    let store = dir.join("connections.json");
    let a = dir.join("first.db");
    let b = dir.join("second.db");
    create_sqlite_file_with_shared(&a, Some("first_only"));
    create_sqlite_file_with_shared(&b, Some("second_only"));
    let before = [std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()];
    let mut first = sqlite_config("first", Some(a.to_string_lossy().into_owned()));
    first.read_only = true;
    let mut second = sqlite_config("second", Some(b.to_string_lossy().into_owned()));
    second.read_only = true;
    save_connection(&store, first);
    save_connection(&store, second);
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store).unwrap()),
        &dir,
    );
    let open = |adapter: &mut LiveAdapter, session, connection: &str| {
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: session,
            id: connection.into()
        }));
        let catalog = poll_open(adapter).unwrap();
        let (db, schema) = catalog
            .databases
            .iter()
            .find_map(|db| {
                db.schemas
                    .iter()
                    .find(|schema| schema.tables.iter().any(|name| name == "shared"))
                    .map(|schema| (db, schema))
            })
            .unwrap();
        NativeStructureTarget {
            connection: connection.into(),
            session,
            database: db.name.clone(),
            schema: schema.name.clone(),
            table: "shared".into(),
        }
    };
    let read = |adapter: &mut LiveAdapter, generation, target: &NativeStructureTarget| {
        assert!(adapter.begin_job(AdapterJob::ReadBoundStructure {
            generation,
            target: target.clone()
        }));
        for _ in 0..300 {
            for delivered in adapter.poll_jobs() {
                if let AdapterDelivery::BoundStructure {
                    generation: got,
                    target: owner,
                    result,
                } = delivered
                {
                    assert_eq!(got, generation);
                    assert_eq!(&owner, target);
                    return result;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("bound read did not answer")
    };
    let read_rows = |adapter: &mut LiveAdapter, generation, target: &NativeStructureTarget| {
        assert!(adapter.begin_job(AdapterJob::ReadBoundTable {
            generation,
            target: target.clone(),
            page: 0,
            page_size: 5,
            sort: None,
            filter: None,
            structured: vec![],
            value_search: None,
        }));
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::BoundTable {
                    generation: got,
                    target: owner,
                    result,
                } = delivery
                {
                    assert_eq!(got, generation);
                    assert_eq!(&owner, target);
                    return result.map(|page| page.page.rows);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("bound row job did not answer")
    };
    let first = open(&mut adapter, 1, "first");
    assert_eq!(
        read(&mut adapter, 80, &first).unwrap().columns[0].name,
        "first_only"
    );
    assert_eq!(
        read_rows(&mut adapter, 90, &first).unwrap(),
        vec![vec!["first_only".to_owned()]]
    );
    let second = open(&mut adapter, 2, "second");
    assert!(read_rows(&mut adapter, 91, &first).is_err());
    assert_eq!(
        read_rows(&mut adapter, 92, &second).unwrap(),
        vec![vec!["second_only".to_owned()]]
    );
    assert!(read(&mut adapter, 81, &first).is_err());
    assert_eq!(
        read(&mut adapter, 82, &second).unwrap().columns[0].name,
        "second_only"
    );
    assert_eq!(
        [std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()],
        before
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
fn remaining_read_only_fifo_routes_report_stale_pool_without_querying_it() {
    let dir = temp_dir("read-admission-old-pool");
    let mut adapter = opened_adapter(&dir);
    let stale = || {
        let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
        owner.pool_id.push_str("-superseded");
        QueuedSqlAdmission::ExactSql(Some(owner))
    };
    for job in [
        HostJob::ExplainQuery {
            generation: 20,
            session: stale(),
            sql: "SELECT 1".into(),
            stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            target: None,
        },
        HostJob::InboundRefs {
            generation: 21,
            session: stale(),
            table: "orders".into(),
        },
        HostJob::ValueSearch {
            generation: 22,
            session: stale(),
            value: "fixture".into(),
            mode: "contains".into(),
        },
    ] {
        adapter.jobs.lock().unwrap().send(job).unwrap();
    }
    let mut replies = [false; 3];
    for _ in 0..300 {
        for answer in adapter.poll_jobs() {
            let (i, error) = match answer {
                AdapterDelivery::QueryExplained {
                    generation: 20,
                    result,
                } => (0, result.err()),
                AdapterDelivery::InboundRefsRead {
                    generation: 21,
                    refs,
                    ..
                } => (1, refs.err()),
                AdapterDelivery::ValueSearched {
                    generation: 22,
                    hits,
                } => (2, hits.err()),
                _ => continue,
            };
            assert!(error.unwrap().starts_with("The SQL connection changed"));
            replies[i] = true;
        }
        if replies.iter().all(|received| *received) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("missing stale read replies: {replies:?}");
}

#[test]
fn structure_fifo_rejects_an_old_pool_for_the_same_profile_and_generation() {
    let dir = temp_dir("structure-old-pool");
    let mut adapter = opened_adapter(&dir);
    let mut previous = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
    previous.pool_id.push_str("-superseded");
    adapter
        .jobs
        .lock()
        .unwrap()
        .send(HostJob::ReadStructure {
            generation: 2,
            table: "orders".into(),
            session: QueuedSqlAdmission::ExactSql(Some(previous)),
        })
        .unwrap();
    assert!(poll_structure(&mut adapter, "orders")
        .unwrap_err()
        .starts_with("The SQL connection changed"));
    assert!(adapter.begin_job(AdapterJob::ReadStructure {
        generation: 3,
        table: "orders".into(),
    }));
    assert!(!poll_structure(&mut adapter, "orders")
        .unwrap()
        .columns
        .is_empty());
}

#[test]
fn structure_jobs_answer_the_four_segments_from_sqlite() {
    let dir = temp_dir("structure");
    let mut adapter = opened_adapter(&dir);

    assert!(adapter.begin_job(AdapterJob::ReadStructure {
        generation: 2,
        table: "orders".into(),
    }));
    let structure = poll_structure(&mut adapter, "orders").expect("the structure reads");
    // The four segments, one job: the columns, the unique index, the
    // foreign key, and the driver's own DDL render.
    let names: Vec<&str> = structure
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    assert_eq!(names, vec!["id", "user_id", "note"]);
    assert!(
        structure
            .indexes
            .iter()
            .any(|index| index.name == "idx_orders_note" && index.unique),
        "the unique index is in the answer: {:?}",
        structure.indexes
    );
    assert_eq!(
        structure.foreign_keys.len(),
        1,
        "{:?}",
        structure.foreign_keys
    );
    let key = &structure.foreign_keys[0];
    assert_eq!(key.columns, vec!["user_id".to_string()]);
    assert_eq!(key.target_table, "users");
    assert!(!structure.ddl.is_empty(), "the DDL segment renders");
}

#[test]
fn a_structure_job_for_an_unknown_table_answers_a_sentence() {
    let dir = temp_dir("structure-missing");
    let mut adapter = opened_adapter(&dir);
    assert!(adapter.begin_job(AdapterJob::ReadStructure {
        generation: 2,
        table: "nope".into(),
    }));
    let error =
        poll_structure(&mut adapter, "nope").expect_err("an unknown table is a failure");
    assert_eq!(
        error,
        "The live catalog does not contain this table. Refresh the catalog and retry."
    );
}

/// Poll the adapter until its bars job answers (E2).
fn poll_bars(adapter: &mut LiveAdapter, id: u64) -> Result<Vec<(String, u32)>, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::WidgetBarsRead {
                id: answered, bars, ..
            } = delivery
            {
                if answered == id {
                    return bars;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the bars job never answered");
}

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

#[test]
fn legacy_widget_bars_refuses_disabled_card_but_reads_enabled_sibling() {
    let scratch = tempfile::tempdir().unwrap();
    let mut adapter = opened_adapter(scratch.path());
    let first = adapter
        .save_dashboard_widget("A enabled", "SELECT 'A' AS label, 1 AS value")
        .unwrap();
    let second = adapter
        .save_dashboard_widget("B disabled", "SELECT 'B' AS label, 2 AS value")
        .unwrap();
    let scope = crate::dashboards::host_scope();
    let board_id = crate::dashboards::DEFAULT_DASHBOARD_ID;
    let mut board =
        dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), board_id)
            .unwrap();
    let b = board
        .widgets
        .iter_mut()
        .find(|w| crate::dashboards::widget_ui_id(&w.id) == second)
        .unwrap();
    assert!(b.enabled);
    b.enabled = false;
    dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), board).unwrap();

    // Both normal read jobs are admitted to the worker; trusted host
    // eligibility, not UI visibility, decides whether the query runs.
    assert!(adapter.begin_job(AdapterJob::WidgetBars {
        generation: 2,
        id: second
    }));
    assert_eq!(
        poll_bars(&mut adapter, second).unwrap_err(),
        "This dashboard report is disabled."
    );
    assert!(adapter.begin_job(AdapterJob::WidgetBars {
        generation: 3,
        id: first
    }));
    assert_eq!(
        poll_bars(&mut adapter, first).unwrap(),
        vec![("A".into(), 1)]
    );
}

#[test]
fn widget_bars_jobs_answer_from_sqlite() {
    let dir = temp_dir("bars");
    let mut adapter = opened_adapter(&dir);
    let id = adapter
        .save_dashboard_widget("Counts", "SELECT 'x' AS label, 42 AS value")
        .expect("the widget saves");
    assert!(adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }));
    let bars = poll_bars(&mut adapter, id).expect("the bars read");
    assert_eq!(
        bars,
        vec![("x".to_string(), 42)],
        "the query's two columns are the chart"
    );

    // E2: the synchronous bars path stays closed — the query is
    // unbounded IO and never the frame loop's to wait for.
    let refused = adapter.widget_bars(id).expect_err("the sync path refuses");
    assert!(
        refused.contains("bars job"),
        "the sentence names the job path: {refused}"
    );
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
fn a_widget_whose_query_has_one_column_answers_a_sentence() {
    let dir = temp_dir("bars-one-column");
    let mut adapter = opened_adapter(&dir);
    let id = adapter
        .save_dashboard_widget("Broken", "SELECT 1")
        .expect("the widget saves");
    assert!(adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }));
    let error = poll_bars(&mut adapter, id).expect_err("a one-column query is not a chart");
    assert!(
        error.contains("two columns"),
        "the sentence names it: {error}"
    );
}

#[test]
fn native_backup_requires_same_sqlite_source_and_writes_only_the_chosen_file() {
    let dir = temp_dir("native-backup-scope");
    let mut adapter = opened_sqlite_adapter(&dir, "input.db", true);
    let input = dir.join("input.db");
    let bytes = std::fs::read(&input).unwrap();
    let output = dir.join("picked.sql");
    let source = adapter
        .native_backup_source()
        .expect("file-backed SQLite is available");
    let stale = datazen_ui_api::NativeBackupSource {
        session_generation: source.session_generation.wrapping_add(1),
        ..source.clone()
    };
    assert!(adapter.start_native_backup(&stale, &output).is_err());
    assert!(adapter
        .start_native_backup(&source, Path::new("relative.sql"))
        .is_err());
    assert!(!output.exists());
    let id = adapter.start_native_backup(&source, &output).unwrap();
    for _ in 0..200 {
        let snapshot = adapter.host_job_progress(id).unwrap();
        if snapshot.status != "running" {
            assert_eq!(snapshot.status, "completed", "{:?}", snapshot.log);
            assert!(std::fs::read_to_string(&output)
                .unwrap()
                .to_lowercase()
                .contains("create table"));
            assert_eq!(std::fs::read(&input).unwrap(), bytes);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the real backup job never completed");
}

/// Open the fixture connection through the adapter (the N3 job path) and
/// return the adapter, ready for read jobs.
fn opened_adapter(dir: &std::path::Path) -> LiveAdapter {
    opened_sqlite_adapter(dir, "live.db", false)
}

pub(super) fn opened_sqlite_adapter(
    dir: &std::path::Path,
    filename: &str,
    read_only: bool,
) -> LiveAdapter {
    let database = dir.join(filename);
    create_sqlite_file(&database);
    let store_path = dir.join("connections.json");
    let mut config = sqlite_config("live", Some(database.to_string_lossy().into_owned()));
    config.read_only = read_only;
    save_connection(&store_path, config);
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("the session opens");
    adapter
}

#[cfg(feature = "native-sql-formatter")]
mod sql_format;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn native_custom_locale_restores_verified_install_without_replacing_builtin() {
    use std::io::Write;
    let profile = tempfile::tempdir().unwrap();
    let input = tempfile::tempdir().unwrap();
    let path = input.path().join("language.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", opts).unwrap();
    zip.write_all(br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#)
        .unwrap();
    zip.start_file("core.json", opts).unwrap();
    zip.write_all(r#"{"common.cancel":"キャンセル"}"#.as_bytes())
        .unwrap();
    zip.finish().unwrap();
    let settings = profile.path().join("settings.json");
    let start = br#"{"ui":{"language":"en","keep":7},"other":{"keep":true}}"#;
    std::fs::write(&settings, start).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    let review = live.review_native_language_pack_install(&path).unwrap();
    std::fs::write(&path, b"replacement after review").unwrap();
    live.confirm_native_language_pack_install(&review.token)
        .unwrap();
    assert!(
        live.native_active_custom_language().is_none(),
        "install did not select"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), start);
    // An independent writer updates the profile after this host loaded it.
    // The explicit locale transaction must preserve that edit, and only
    // publish the active snapshot after an authoritative successful write.
    let displaced =
        br#"{"ui":{"language":"en","keep":7},"other":{"keep":true},"concurrent":17}"#;
    std::fs::write(&settings, displaced).unwrap();
    let temp = settings.with_extension("json.tmp");
    std::fs::create_dir(&temp).unwrap();
    assert!(live.select_native_custom_language(Some("ja")).is_err());
    assert!(live.native_active_custom_language().is_none());
    assert_eq!(std::fs::read(&settings).unwrap(), displaced);
    std::fs::remove_dir(&temp).unwrap();
    for broken in [
        b" ".as_slice(),
        br#"{"ui":false}"#.as_slice(),
        b"[]".as_slice(),
    ] {
        std::fs::write(&settings, broken).unwrap();
        assert!(live.select_native_custom_language(Some("ja")).is_err());
        assert!(live.select_native_custom_language(None).is_err());
        assert!(live.native_active_custom_language().is_none());
        assert_eq!(std::fs::read(&settings).unwrap(), broken);
    }
    std::fs::write(&settings, displaced).unwrap();
    live.select_native_custom_language(None).unwrap();
    assert_eq!(
        std::fs::read(&settings).unwrap(),
        displaced,
        "empty clear does not rewrite"
    );
    live.select_native_custom_language(Some("ja")).unwrap();
    let stored = std::fs::read(&settings).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&stored).unwrap(),
        serde_json::json!({"ui":{"language":"en","keep":7,"nativeCustomLanguage":"ja"},"other":{"keep":true},"concurrent":17})
    );
    assert!(live.select_native_custom_language(Some("en")).is_err());
    assert!(live.select_native_custom_language(Some("JA")).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), stored);
    drop(live);

    let mut restored = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    let active = restored.native_active_custom_language().unwrap();
    assert_eq!(active.code, "ja");
    assert_eq!(
        active.messages.get("common.cancel").map(String::as_str),
        Some("キャンセル")
    );

    // An explicit built-in choice retires the custom preference and its
    // effective cache in the same success path, not on invalid or failed
    // writes. The installed language itself is never removed.
    use datazen_ui_api::{BuiltinLanguage, Setting};
    let choose = Setting::BuiltinLanguage {
        locale: BuiltinLanguage::SimplifiedChinese,
    };
    let pack = profile.path().join("language-packs/ja");
    let pack_snapshot = [pack.join("manifest.json"), pack.join("core.json")]
        .map(|file| std::fs::read(file).unwrap());
    let assert_still_active = |host: &LiveAdapter| {
        assert!(Arc::ptr_eq(
            &host.native_active_custom_language().unwrap(),
            &active
        ));
        assert!(host
            .read_ui_settings()
            .unwrap()
            .contains(&Setting::BuiltinLanguage {
                locale: BuiltinLanguage::English
            },));
    };
    for broken in [b" ".as_slice(), br#"{"ui":false}"#.as_slice()] {
        std::fs::write(&settings, broken).unwrap();
        assert!(restored.write_ui_setting(choose.clone()).is_err());
        assert_eq!(std::fs::read(&settings).unwrap(), broken);
        assert_still_active(&restored);
    }
    let mut latest = serde_json::from_slice::<serde_json::Value>(&stored).unwrap();
    latest["addedAfterAdapterLoaded"] = serde_json::json!(17);
    let latest_bytes = serde_json::to_vec(&latest).unwrap();
    std::fs::write(&settings, &latest_bytes).unwrap();
    let temporary = settings.with_extension("json.tmp");
    std::fs::create_dir(&temporary).unwrap();
    assert!(restored.write_ui_setting(choose.clone()).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), latest_bytes);
    assert_still_active(&restored);
    std::fs::remove_dir(&temporary).unwrap();

    restored.write_ui_setting(choose.clone()).unwrap();
    latest["ui"]["language"] = serde_json::json!("zh-CN");
    latest["ui"]
        .as_object_mut()
        .unwrap()
        .remove("nativeCustomLanguage");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&settings).unwrap())
            .unwrap(),
        latest
    );
    assert!(restored.native_active_custom_language().is_none());
    assert!(restored.read_ui_settings().unwrap().contains(&choose));
    assert_eq!(
        [pack.join("manifest.json"), pack.join("core.json")]
            .map(|file| std::fs::read(file).unwrap()),
        pack_snapshot
    );
    drop(restored);
    let chosen_after_restart = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    assert!(chosen_after_restart
        .native_active_custom_language()
        .is_none());
    assert!(chosen_after_restart
        .read_ui_settings()
        .unwrap()
        .contains(&choose));
    drop(chosen_after_restart);

    // Continue the original missing-pack fallback case with its exact
    // synthetic preimage and without altering the installed pack.
    std::fs::write(&settings, &stored).unwrap();
    std::fs::rename(pack, profile.path().join("held-pack")).unwrap();
    let mut fresh = LiveAdapter::with_data_dir(repo, profile.path());
    assert!(fresh.native_active_custom_language().is_none());
    assert_eq!(
        std::fs::read(&settings).unwrap(),
        stored,
        "fallback does not erase preference"
    );
    assert!(fresh.read_ui_settings().unwrap().contains(
        &datazen_ui_api::Setting::BuiltinLanguage {
            locale: datazen_ui_api::BuiltinLanguage::English,
        }
    ));
    fresh.select_native_custom_language(None).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(settings).unwrap()).unwrap(),
        serde_json::from_slice::<serde_json::Value>(displaced).unwrap()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn native_custom_locale_and_nonactive_removal_share_the_same_checked_catalog() {
    use datazen_ui_api::NativeLanguagePackRemovalError;
    use std::time::Duration;

    let profile = tempfile::tempdir().unwrap();
    let dir = profile.path();
    let settings = dir.join("settings.json");
    let initial = br#"{"ui":{"language":"en","keep":7},"other":true}"#;
    std::fs::write(&settings, initial).unwrap();
    let seed_pack = || {
        let pack = dir.join("language-packs/ja");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(
            pack.join("manifest.json"),
            br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#,
        )
        .unwrap();
        std::fs::write(pack.join("core.json"), br#"{"common.ok":"QA OK"}"#).unwrap();
    };
    seed_pack();
    let open = || {
        let repo =
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        LiveAdapter::with_data_dir(repo, dir)
    };
    let mut selector = open();
    let mut remover = open();
    let reviewed = remover
        .read_native_installed_language_packs()
        .unwrap()
        .remove(0);

    // The actual native removal helper is paused after it has checked
    // that this pack is inactive, but before unlink. The catalog guard
    // must still prevent selection in the independent adapter.
    let (entered, holding) = std::sync::mpsc::channel();
    let (allow_remove, resume) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let reviewed = &reviewed;
        let worker = scope.spawn(move || {
            crate::installed_language_packs::remove(dir, reviewed, || {
                assert_eq!(
                    crate::installed_language_packs::prepare_removal_settings(
                        dir, "ja", false
                    )?,
                    None
                );
                entered.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            })
        });
        holding.recv_timeout(Duration::from_secs(5)).unwrap();
        let result = selector.select_native_custom_language(Some("ja"));
        let before_release = std::fs::read(&settings).unwrap();
        let active_before_release = selector.native_active_custom_language();
        allow_remove.send(()).unwrap();
        worker.join().unwrap().unwrap();
        assert_eq!(result, Err("The language pack catalog is busy.".to_owned()));
        assert_eq!(before_release, initial);
        assert!(active_before_release.is_none());
    });
    assert_eq!(std::fs::read(&settings).unwrap(), initial);
    assert!(open().native_active_custom_language().is_none());
    assert!(remover
        .read_native_installed_language_packs()
        .unwrap()
        .is_empty());

    // Reverse ordering: an independent adapter has an inactive review.
    // Once guarded selection commits, the same row is still installed,
    // but that prior removal decision must fail its active-status check.
    seed_pack();
    let reviewed = remover
        .read_native_installed_language_packs()
        .unwrap()
        .remove(0);
    selector.select_native_custom_language(Some("ja")).unwrap();
    let chosen = std::fs::read(&settings).unwrap();
    assert_eq!(
        remover.remove_native_language_pack(&reviewed, false),
        Err(NativeLanguagePackRemovalError::StaleReview)
    );
    assert_eq!(std::fs::read(&settings).unwrap(), chosen);
    assert_eq!(
        remover.read_native_installed_language_packs().unwrap(),
        vec![reviewed]
    );
    assert_eq!(open().native_active_custom_language().unwrap().code, "ja");
}

#[test]
fn native_keymap_snapshot_and_writers_preserve_unknown_settings_and_survive_restart() {
    let root = tempfile::tempdir().expect("isolated keymap settings");
    let path = root.path().join("settings.json");
    let initial = serde_json::json!({
        "keymapPreset": "navicat",
        "customKeymap": {"saveQuery": "Alt-s", "futureAction": ["keep"]},
        "ui": {"language": "zh-CN"}
    });
    std::fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    let snapshot = live.native_keymap_settings().unwrap();
    assert_eq!(snapshot.preset, KeymapPreset::Navicat);
    assert_eq!(snapshot.binding(KeymapAction::Execute), "Mod-r");
    assert_eq!(snapshot.binding(KeymapAction::SaveQuery), "Alt-s");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        serde_json::to_vec(&initial).unwrap()
    );

    live.write_native_keymap_preset(KeymapPreset::Dbeaver)
        .unwrap();
    live.write_native_keymap_override(KeymapAction::CloseTab, Some("Alt-w"))
        .unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["keymapPreset"], "dbeaver");
    assert_eq!(saved["customKeymap"]["saveQuery"], "Alt-s");
    assert_eq!(saved["customKeymap"]["closeTab"], "Alt-w");
    assert_eq!(saved["customKeymap"]["futureAction"][0], "keep");
    assert_eq!(saved["ui"]["language"], "zh-CN");

    let reopened = LiveAdapter::with_data_dir(repo.clone(), root.path());
    let snapshot = reopened.native_keymap_settings().unwrap();
    assert_eq!(snapshot.preset, KeymapPreset::Dbeaver);
    assert_eq!(snapshot.binding(KeymapAction::ExecuteAll), "Alt-x");
    assert_eq!(snapshot.binding(KeymapAction::CloseTab), "Alt-w");

    let saved_bytes = std::fs::read(&path).unwrap();
    assert!(live
        .write_native_keymap_override(KeymapAction::CloseTab, Some("\n"))
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved_bytes);
    live.write_native_keymap_override(KeymapAction::CloseTab, None)
        .unwrap();
    assert_eq!(
        LiveAdapter::with_data_dir(repo, root.path())
            .native_keymap_settings()
            .unwrap()
            .binding(KeymapAction::CloseTab),
        "Mod-w"
    );
}

#[test]
fn native_execute_shortcut_preserves_other_keys_and_only_publishes_atomic_write() {
    use datazen_ui_api::NativeExecuteShortcut::{ModEnter, ModR};
    let root = tempfile::tempdir().expect("disposable settings");
    let path = root.path().join("settings.json");
    let mut fixture = serde_json::json!({
        "keymapPreset": "custom-unsupported",
        "ui": {"language": "en"},
        "customKeymap": {"execute": "Alt-x", "saveQuery": "Mod-s", "futureBinding": ["keep"]},
    });
    let before = fixture.to_string();
    std::fs::write(&path, &before).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    assert_eq!(live.native_execute_shortcut(), Some(ModEnter));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

    // The explicit save reads the latest document, not the boot snapshot.
    fixture["externalKeep"] = serde_json::json!({"added": true});
    std::fs::write(&path, fixture.to_string()).unwrap();
    live.write_native_execute_shortcut(ModR).unwrap();
    fixture["customKeymap"]["execute"] = serde_json::json!("Mod-r");
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
        fixture
    );
    assert_eq!(live.native_execute_shortcut(), Some(ModR));

    let tmp = root.path().join("settings.json.tmp");
    std::fs::create_dir(&tmp).unwrap();
    assert!(live.write_native_execute_shortcut(ModEnter).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(
        live.native_execute_shortcut(),
        Some(ModR),
        "failed write cannot leak into runtime"
    );
    drop(live);
    let mut fresh = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(fresh.native_execute_shortcut(), Some(ModR));

    let wrong_shape = br#"{"customKeymap":[],"unrelated":"keep"}"#;
    std::fs::write(&path, wrong_shape).unwrap();
    std::fs::remove_dir(&tmp).unwrap();
    assert!(fresh.write_native_execute_shortcut(ModEnter).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), wrong_shape);
    assert_eq!(fresh.native_execute_shortcut(), Some(ModR));

    for malformed in [b"".as_slice(), b" \n\t".as_slice(), b"{broken".as_slice()] {
        std::fs::write(&path, malformed).unwrap();
        assert!(fresh.write_native_execute_shortcut(ModEnter).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), malformed);
        assert_eq!(fresh.native_execute_shortcut(), Some(ModR));
    }
    std::fs::remove_file(&path).unwrap();
    fresh
        .write_native_execute_shortcut(ModEnter)
        .expect("a missing file is a new install");
    assert_eq!(fresh.native_execute_shortcut(), Some(ModEnter));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        serde_json::json!({"customKeymap": {"execute": "Mod-Enter"}})
    );
}

#[test]
fn native_select_limit_preserves_legacy_and_validates_explicit_overrides() {
    let cap = |settings| effective_native_select_limit(&settings).effective_rows;
    for (settings, expected) in [
        (serde_json::json!({}), None),
        (serde_json::json!({"queryResultLimit": 7}), None),
        (
            serde_json::json!({"limitSelectResults":"false","ui":{"queryMaxRows":21}}),
            Some(21),
        ),
        (
            serde_json::json!({"ui":{"queryMaxRows":13},"queryResultLimit":7}),
            Some(13),
        ),
        (
            serde_json::json!({"limitSelectResults":false,"ui":{"queryMaxRows":13},"queryResultLimit":7}),
            None,
        ),
        (
            serde_json::json!({"limitSelectResults":true,"ui":{"queryMaxRows":13},"queryResultLimit":7}),
            Some(13),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"ui":{"queryMaxRows":0},"queryResultLimit":7}),
            Some(7),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":10000}),
            Some(10000),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":10001}),
            Some(5000),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":50000}),
            Some(5000),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":"7"}),
            Some(5000),
        ),
        (serde_json::json!({"limitSelectResults":true}), Some(5000)),
    ] {
        assert_eq!(cap(settings), expected);
    }
}

#[test]
fn native_select_limit_persists_top_level_and_refuses_corrupt_save() {
    let root = tempfile::tempdir().expect("isolated settings");
    let path = root.path().join("settings.json");
    let initial = serde_json::json!({
        "queryResultLimit": 7,
        "ui": {"queryMaxRows": 13, "language": "en"},
        "unrelated": ["keep"],
    });
    std::fs::write(&path, initial.to_string()).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    assert_eq!(
        live.read_native_select_limit().unwrap().effective_rows,
        Some(13)
    );
    live.write_native_select_limit(false).unwrap();
    assert_eq!(
        live.read_native_select_limit().unwrap().effective_rows,
        None
    );
    let mut expected = initial;
    expected["limitSelectResults"] = serde_json::json!(false);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        expected,
    );

    drop(live);
    let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(
        reopened.read_native_select_limit().unwrap().explicit,
        Some(false)
    );
    let corrupt = b"{keep this invalid document";
    std::fs::write(&path, corrupt).unwrap();
    assert!(reopened.write_native_select_limit(true).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    assert_eq!(
        reopened.read_native_select_limit().unwrap().effective_rows,
        None
    );
}

#[test]
fn row_count_modes_persist_and_change_the_real_sqlite_read_job() {
    use datazen_ui_api::types::RowCountMode::{Auto, Estimated, Exact, None as DoNotCount};

    let root = tempfile::tempdir().expect("disposable settings and database");
    let path = root.path().join("settings.json");
    let initial = serde_json::json!({
        "rowCountMode": "future-mode",
        "rowCountEstimateThreshold": 100,
        "defaultTableSort": "primaryKeyAsc",
        "ui": {"language": "en", "tablePageSize": 25},
        "unrelated": ["keep"],
    });
    std::fs::write(&path, initial.to_string()).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut adapter = opened_adapter(root.path());
    assert_eq!(adapter.read_native_row_count_mode().unwrap(), Auto);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let database_before = std::fs::read(root.path().join("live.db")).unwrap();

    let read_job = |generation, page| AdapterJob::ReadTable {
        generation,
        table: "users".into(),
        page,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    };
    adapter.write_native_row_count_mode(DoNotCount).unwrap();
    assert!(adapter.begin_job(read_job(2, 0)));
    // Already enqueued reads retain the mode snapshotted at enqueue.
    adapter.write_native_row_count_mode(Exact).unwrap();
    let rows_only = poll_native_read(&mut adapter).unwrap();
    assert_eq!(rows_only.row_count, NativeTableRowCount::Unknown);
    assert!(
        rows_only.bounded_offset,
        "SQLite's first page can continue by offset"
    );
    assert_eq!(rows_only.page.rows.len(), 25);
    assert_eq!(rows_only.page.rows[0][1], "user-00");
    assert!(adapter.begin_job(read_job(3, 1)));
    let exact = poll_native_read(&mut adapter).unwrap();
    assert_eq!(exact.row_count, NativeTableRowCount::Exact(60));
    assert_eq!(exact.page.rows[0][1], "user-25");

    adapter.write_native_row_count_mode(Estimated).unwrap();
    assert!(adapter.begin_job(read_job(4, 2)));
    let fallback = poll_native_read(&mut adapter).unwrap();
    assert_eq!(
        fallback.row_count,
        NativeTableRowCount::Exact(60),
        "SQLite cannot estimate"
    );
    assert_eq!(fallback.page.rows.len(), 10);
    let mut expected = initial;
    expected["rowCountMode"] = serde_json::json!("estimated");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        expected,
    );
    assert_eq!(
        std::fs::read(root.path().join("live.db")).unwrap(),
        database_before
    );

    drop(adapter);
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(reopened.read_native_row_count_mode().unwrap(), Estimated);
    let corrupt = b"{not valid JSON";
    std::fs::write(&path, corrupt).unwrap();
    assert!(reopened.write_native_row_count_mode(Auto).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    assert_eq!(reopened.read_native_row_count_mode().unwrap(), Estimated);
}

#[test]
fn read_jobs_serve_real_pages_sorts_and_filters_from_sqlite() {
    let dir = temp_dir("read");
    let mut adapter = opened_adapter(&dir);

    // Page 2 of 25: the second half of the 60 fixture rows, in id order
    // (the read's default order).
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 2,
        table: "users".into(),
        page: 1,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the read answers");
    assert_eq!(page.table, "users");
    assert_eq!(page.columns, vec!["id".to_string(), "name".to_string()]);
    assert_eq!(page.rows.len(), 25, "the second page is full");
    assert_eq!(page.rows[0][1], "user-25", "page 2 starts at row 25");
    assert_eq!(page.rows[24][1], "user-49", "page 2 ends at row 49");
    assert_eq!(page.total_rows, 60, "the count is exact");

    // A descending sort is served by SQL: the last page's first row is
    // the highest id.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 3,
        table: "users".into(),
        page: 1,
        page_size: 25,
        sort: Some(ColumnSort {
            column: "id".into(),
            descending: true
        }),
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the sorted read answers");
    assert_eq!(
        page.rows[0][1], "user-34",
        "descending id: page 2 starts at 34"
    );
    assert_eq!(
        page.rows[24][1], "user-10",
        "descending id: page 2 ends at 10"
    );

    // A contains filter is served by SQL too: only the matching rows.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 4,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: Some(ColumnFilter {
            column: "name".into(),
            contains: "user-5".into()
        }),
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the filtered read answers");
    let names: Vec<&str> = page.rows.iter().map(|row| row[1].as_str()).collect();
    assert_eq!(
        names,
        vec![
            "user-50", "user-51", "user-52", "user-53", "user-54", "user-55", "user-56",
            "user-57", "user-58", "user-59"
        ],
        "the fixture's user-5x decade (user-05 does not contain 'user-5'), in id order"
    );
    assert_eq!(page.total_rows, 10, "the count follows the filter");

    // An unknown table is a failure, not an empty page.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 5,
        table: "nope".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let error = poll_read(&mut adapter).expect_err("an unknown table fails");
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");
}

#[test]
fn native_default_table_order_cold_read_refresh_and_manual_sort_use_real_sqlite() {
    let root = tempfile::tempdir().expect("disposable profile");
    let settings = root.path().join("settings.json");
    let saved = br#"{"defaultTableSort":"primaryKeyDesc","unrelated":true}"#;
    std::fs::write(&settings, saved).expect("preseed the existing React-compatible preference");
    let mut adapter = opened_adapter(root.path());
    let read = |adapter: &mut LiveAdapter, generation, page, sort| {
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation,
            table: "users".into(),
            page,
            page_size: 2,
            sort,
            filter: None,
            structured: vec![],
        }));
        poll_read(adapter).expect("real SQLite table read")
    };
    assert_eq!(read(&mut adapter, 2, 0, None).rows[0][1], "user-59");
    assert_eq!(read(&mut adapter, 3, 1, None).rows[0][1], "user-57");
    assert_eq!(read(&mut adapter, 4, 1, None).rows[0][1], "user-57");
    let authored = ColumnSort {
        column: "name".into(),
        descending: false,
    };
    let manual = read(&mut adapter, 5, 0, Some(authored.clone()));
    assert_eq!(manual.rows[0][1], "user-00");
    assert_eq!(manual.sort, Some(authored));
    assert!(
        read(&mut adapter, 6, 0, None).sort.is_none(),
        "an inherited default is not a UI manual-sort arrow"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), saved);

    let default_root = tempfile::tempdir().expect("independent default profile");
    let mut default_adapter = opened_adapter(default_root.path());
    assert_eq!(read(&mut default_adapter, 2, 0, None).rows[0][1], "user-00");
    assert!(!default_root.path().join("settings.json").exists());
}

#[test]
fn native_default_table_order_none_reads_keyless_sqlite_like_the_unordered_local_oracle() {
    let root = tempfile::tempdir().expect("disposable SQLite owned by this test");
    let database = root.path().join("sort-oracle.sqlite");
    std::fs::File::create(&database).expect("create only our fixture");
    let registry = host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("fixture runtime starts");
    let mut config = sqlite_config("local-none", Some(database.to_string_lossy().into_owned()));
    let (natural, ordered, descending) = runtime.block_on(async {
        let driver = registry.get(&"sqlite".into()).await.expect("linked SQLite");
        let seed = driver.connect(&config).await.expect("open fixture to seed");
        driver.execute(&seed, "CREATE TABLE keyless (label TEXT NOT NULL, payload TEXT NOT NULL)")
            .await.expect("real keyless table without indexes");
        driver.execute(
            &seed,
            "INSERT INTO keyless VALUES ('zulu','first'),('alpha','second'),('mike','third'),('bravo','fourth')",
        ).await.expect("deliberately nonalphabetical insertion");
        driver.disconnect(seed).await.expect("flush and close seeding connection");

        config.read_only = true;
        let oracle = driver.connect(&config).await.expect("independent read-only SQLite connection");
        let mut results = Vec::new();
        for sql in [
            "SELECT label, payload FROM keyless LIMIT 2 OFFSET 0",
            "SELECT label, payload FROM keyless LIMIT 2 OFFSET 2",
            "SELECT label, payload FROM keyless ORDER BY label ASC LIMIT 2 OFFSET 0",
            "SELECT label, payload FROM keyless ORDER BY label ASC LIMIT 2 OFFSET 2",
            "SELECT label, payload FROM keyless ORDER BY label DESC LIMIT 2 OFFSET 0",
        ] {
            let result = driver.query(&oracle, sql).await.expect("execute independent local SQL");
            results.push(result.rows.into_iter().map(|row| row.into_iter().map(|value| {
                match value {
                    Some(Cell::String(text)) => text,
                    other => panic!("expected a fixture TEXT cell, got {other:?}"),
                }
            }).collect::<Vec<_>>()).collect::<Vec<_>>());
        }
        driver.disconnect(oracle).await.expect("close independent SQLite connection");
        let [natural_first, natural_second, ordered_first, ordered_second, descending] =
            <[_; 5]>::try_from(results).expect("five direct SQL results");
        ([natural_first, natural_second], [ordered_first, ordered_second], descending)
    });
    // This is a constraint of the controlled SQLite fixture and plan,
    // not a product promise that unordered rows follow insertion order.
    assert_ne!(
        natural[0], ordered[0],
        "this fixture distinguishes unordered from fallback ASC"
    );
    let original_db = std::fs::read(&database).expect("freeze unchanged fixture bytes");

    let read_profile = |name: &str, value: Option<&[u8]>| {
        let dir = root.path().join(name);
        std::fs::create_dir(&dir).expect("separate disposable profile");
        let settings = dir.join("settings.json");
        if let Some(bytes) = value {
            std::fs::write(&settings, bytes)
                .expect("isolated persisted setting for this worker");
        }
        let connections = dir.join("connections.json");
        save_connection(&connections, config.clone());
        let mut host = LiveAdapter::with_data_dir(
            Arc::new(
                FileConnectionRepository::open(&connections).expect("read fixture profiles"),
            ),
            &dir,
        );
        assert!(host.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: config.id.clone()
        }));
        poll_open(&mut host).expect("worker opens real SQLite");
        (host, settings)
    };
    let read = |host: &mut LiveAdapter, generation, page, sort: Option<ColumnSort>| {
        assert!(host.begin_job(AdapterJob::ReadTable {
            generation,
            table: "keyless".into(),
            page,
            page_size: 2,
            sort: sort.clone(),
            filter: None,
            structured: vec![],
        }));
        let actual = poll_read(host).expect("actual native ReadTable job");
        assert_eq!(actual.page, page);
        assert_eq!(actual.page_size, 2);
        assert_eq!(actual.total_rows, 4);
        assert!(actual.primary_key.is_empty());
        assert!(actual.read_only.is_some());
        assert_eq!(actual.sort, sort);
        actual.rows
    };

    let (mut legacy, absent_settings) = read_profile("stock", None);
    assert_eq!(read(&mut legacy, 2, 0, None), ordered[0]);
    assert_eq!(read(&mut legacy, 3, 1, None), ordered[1]);
    assert!(!absent_settings.exists());
    drop(legacy);

    let saved = br#"{"defaultTableSort":"none","unrelated":true}"#;
    let (mut none, saved_settings) = read_profile("none", Some(saved));
    assert_eq!(read(&mut none, 2, 0, None), natural[0]);
    assert_eq!(read(&mut none, 3, 1, None), natural[1]);
    assert_eq!(
        read(&mut none, 4, 1, None),
        natural[1],
        "repeat the same native page"
    );
    let manual = ColumnSort {
        column: "label".into(),
        descending: true,
    };
    assert_eq!(
        read(&mut none, 5, 0, Some(manual)),
        descending,
        "manual sort wins"
    );
    assert_eq!(
        read(&mut none, 6, 0, None),
        natural[0],
        "clear the manual sort"
    );
    drop(none);
    assert_eq!(std::fs::read(&saved_settings).unwrap(), saved);
    assert_eq!(
        std::fs::read(&database).unwrap(),
        original_db,
        "this journey is read-only"
    );
}

#[test]
fn native_default_table_sort_persists_typed_and_refuses_a_corrupt_document() {
    use datazen_ui_api::DefaultTableSort::{None as Unordered, PrimaryKeyAsc, PrimaryKeyDesc};
    let root = tempfile::tempdir().expect("disposable settings root");
    let path = root.path().join("settings.json");
    let current = br#"{"defaultTableSort":"future","ui":{"language":"en"},"other":[1,2]}"#;
    std::fs::write(&path, current).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    assert_eq!(
        live.read_native_default_table_sort().unwrap(),
        PrimaryKeyAsc
    );
    assert_eq!(std::fs::read(&path).unwrap(), current);
    for order in [PrimaryKeyDesc, Unordered, PrimaryKeyAsc] {
        live.write_native_default_table_sort(order)
            .expect("actual persisted change");
        assert_eq!(live.read_native_default_table_sort().unwrap(), order);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                .unwrap(),
            serde_json::json!({"defaultTableSort":order.as_str(),"ui":{"language":"en"},"other":[1,2]})
        );
    }
    drop(live);
    let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(
        reopened.read_native_default_table_sort().unwrap(),
        PrimaryKeyAsc
    );
    let corrupt = b"{replace nothing";
    std::fs::write(&path, corrupt).unwrap();
    assert!(reopened.write_native_default_table_sort(Unordered).is_err());
    assert_eq!(
        reopened.read_native_default_table_sort().unwrap(),
        PrimaryKeyAsc
    );
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
}

#[test]
fn native_default_table_order_recognizes_only_exact_flat_persisted_values() {
    use NativeTableDefaultOrder as Order;
    for (document, expected) in [
        (serde_json::json!({}), Order::Driver),
        (
            serde_json::json!({"defaultTableSort": "primaryKeyAsc"}),
            Order::Driver,
        ),
        (
            serde_json::json!({"defaultTableSort": "primaryKeyDesc"}),
            Order::SinglePrimaryKeyDescending,
        ),
        (
            serde_json::json!({"defaultTableSort": "none"}),
            Order::Unordered,
        ),
        (
            serde_json::json!({"defaultTableSort": "inherit"}),
            Order::Driver,
        ),
        (
            serde_json::json!({"defaultTableSort": "None"}),
            Order::Driver,
        ),
        (serde_json::json!({"defaultTableSort": 1}), Order::Driver),
        (
            serde_json::json!({"ui": {"defaultTableSort": "none"}}),
            Order::Driver,
        ),
    ] {
        assert_eq!(native_table_default_order(&document), expected);
    }
}

#[test]
fn a_read_without_a_session_answers_a_sentence() {
    let dir = temp_dir("read-closed");
    let store_path = dir.join("connections.json");
    let mut adapter = LiveAdapter::new(Arc::new(
        FileConnectionRepository::open(&store_path).unwrap(),
    ));
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 1,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let error = poll_read(&mut adapter).expect_err("no session, no read");
    assert!(
        error.contains("session"),
        "the sentence names the state: {error}"
    );
}

/// Poll the adapter until its commit job answers.
fn poll_commit(adapter: &mut LiveAdapter) -> Result<u32, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::CommitCount { count, .. } = delivery {
                return count;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the commit job never answered");
}

#[test]
fn commit_jobs_write_through_the_use_case_and_read_back() {
    let dir = temp_dir("commit");
    let mut adapter = opened_adapter(&dir);

    // The page the grid would have loaded: the driver's primary key rides
    // along (N6).
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 2,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the read answers");
    assert_eq!(
        page.primary_key,
        vec!["id".to_string()],
        "the driver's PK rides the page"
    );

    // One edited row, as the grid's commit batch would build it: the PK
    // value the page showed, the original the page loaded, the new value.
    let batch = datazen_ui_api::CellEditBatch {
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: vec![("id".into(), page.rows[0][0].clone())],
            changes: vec![(
                "name".into(),
                Some(page.rows[0][1].clone()),
                Some("renamed".into()),
            )],
        }],
    };
    assert!(adapter.begin_job(AdapterJob::CommitCells {
        generation: 3,
        batch
    }));
    let landed = poll_commit(&mut adapter).expect("the commit lands");
    assert_eq!(landed, 1, "one row landed");

    // The next read shows the stored value: a real UPDATE went through.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 4,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the read-back answers");
    assert_eq!(page.rows[0][1], "renamed", "the committed value reads back");
    assert_eq!(page.rows[1][1], "user-01", "the other rows are untouched");

    // A change to a column the table does not have is a failure sentence,
    // not a silent no-op.
    let bad = datazen_ui_api::CellEditBatch {
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 1,
            identity: vec![("id".into(), "1".into())],
            changes: vec![(
                "no_such_column".into(),
                Some(String::new()),
                Some("x".into()),
            )],
        }],
    };
    assert!(adapter.begin_job(AdapterJob::CommitCells {
        generation: 5,
        batch: bad
    }));
    let error = poll_commit(&mut adapter).expect_err("an unknown column fails");
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");
}

#[test]
fn reviewed_edit_cannot_follow_a_reopened_same_id_sqlite_pool() {
    let dir = temp_dir("review-owner-reopened");
    let mut adapter = opened_adapter(&dir);
    let batch = datazen_ui_api::CellEditBatch {
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: vec![("id".into(), "0".into())],
            changes: vec![(
                "name".into(),
                Some("user-00".into()),
                Some("reviewed-name".into()),
            )],
        }],
    };
    let preview = |adapter: &mut LiveAdapter, nonce| {
        assert!(adapter.begin_job(AdapterJob::PreviewCells {
            nonce,
            batch: batch.clone()
        }));
        for _ in 0..300 {
            for answer in adapter.poll_jobs() {
                if let AdapterDelivery::CellPreviewRead {
                    nonce: answered,
                    result,
                } = answer
                {
                    assert_eq!(answered, nonce);
                    return result.unwrap().review;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("review preview did not deliver");
    };
    let previous = preview(&mut adapter, 20);
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("the same profile opens a different driver pool");
    let current = preview(&mut adapter, 21);
    // Same plan digest and profile revision, but different ownership.
    assert_eq!(current.config_revision, previous.config_revision);
    assert_eq!(
        current.fingerprint.rsplit(':').next(),
        previous.fingerprint.rsplit(':').next()
    );
    assert_ne!(current.fingerprint, previous.fingerprint);
    assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
        generation: 22,
        batch: batch.clone(),
        review: previous,
    }));
    assert_eq!(
        poll_commit(&mut adapter).unwrap_err(),
        "The reviewed connection changed. Preview the changes again."
    );
    assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
        generation: 23,
        batch,
        review: current
    }));
    assert_eq!(poll_commit(&mut adapter).unwrap(), 1);
}

#[test]
fn edit_fifo_refuses_superseded_pool_before_preview_or_either_commit_route() {
    let dir = temp_dir("edit-admission-stale-pool");
    let mut adapter = opened_adapter(&dir);
    let batch = datazen_ui_api::CellEditBatch {
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: vec![("id".into(), "0".into())],
            changes: vec![(
                "name".into(),
                Some("user-00".into()),
                Some("must-not-commit".into()),
            )],
        }],
    };
    let stale = || {
        let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
        owner.pool_id.push_str("-superseded");
        QueuedSqlAdmission::ExactSql(Some(owner))
    };
    for job in [
        HostJob::PreviewCells {
            nonce: 20,
            session: stale(),
            batch: batch.clone(),
        },
        HostJob::CommitCells {
            generation: 21,
            session: stale(),
            batch: batch.clone(),
            review: None,
        },
        HostJob::CommitCells {
            generation: 22,
            session: stale(),
            batch: batch.clone(),
            review: Some(datazen_ui_api::CellEditReview {
                fingerprint: "not-the-issue".into(),
                config_revision: 0,
            }),
        },
    ] {
        adapter.jobs.lock().unwrap().send(job).unwrap();
    }
    let mut replies = [false; 3];
    for _ in 0..300 {
        for answer in adapter.poll_jobs() {
            let (i, error) = match answer {
                AdapterDelivery::CellPreviewRead { nonce: 20, result } => (0, result.err()),
                AdapterDelivery::CommitCount {
                    generation: 21,
                    count,
                } => (1, count.err()),
                AdapterDelivery::CommitCount {
                    generation: 22,
                    count,
                } => (2, count.err()),
                _ => continue,
            };
            assert!(error.unwrap().starts_with("The SQL connection changed"));
            replies[i] = true;
        }
        if replies.iter().all(|received| *received) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(replies, [true; 3]);
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 23,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    assert_eq!(poll_read(&mut adapter).unwrap().rows[0][1], "user-00");
}

#[test]
fn a_commit_without_identity_is_refused() {
    let dir = temp_dir("commit-no-identity");
    let mut adapter = opened_adapter(&dir);
    // The PK column missing from the identity: the use case's own gate
    // refuses it (grid.cell.noRowIdentity), not a host re-implementation.
    let batch = datazen_ui_api::CellEditBatch {
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: Vec::new(),
            changes: vec![("name".into(), Some("user-00".into()), Some("x".into()))],
        }],
    };
    assert!(adapter.begin_job(AdapterJob::CommitCells {
        generation: 2,
        batch
    }));
    let error = poll_commit(&mut adapter).expect_err("a keyless change cannot commit");
    assert!(
        error.contains("noRowIdentity") || error.contains("primary key"),
        "the refusal names the missing identity: {error}"
    );
}

/// Poll the adapter until its query job answers.
fn poll_query(adapter: &mut LiveAdapter) -> Result<TablePage, String> {
    poll_native_query(adapter).map(|result| result.page)
}

fn poll_native_query(adapter: &mut LiveAdapter) -> Result<NativeQueryPage, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::QueryPage { page, .. } = delivery {
                return page;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the query job never answered");
}

#[test]
fn scoped_query_worker_drops_retired_or_cancelled_owner_before_dispatch() {
    let root = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(root.path(), "readonly.sqlite", true);
    // Stock SQLite does not advertise the PostgreSQL database picker.
    // This exercise uses the genuine SQLite worker and a test-owned
    // database choice so it proves dispatch/ownership, not stock UI.
    assert!(adapter.native_query_database_context().is_none());
    let target = adapter.native_from_catalog_target().unwrap();
    let db = root.path().join("readonly.sqlite");
    let db_before = std::fs::read(&db).unwrap();
    let history = root.path().join("query-history.json");
    let before = std::fs::read(&history).ok();
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 7,
        id: target.connection_id.clone(),
    }));
    poll_open(&mut adapter).unwrap(); // Same profile and database, newer owner.
    assert!(adapter.native_query_database_context().is_none());
    assert!(!adapter.begin_native_query_at(6, "SELECT 1".into(), target.clone(), false));
    {
        let mut session = adapter.session.lock().unwrap();
        assert_eq!(session.generation, 7);
        assert!(session.read_only);
        assert_eq!(
            session.connection.as_deref(),
            Some(target.connection_id.as_str())
        );
        assert_eq!(session.database.as_deref(), Some(target.database.as_str()));
        session.query_databases = Some(datazen_ui_api::QueryDatabaseContext {
            current: target.clone(),
            choices: vec![target.database.clone()],
        });
    }
    for (session_generation, cancelled, expected) in [
        (1, false, "The selected query session is no longer current."),
        (7, true, "The query was cancelled before execution."),
    ] {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(cancelled));
        adapter
            .jobs
            .lock()
            .unwrap()
            .send(HostJob::RunQuery {
                generation: 8,
                session: QueuedSqlAdmission::capture(&adapter.session),
                sql: "SELECT 17 AS scoped_value".into(),
                history_sql: None,
                stop,
                script: false,
                scope: Some(ScopedQuery {
                    target: target.clone(),
                    session_generation,
                    editor_tab: None,
                    attachment: None,
                }),
                configured_limit: None,
            })
            .unwrap();
        assert_eq!(poll_query(&mut adapter).unwrap_err(), expected);
        assert_eq!(std::fs::read(&history).ok(), before);
    }
    assert!(adapter.begin_native_query_at(
        9,
        "SELECT 23 AS scoped_value".into(),
        target,
        false
    ));
    assert_eq!(
        poll_query(&mut adapter).unwrap().rows,
        vec![vec!["23".to_owned()]]
    );
    assert_eq!(std::fs::read(&db).unwrap(), db_before);
}

#[test]
fn ordinary_and_script_query_fifo_reject_stale_pool_but_accept_current_dispatch() {
    let dir = temp_dir("query-admission-stale-pool");
    let mut adapter = opened_adapter(&dir);
    for (generation, script) in [(20, false), (21, true)] {
        let mut expected =
            QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
        expected.pool_id.push_str("-superseded");
        adapter
            .jobs
            .lock()
            .unwrap()
            .send(HostJob::RunQuery {
                generation,
                session: QueuedSqlAdmission::ExactSql(Some(expected)),
                sql: "SELECT 17 AS wrong_session".into(),
                history_sql: None,
                stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                script,
                scope: None,
                configured_limit: None,
            })
            .unwrap();
    }
    let mut replies = [false; 2];
    for _ in 0..300 {
        for answer in adapter.poll_jobs() {
            let (i, error) = match answer {
                AdapterDelivery::QueryPage {
                    generation: 20,
                    page,
                    artifact: None,
                    ..
                } => (0, page.err()),
                AdapterDelivery::QueryScriptPages {
                    generation: 21,
                    pages,
                } => (1, pages.err()),
                _ => continue,
            };
            assert_eq!(
                error.as_deref(),
                Some("The selected query session is no longer current.")
            );
            replies[i] = true;
        }
        if replies.iter().all(|received| *received) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(replies, [true; 2]);
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 22,
        sql: "SELECT 23 AS current_session".into()
    }));
    assert_eq!(
        poll_query(&mut adapter).unwrap().rows,
        vec![vec!["23".to_owned()]]
    );
}

#[test]
fn query_job_keeps_sqlite_driver_type_names_even_for_identical_display_text() {
    let dir = temp_dir("query-column-type-receipt");
    let mut adapter = opened_adapter(&dir);
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 2,
        sql: "UPDATE users SET name = '0' WHERE id = 0".into(),
    }));
    poll_native_query(&mut adapter).expect("fixture update finishes");
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 3,
        sql: "SELECT id AS value, name AS value FROM users WHERE id = 0".into(),
    }));
    let result = poll_native_query(&mut adapter).expect("real SQLite job returns");
    assert_eq!(result.page.columns, ["value", "value"]);
    assert_eq!(result.page.rows.len(), 1);
    assert_eq!(result.page.rows[0], ["0", "0"]);
    assert_eq!(result.column_types.len(), 2);
    assert!(result.column_types[0].eq_ignore_ascii_case("integer"));
    assert!(result.column_types[1].eq_ignore_ascii_case("text"));
}

#[test]
fn query_jobs_run_real_sql_and_answer_real_rows() {
    let dir = temp_dir("query");
    let mut adapter = opened_adapter(&dir);

    // A real SELECT through the runtime: the columns and the rows are the
    // driver's answer.
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 2,
        sql: "SELECT id, name FROM users WHERE id < 3 ORDER BY id".into(),
    }));
    let page = poll_query(&mut adapter).expect("the query answers");
    assert_eq!(page.columns, vec!["id".to_string(), "name".to_string()]);
    assert_eq!(page.rows.len(), 3, "three rows match the WHERE");
    assert_eq!(page.rows[0], vec!["0".to_string(), "user-00".to_string()]);
    assert_eq!(page.rows[2], vec!["2".to_string(), "user-02".to_string()]);
    assert_eq!(page.total_rows, 3);
    assert!(page.read_only.is_some(), "the result page is read-only");

    // A write statement works through the same path: the rows affected
    // come back as the driver's report (the page is empty, the write
    // happened - the next query sees it).
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 3,
        sql: "UPDATE users SET name = 'touched' WHERE id = 1".into(),
    }));
    let page = poll_query(&mut adapter).expect("the write answers");
    assert!(page.rows.is_empty(), "an UPDATE answers no rows");

    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 4,
        sql: "SELECT name FROM users WHERE id = 1".into(),
    }));
    let page = poll_query(&mut adapter).expect("the read-back answers");
    assert_eq!(page.rows[0][0], "touched", "the write really landed");

    // A broken statement is a failure sentence, not an empty page.
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 5,
        sql: "SELECT no_such_column FROM users".into(),
    }));
    let error = poll_query(&mut adapter).expect_err("a broken statement fails");
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");
}

#[test]
fn a_query_without_a_session_answers_a_sentence() {
    let dir = temp_dir("query-closed");
    let store_path = dir.join("connections.json");
    let mut adapter = LiveAdapter::new(Arc::new(
        FileConnectionRepository::open(&store_path).unwrap(),
    ));
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 1,
        sql: "SELECT 1".into(),
    }));
    let error = poll_query(&mut adapter).expect_err("no session, no query");
    assert!(
        error.contains("session"),
        "the sentence names the state: {error}"
    );
}

#[test]
fn editor_font_size_round_trips_the_app_preference_and_rejects_invalid_ranges() {
    use datazen_ui_api::Setting;

    let dir = temp_dir("editor-font-size");
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{"editorFontSize":17,"otherField":true}"#).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let mut adapter = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert_eq!(
        adapter.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 17 }]
    );

    for points in [10, 24, 20] {
        adapter
            .write_ui_setting(Setting::EditorFontSize { points })
            .unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    for points in [0, 9, 25, u32::MAX] {
        assert!(adapter
            .write_ui_setting(Setting::EditorFontSize { points })
            .is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let document: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(document["editorFontSize"], serde_json::json!(20));
    assert_eq!(document["otherField"], serde_json::json!(true));
    assert!(
        document.get("ui").is_none(),
        "no shadow copy of the React preference"
    );
    drop(adapter);
    let reopened = LiveAdapter::with_data_dir(repository, &dir);
    assert_eq!(
        reopened.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 20 }]
    );
}

#[test]
fn editor_font_family_uses_the_same_app_field_and_preserves_unknown_until_chosen() {
    use datazen_ui_api::{EditorFontFamily, Setting};

    let dir = temp_dir("editor-font-family");
    let path = dir.join("settings.json");
    let old =
        br#"{"editorFontFamily":"Example Custom, monospace","editorFontSize":17,"keep":true}"#;
    std::fs::write(&path, old).unwrap();
    let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
    assert_eq!(
        app.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 17 }]
    );
    assert_eq!(std::fs::read(&path).unwrap(), old);

    for family in [EditorFontFamily::System, EditorFontFamily::Bundled] {
        let preference = Setting::EditorFontFamily { family };
        app.write_ui_setting(preference.clone()).unwrap();
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            doc,
            serde_json::json!({
                "editorFontFamily": family.css_family(), "editorFontSize": 17, "keep": true,
            })
        );
        drop(app);
        app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert!(app.read_ui_settings().unwrap().contains(&preference));
    }
}

#[test]
fn editor_soft_wrap_pref_defaults_on_and_persists_off_after_strict_peer_safe_write() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let repo = Arc::new(
        FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
    );
    {
        let live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
        assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
        assert!(!path.exists(), "a fresh read must not seed settings");
    }

    let old = br#"{"editorSoftWrap":"invalid","ui":{"language":"en","tablePageSize":50}}"#;
    std::fs::write(&path, old).unwrap();
    let mut live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
    assert_eq!(std::fs::read(&path).unwrap(), old);

    let peer = br#"{"editorSoftWrap":"invalid","ui":{"language":"en","tablePageSize":100},"peer":{"keep":7}}"#;
    std::fs::write(&path, peer).unwrap();
    let temp = path.with_extension("json.tmp");
    std::fs::create_dir(&temp).unwrap();
    assert!(live.write_native_editor_soft_wrap(false).is_err());
    assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
    assert_eq!(std::fs::read(&path).unwrap(), peer);
    std::fs::remove_dir(&temp).unwrap();

    live.write_native_editor_soft_wrap(false).unwrap();
    assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(false));
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
        serde_json::json!({"editorSoftWrap":false,"ui":{"language":"en","tablePageSize":100},"peer":{"keep":7}})
    );
    drop(live);
    let restarted = LiveAdapter::with_data_dir(repo, profile.path());
    assert_eq!(
        restarted.read_native_editor_soft_wrap().unwrap(),
        Some(false)
    );
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn editor_completion_quote_policy_round_trips_without_rewriting_legacy_values() {
    use datazen_ui_api::{NativeEditorCompletionQuotePolicy as Policy, Setting};

    let dir = temp_dir("editor-completion-quote-policy");
    let path = dir.join("settings.json");
    let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    for old in [
        br#"{"editorFontSize":17,"keep":true}"#.as_slice(),
        br#"{"editorCompletionQuotePolicy":"future-unknown","editorFontSize":17,"keep":true}"#
            .as_slice(),
    ] {
        std::fs::write(&path, old).unwrap();
        let app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert_eq!(
            app.read_ui_settings().unwrap(),
            vec![Setting::EditorFontSize { points: 17 }]
        );
        assert_eq!(std::fs::read(&path).unwrap(), old);
    }
    assert_eq!(Policy::default(), Policy::Unquoted);
    assert_eq!(Policy::from_wire("ALWAYS"), None);
    let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
    for (policy, wire) in [
        (Policy::Always, "always"),
        (Policy::Both, "both"),
        (Policy::Unquoted, "unquoted"),
    ] {
        let preference = Setting::EditorCompletionQuotePolicy { policy };
        app.write_ui_setting(preference.clone()).unwrap();
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            doc,
            serde_json::json!({
                "editorCompletionQuotePolicy": wire, "editorFontSize": 17, "keep": true,
            })
        );
        drop(app);
        app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert!(app.read_ui_settings().unwrap().contains(&preference));
    }
}

#[test]
fn editor_completion_table_prefix_round_trips_and_keeps_unknown_values_untouched() {
    use datazen_ui_api::Setting;

    let dir = temp_dir("editor-completion-table-prefix");
    let path = dir.join("settings.json");
    let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let old = br#"{"editorCompletionIncludeTablePrefix":"future","ui":{"language":"en"},"keep":true}"#;
    std::fs::write(&path, old).unwrap();
    let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
    assert_eq!(
        app.read_ui_settings().unwrap(),
        vec![Setting::BuiltinLanguage {
            locale: datazen_ui_api::BuiltinLanguage::English,
        }]
    );
    assert_eq!(std::fs::read(&path).unwrap(), old);

    for enabled in [false, true] {
        let preference = Setting::EditorCompletionIncludeTablePrefix { enabled };
        app.write_ui_setting(preference.clone()).unwrap();
        let document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(document["editorCompletionIncludeTablePrefix"], enabled);
        assert_eq!(document["keep"], true);
        drop(app);
        app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert!(app.read_ui_settings().unwrap().contains(&preference));
    }
}

#[test]
fn sql_syntax_theme_uses_the_flat_compatible_slot_and_recovers_from_unknown() {
    use datazen_ui_api::{Setting, SqlSyntaxTheme};

    let dir = temp_dir("editor-syntax-theme");
    let path = dir.join("settings.json");
    let old = br#"{"sqlSyntaxTheme":"future-unknown","editorFontSize":17,"keep":true}"#;
    std::fs::write(&path, old).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let mut app = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert_eq!(
        app.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 17 }]
    );
    assert_eq!(std::fs::read(&path).unwrap(), old);

    let theme = SqlSyntaxTheme::from_id("dracula").unwrap();
    app.write_ui_setting(Setting::SqlSyntaxTheme { theme })
        .unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "sqlSyntaxTheme": "dracula", "editorFontSize": 17, "keep": true,
        })
    );
    drop(app);

    let mut app = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert!(app
        .read_ui_settings()
        .unwrap()
        .contains(&Setting::SqlSyntaxTheme { theme }));
    app.write_ui_setting(Setting::SqlSyntaxTheme {
        theme: SqlSyntaxTheme::DEFAULT,
    })
    .unwrap();
    drop(app);
    let app = LiveAdapter::with_data_dir(repository, &dir);
    assert!(app
        .read_ui_settings()
        .unwrap()
        .contains(&Setting::SqlSyntaxTheme {
            theme: SqlSyntaxTheme::DEFAULT,
        }));
}

#[test]
fn workflow_sidebar_drag_commits_to_file_and_remounts_at_the_saved_width() {
    fn mount_workflow(dir: &std::path::Path) -> rune::Runtime<datazen_ui::AppState> {
        let mut rt = datazen_ui::test_support::runtime();
        let repo = FileConnectionRepository::open(&dir.join("connections.json"))
            .expect("isolated connection repository");
        rt.state.desktop = Box::new(LiveAdapter::with_data_dir(Arc::new(repo), dir));
        rt.frame(0.0);
        let (x, y) = rt.find("rail-workflows").expect("live Workflow rail route");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0);
        rt
    }

    let dir = tempfile::tempdir().expect("isolated native data folder");
    let settings = dir.path().join("settings.json");
    let initial_layout = serde_json::json!({
        "sidebar-rail-width": 112,
        "navigator-width": 334,
    });
    std::fs::write(
        &settings,
        serde_json::json!({ "ui": { "layout": initial_layout.clone() } }).to_string(),
    )
    .expect("seed unrelated layout settings");
    let read_layout = || {
        let raw = std::fs::read_to_string(&settings).expect("real settings file");
        let doc: serde_json::Value = serde_json::from_str(&raw).expect("valid settings JSON");
        doc["ui"]["layout"].clone()
    };
    let width = |rt: &rune::Runtime<datazen_ui::AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("workflow-sidebar"))
            .expect("real workflow pane")
            .rect[2]
    };

    let mut app = mount_workflow(dir.path());
    assert_eq!(width(&app), 256.0);
    let (x, y) = app
        .find("splitter:workflow.sidebar")
        .expect("unchanged drag handle");
    app.pointer_down(x, y);
    app.frame(1.0 / 60.0);
    app.pointer_move(x + 100.0, y);
    app.frame(1.0 / 60.0);
    assert_eq!(width(&app), 356.0, "actual rendered drag preview");
    assert_eq!(
        read_layout(),
        initial_layout,
        "drag preview is not a durable write"
    );

    app.pointer_up(x + 100.0, y);
    app.frame(1.0 / 60.0);
    app.settle_all();
    app.frame(1.0 / 60.0);
    assert_eq!(width(&app), 356.0, "no snap-back on release");
    assert_eq!(
        app.state.splitter_preview, None,
        "no preview is propping up the width"
    );
    assert_eq!(
        read_layout(),
        serde_json::json!({
            "sidebar-rail-width": 112,
            "navigator-width": 334,
            "workflow-sidebar-width": 356,
        }),
        "native disk write changes only the Workflow width",
    );

    drop(app);
    // Rebuild both host and UI; neither shares the old settings cache,
    // pane layout, drag state, or any AppState from the first mount.
    let reopened = mount_workflow(dir.path());
    assert_eq!(reopened.state.splitter_preview, None);
    assert_eq!(
        width(&reopened),
        356.0,
        "new mount reads the committed disk value"
    );
    assert_eq!(reopened.state.sidebar_rail_width(), 112);
    assert_eq!(reopened.state.navigator_width(), 334);
}

#[test]
fn ui_settings_persist_through_the_file_and_survive_a_reopen() {
    let dir = temp_dir("settings");
    let store_path = dir.join("connections.json");
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());

    // A fresh adapter: no ui settings yet (the memory port's defaults
    // answer the UI), a write lands in the file, a read answers it.
    let mut adapter = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert!(
        adapter.read_ui_settings().is_err(),
        "a fresh install has no ui settings"
    );
    assert_eq!(
        adapter.native_context_directory().unwrap(),
        dir.join("contexts").to_string_lossy()
    );
    let context_dir = datazen_ui_api::Setting::ContextDir {
        path: "/tmp/datazen-context-fixture".into(),
    };
    adapter.write_ui_setting(context_dir.clone()).unwrap();
    assert_eq!(
        adapter.native_context_directory().unwrap(),
        "/tmp/datazen-context-fixture"
    );
    adapter
        .write_ui_setting(datazen_ui_api::Setting::TablePageSize { rows: 50 })
        .unwrap();
    adapter
        .write_ui_setting(datazen_ui_api::Setting::Theme { dark: false })
        .unwrap();
    let settings = adapter.read_ui_settings().unwrap();
    assert!(settings.contains(&context_dir));
    assert!(settings.contains(&datazen_ui_api::Setting::TablePageSize { rows: 50 }));
    assert!(settings.contains(&datazen_ui_api::Setting::Theme { dark: false }));
    assert!(
        dir.join("settings.json").exists(),
        "the settings file exists"
    );

    // A fresh adapter over the same data dir sees them: persistence.
    let mut reopened = LiveAdapter::with_data_dir(repository.clone(), &dir);
    let settings = reopened.read_ui_settings().unwrap();
    assert!(settings.contains(&context_dir));
    assert!(settings.contains(&datazen_ui_api::Setting::TablePageSize { rows: 50 }));

    // The validation rules are the product's, not the store's: an
    // out-of-range page size is refused and nothing is written.
    let before = dir.join("settings.json");
    let before = std::fs::read_to_string(&before).unwrap();
    let error = reopened
        .write_ui_setting(datazen_ui_api::Setting::TablePageSize { rows: 999 })
        .unwrap_err();
    assert!(
        error.contains("1..=500"),
        "the refusal names the rule: {error}"
    );
    let after = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
    assert_eq!(before, after, "a refused write changes nothing on disk");

    // Layout sizes (L1) land in the ui object's layout sub-object and
    // survive a reopen; a second write to the same region replaces in
    // place, another region coexists.
    let size = |key: &str, points: u32| datazen_ui_api::Setting::Layout {
        key: key.into(),
        value: points,
    };
    reopened
        .write_ui_setting(size("navigator-width", 280))
        .unwrap();
    reopened
        .write_ui_setting(size("navigator-width", 312))
        .unwrap();
    reopened
        .write_ui_setting(size("editor-height", 320))
        .unwrap();
    let settings = reopened.read_ui_settings().unwrap();
    assert!(settings.contains(&size("navigator-width", 312)));
    assert!(settings.contains(&size("editor-height", 320)));
    let mut fresh = LiveAdapter::with_data_dir(repository, &dir);
    assert!(
        fresh
            .read_ui_settings()
            .unwrap()
            .contains(&size("navigator-width", 312)),
        "the layout size survives a reopen"
    );

    // The shared validation refuses a bad layout key and a bad size, and
    // the file stays as it was.
    let before = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
    let error = fresh.write_ui_setting(size("Navigator", 280)).unwrap_err();
    assert!(
        error.contains("layout key"),
        "the refusal names the rule: {error}"
    );
    let error = fresh
        .write_ui_setting(size("navigator-width", 0))
        .unwrap_err();
    assert!(
        error.contains("1..=10000"),
        "the refusal names the rule: {error}"
    );
    let after = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
    assert_eq!(
        before, after,
        "a refused layout write changes nothing on disk"
    );
}

#[test]
fn executed_statements_land_in_the_history_file() {
    let dir = temp_dir("history");
    let mut adapter = opened_adapter(&dir);

    // One successful query and one failed one — both belong in history.
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 2,
        sql: "SELECT id FROM users WHERE id = 0".into(),
    }));
    poll_query(&mut adapter).expect("the good query answers");
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 3,
        sql: "SELECT no_such_column FROM users".into(),
    }));
    poll_query(&mut adapter).expect_err("the broken statement fails");

    // The history file holds both, with their verdicts and timing.
    let path = dir.join("query-history.json");
    let raw = std::fs::read_to_string(&path).expect("the history file exists");
    let entries: Vec<datazen::history::QueryHistoryEntry> =
        serde_json::from_str(&raw).expect("the history parses");
    assert_eq!(entries.len(), 2, "both statements are recorded");
    assert!(entries.iter().all(|entry| entry.connection_id == "live"));
    let good = entries
        .iter()
        .find(|entry| entry.sql.contains("id = 0"))
        .unwrap();
    assert!(good.success, "the successful query is marked");
    let bad = entries
        .iter()
        .find(|entry| entry.sql.contains("no_such_column"))
        .unwrap();
    assert!(!bad.success, "the failed query is marked");
    assert!(
        bad.error_message.is_some(),
        "the failure carries its sentence"
    );
    assert!(
        good.execution_time_ms > 0 || bad.execution_time_ms > 0,
        "the timing was measured"
    );
}

#[test]
fn sensitive_bind_execution_keeps_placeholders_in_query_history() {
    let dir = temp_dir("history-sensitive-bind");
    let mut adapter = opened_adapter(&dir);
    let target = adapter
        .native_from_catalog_target()
        .expect("the open SQLite profile supplies an exact target");
    assert!(adapter.begin_owned_native_query_with_history(
        1,
        4,
        "SELECT 'hidden-secret' AS token".into(),
        target,
        None,
        false,
        Some("SELECT :token AS token".into()),
    ));
    assert!(poll_query(&mut adapter).is_ok());

    let path = dir.join("query-history.json");
    let raw = std::fs::read_to_string(path).expect("the history file exists");
    let entries: Vec<datazen::history::QueryHistoryEntry> =
        serde_json::from_str(&raw).expect("the history parses");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].sql, "SELECT :token AS token");
    assert!(!entries[0].sql.contains("hidden-secret"));
}

#[test]
fn sqlite_er_bundle_is_complete_owner_scoped_and_does_not_warm_structure_cache() {
    use datazen_ui_api::native_er_catalog::{Error, Request};
    let dir = temp_dir("er-bulk-readonly");
    let mut adapter = opened_sqlite_adapter(&dir, "er.sqlite", true);
    let db = dir.join("er.sqlite");
    let before = std::fs::read(&db).unwrap();
    let owner = adapter.native_navigator_objects_attachment().unwrap();
    let request = Request {
        attachment: owner,
        epoch: 6,
        database: "main".into(),
        display_schema: "main".into(),
        tables: vec!["events".into(), "orders".into(), "users".into()],
    };
    let mut partial = request.clone();
    partial.tables.pop();
    assert_eq!(
        adapter
            .begin_native_er_catalog(partial)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .result,
        Err(Error::Stale)
    );
    let reply = adapter
        .begin_native_er_catalog(request.clone())
        .unwrap()
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(reply.request, request);
    let rows = reply.result.unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].relation.table, "orders");
    assert_eq!(rows[1].primary_keys, ["id"]);
    assert_eq!(rows[1].foreign_keys[0].target.table, "users");
    assert_eq!(
        rows[1].foreign_keys[0].target_columns,
        [Some("id".to_owned())]
    );
    assert!(adapter.schemas.lock().unwrap().is_empty());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: "live".into()
    }));
    poll_open(&mut adapter).unwrap();
    assert!(matches!(
        adapter.begin_native_er_catalog(request),
        Err(Error::Stale)
    ));
    assert_eq!(std::fs::read(&db).unwrap(), before);
}

#[test]
fn structure_reads_answer_the_real_catalog() {
    let dir = temp_dir("structure-warm-catalog");
    let mut adapter = opened_adapter(&dir);

    // Warm the cache through a read (the page the grid would load).
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 2,
        table: "orders".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    poll_read(&mut adapter).expect("the read answers");

    // The columns page: the driver's names, types, nullability.
    let columns = adapter.table_columns("orders").expect("the columns answer");
    assert_eq!(columns.len(), 3);
    assert_eq!(columns[0].name, "id");
    assert_eq!(columns[1].name, "user_id");
    assert!(!columns[1].nullable, "user_id is NOT NULL");
    assert!(columns[2].nullable, "note is nullable");

    // The index list keeps the compound-free but real index, with its
    // uniqueness.
    let indexes = adapter.table_indexes("orders").expect("the indexes answer");
    let unique = indexes
        .iter()
        .find(|index| index.name == "idx_orders_note")
        .expect("the created index is listed");
    assert!(unique.unique, "the index was created UNIQUE");
    assert_eq!(unique.columns, vec!["note".to_string()]);

    // The foreign key list keeps the reference whole.
    let keys = adapter
        .table_foreign_keys("orders")
        .expect("the keys answer");
    let fk = keys
        .iter()
        .find(|key| key.columns == vec!["user_id".to_string()])
        .expect("the FK is listed");
    assert_eq!(fk.target_table, "users");
    assert_eq!(fk.target_columns, vec!["id".to_string()]);

    // The DDL travels with the structure job (E1); its synchronous
    // path is closed (E3).
    assert!(adapter.begin_job(AdapterJob::ReadStructure {
        generation: 3,
        table: "orders".into(),
    }));
    let structure = poll_structure(&mut adapter, "orders").expect("the structure answers");
    let ddl = &structure.ddl;
    assert!(
        ddl.to_lowercase().contains("create table"),
        "the DDL names the object: {ddl}"
    );
    assert!(ddl.contains("orders"), "the DDL is about this table: {ddl}");

    // A table the catalog does not know is a failure sentence — the
    // cache-miss sentence now that the jobs own the reads (E3).
    let error = adapter.table_columns("nope").unwrap_err();
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");
}

/// Wait for a workflow run job's delivery (T8).
fn poll_workflow_run(
    adapter: &mut LiveAdapter,
    generation: u32,
) -> Option<Result<Vec<WorkflowStepResult>, String>> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::NativeWorkflowRun {
                generation: g,
                results,
            } = delivery
            {
                if g == generation {
                    return Some(results.map(|result| result.summaries));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// Wait for a value search job's delivery (T4).
fn poll_value_search(
    adapter: &mut LiveAdapter,
    generation: u32,
) -> Option<Vec<ValueSearchHit>> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::ValueSearched {
                generation: g,
                hits,
            } = delivery
            {
                if g == generation {
                    return Some(hits.expect("the scan succeeded"));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// Wait for a host job to reach a terminal status.
fn wait_job(adapter: &LiveAdapter, job: u64) -> datazen_ui_api::ProgressSnapshot {
    for _ in 0..300 {
        if let Some(snapshot) = adapter.host_job_progress(job) {
            if snapshot.status != "running" {
                return snapshot;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the job never finished");
}

#[test]
fn export_jobs_write_real_csv_and_json() {
    let dir = temp_dir("export");
    let mut adapter = opened_adapter(&dir);

    // CSV: the whole table, header and every row, quoted where needed.
    let job = adapter
        .start_export("users", "csv", "", None)
        .expect("the export starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
    let exports = std::fs::read_dir(dir.join("exports")).expect("the exports dir exists");
    let csv = exports
        .filter_map(|entry| entry.ok())
        .find(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
        .expect("a csv file was written");
    let body = std::fs::read_to_string(csv.path()).unwrap();
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines[0], "id,name", "the header names the columns");
    assert_eq!(lines.len(), 61, "60 rows plus the header");
    assert_eq!(lines[1], "0,user-00", "the first row");
    assert_eq!(lines[60], "59,user-59", "the last row");

    // A range the host cannot serve is refused honestly.
    let job = adapter
        .start_export("users", "csv", "rows 1-5", None)
        .expect("the job starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(
        snapshot.status, "failed",
        "an unsupported range fails: {:?}",
        snapshot.log
    );

    // A format the host has not wired is refused honestly.
    let job = adapter
        .start_export("users", "sql", "", None)
        .expect("the job starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(
        snapshot.status, "failed",
        "sql export is not wired: {:?}",
        snapshot.log
    );

    // T2: a picked save path wins over the default directory naming.
    let picked = dir.join("picked-exports").join("users.csv");
    let job = adapter
        .start_export("users", "csv", "", Some(picked.to_str().unwrap()))
        .expect("the export starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
    let body = std::fs::read_to_string(&picked).expect("the picked file was written");
    assert_eq!(
        body.lines().count(),
        61,
        "the same whole-table export lands at the picked path"
    );
}

#[test]
fn backup_jobs_write_the_dump_to_the_chosen_path() {
    let dir = temp_dir("backup");
    let mut adapter = opened_adapter(&dir);
    let source = adapter.native_backup_source().unwrap();
    let picked = dir.join("picked-backup.sql");
    let job = adapter
        .start_native_backup(&source, &picked)
        .expect("the backup starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
    let body = std::fs::read_to_string(&picked).expect("the picked file was written");
    assert!(body.to_lowercase().contains("create table") && body.contains("users"));
    assert!(
        !dir.join("backups").exists(),
        "the worker never chooses a default"
    );
}

#[test]
fn sqlite_backup_preserves_source_and_aliases_in_writable_and_read_only_modes() {
    for read_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.sql");
        let mut adapter = opened_sqlite_adapter(dir.path(), "source.sql", read_only);
        let scope = adapter.native_backup_source().unwrap();
        let original = std::fs::read(&source).unwrap();
        let hardlink = dir.path().join("hardlink.sql");
        std::fs::hard_link(&source, &hardlink).unwrap();

        let mut forbidden = vec![source.clone(), hardlink];
        #[cfg(unix)]
        {
            let link = dir.path().join("symlink.sql");
            std::os::unix::fs::symlink(&source, &link).unwrap();
            forbidden.push(link);
        }
        for path in &forbidden {
            let job = adapter.start_native_backup(&scope, path).unwrap();
            let failed = wait_job(&adapter, job);
            assert_eq!(failed.status, "failed", "{path:?}: {:?}", failed.log);
            assert!(
                failed
                    .log
                    .iter()
                    .any(|msg| msg.contains("different from the SQLite source")),
                "{path:?}: {:?}",
                failed.log
            );
            assert_eq!(
                std::fs::read(path).unwrap(),
                original,
                "alias content was unchanged"
            );
        }

        let destination = dir.path().join("previous-backup.sql");
        std::fs::write(&destination, "an older dump").unwrap();
        let job = adapter.start_native_backup(&scope, &destination).unwrap();
        let snapshot = wait_job(&adapter, job);
        assert_eq!(snapshot.status, "completed", "{:?}", snapshot.log);
        let text = std::fs::read_to_string(destination).unwrap();
        assert!(text.to_lowercase().contains("create table") && text.contains("users"));
        for path in forbidden {
            assert_eq!(
                std::fs::read(path).unwrap(),
                original,
                "the selected distinct output was the only write"
            );
        }
    }
}

#[test]
fn connection_import_parses_previews_confirms_and_dedups() {
    let dir = temp_dir("import");
    // The store starts with one connection: "live".
    let store_path = dir.join("connections.json");
    save_connection(
        &store_path,
        sqlite_config(
            "live",
            Some(dir.join("live.db").to_string_lossy().into_owned()),
        ),
    );

    // A real-format export file: the TablePlus builder is the same
    // code path the desktop export uses.
    let export_configs = vec![
        sqlite_config("warehouse", Some("/data/warehouse.db".into())),
        sqlite_config(
            "live",
            Some(dir.join("live.db").to_string_lossy().into_owned()),
        ),
    ];
    let bytes =
        datazen::connection_import::build_tableplus_export(&export_configs, "import-password")
            .expect("the export builds");
    let export_path = dir.join("connections.tableplusconnection");
    std::fs::write(&export_path, bytes).unwrap();

    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );

    // Parse: the preview carries the format and the connections.
    let preview = adapter
        .parse_connections_import(export_path.to_str().unwrap(), "import-password")
        .expect("the export parses");
    assert_eq!(preview.format, "TablePlus");
    assert_eq!(
        preview.connections.len(),
        2,
        "both connections are in the preview"
    );
    assert!(
        preview
            .connections
            .iter()
            .any(|c| c.name == "warehouse" && c.engine == "sqlite"),
        "the sqlite engine is named: {:?}",
        preview.connections
    );

    // Nothing lands before the confirm.
    assert!(
        adapter.confirm_import(9999).is_err(),
        "an unknown handle is refused"
    );

    // Confirm: "warehouse" lands, "live" already exists and is skipped.
    let landed = adapter
        .confirm_import(preview.handle)
        .expect("the confirm saves");
    assert_eq!(landed, 1, "the duplicate name is skipped: {landed}");
    let listed = adapter.list_connections().expect("the store lists");
    assert_eq!(listed.len(), 2, "live + warehouse: {:?}", listed);
    assert!(listed.iter().any(|profile| profile.id == "warehouse"));

    // Importing the same file again lands nothing: every name is taken.
    let preview = adapter
        .parse_connections_import(export_path.to_str().unwrap(), "import-password")
        .expect("the export parses again");
    let landed = adapter
        .confirm_import(preview.handle)
        .expect("the confirm saves");
    assert_eq!(
        landed, 0,
        "a second import of the same file duplicates nothing"
    );
    let listed = adapter.list_connections().expect("the store lists");
    assert_eq!(listed.len(), 2, "still two: {:?}", listed);
}

#[test]
fn a_bad_import_file_is_an_honest_error_and_nothing_lands() {
    let dir = temp_dir("import-bad");
    let store_path = dir.join("connections.json");
    save_connection(&store_path, sqlite_config("live", None));
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );

    // Garbage: an honest parse error, nothing in the store.
    let bad = dir.join("garbage.tableplusconnection");
    std::fs::write(&bad, b"not an export at all").unwrap();
    let error = adapter
        .parse_connections_import(bad.to_str().unwrap(), "")
        .expect_err("the garbage is refused");
    assert!(!error.is_empty(), "the refusal carries a sentence: {error}");
    assert_eq!(
        adapter.list_connections().unwrap().len(),
        1,
        "nothing landed from the refused file"
    );

    // A missing file is the same honest shape.
    let error = adapter
        .parse_connections_import(dir.join("no-such.json").to_str().unwrap(), "")
        .expect_err("the missing file is refused");
    assert!(!error.is_empty(), "the refusal carries a sentence: {error}");
}

#[test]
fn the_workflow_engine_runs_every_step_kind_over_the_live_session() {
    let dir = temp_dir("workflow-engine");
    let mut adapter = opened_adapter(&dir);

    // A definition with the step kinds the engine owns: a query, a
    // catalog read command, a condition on the query's answer, and a
    // foreach over the query's rows. The UI's save path writes
    // query-only definitions, so the test writes the definition into
    // the registry directly.
    let definition = WorkflowDefinition {
        database: None,
        id: "engine-test".into(),
        name: "engine test".into(),
        description: "written by the test".into(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        steps: vec![
            WorkflowStep::Query {
                id: "count".into(),
                sql: "SELECT id, name FROM users LIMIT 3".into(),
                connection: None,
                database: None,
                timeout_secs: Some(60),
                on_error: None,
            },
            WorkflowStep::Command {
                id: "tables".into(),
                command: "list_tables".into(),
                connection: None,
                input: serde_json::json!({}),
                timeout_secs: Some(60),
                on_error: None,
            },
            WorkflowStep::Condition {
                id: "has_rows".into(),
                expr: "steps.count.rows_count > 0".into(),
                then_steps: vec![WorkflowStep::Query {
                    id: "first_row".into(),
                    sql: "SELECT name FROM users LIMIT 1".into(),
                    connection: None,
                    database: None,
                    timeout_secs: Some(60),
                    on_error: None,
                }],
                else_steps: None,
            },
            WorkflowStep::ForEach {
                id: "each_user".into(),
                items: "{{steps.count.rows}}".into(),
                as_var: "user".into(),
                steps: vec![WorkflowStep::Query {
                    id: "echo".into(),
                    sql: "SELECT '{{user.name}}' AS name".into(),
                    connection: None,
                    database: None,
                    timeout_secs: Some(60),
                    on_error: None,
                }],
                max_iterations: None,
            },
        ],
        blocks: Vec::new(),
        output: None,
        timeout_secs: Some(60),
        error_handling: None,
        schedule: None,
        visibility: WorkflowVisibility::User,
    };
    futures_executor::block_on(
        adapter
            .workflows
            .save(&crate::dashboards::host_scope(), &definition),
    )
    .unwrap();

    assert!(adapter.begin_job(AdapterJob::RunWorkflow {
        generation: 1,
        name: "engine test".into(),
        variables: Default::default(),
    }));
    let results = poll_workflow_run(&mut adapter, 1)
        .expect("the run answers")
        .expect("the engine ran the workflow");

    // count, tables, condition, first_row (the then branch), the three
    // echo iterations, the foreach's own row — in engine order.
    assert_eq!(results.len(), 8, "{results:?}");
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    assert_eq!(results[0].step, "SELECT id, name FROM users LIMIT 3");
    assert_eq!(
        results[0].summary, "3 rows",
        "the query step reports its rows"
    );
    assert!(
        results[1].summary.contains("users"),
        "the list_tables command answered the real catalog: {}",
        results[1].summary
    );
    assert!(
        results[2].summary.contains("condition\":true"),
        "the condition matched: {}",
        results[2].summary
    );
    assert_eq!(
        results[3].summary, "1 rows",
        "the condition's then branch ran"
    );
    assert!(
        results[7].summary.contains("iterations_completed"),
        "the foreach reports its iterations: {}",
        results[7].summary
    );
}

#[test]
fn an_ai_step_and_a_past_deadline_answer_honestly() {
    let dir = temp_dir("workflow-honest");
    let mut adapter = opened_adapter(&dir);

    // An AI step: the honest missing-backend sentence, and the workflow
    // report carries it as a failed step.
    let definition = WorkflowDefinition {
        database: None,
        id: "ai-test".into(),
        name: "ai test".into(),
        description: "written by the test".into(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        steps: vec![WorkflowStep::Ai {
            id: "ask".into(),
            prompt: "explain the users table".into(),
            timeout_secs: Some(60),
            on_error: None,
        }],
        blocks: Vec::new(),
        output: None,
        timeout_secs: Some(60),
        error_handling: None,
        schedule: None,
        visibility: WorkflowVisibility::User,
    };
    futures_executor::block_on(
        adapter
            .workflows
            .save(&crate::dashboards::host_scope(), &definition),
    )
    .unwrap();
    assert!(adapter.begin_job(AdapterJob::RunWorkflow {
        generation: 1,
        name: "ai test".into(),
        variables: Default::default(),
    }));
    let results = poll_workflow_run(&mut adapter, 1)
        .expect("the run answers")
        .expect("the engine ran the workflow");
    assert_eq!(results.len(), 1);
    assert!(!results[0].ok, "the AI step failed honestly");
    assert!(
        results[0].summary.contains("AI is not configured"),
        "the sentence names the missing backend: {}",
        results[0].summary
    );

    // A deadline already past: the host refuses before running anything.
    let host = LiveWorkflowHost {
        session: Arc::clone(&adapter.session),
        repository: Arc::new(
            FileConnectionRepository::open(&dir.join("connections.json")).unwrap(),
        ),
    };
    let step = datazen::workflow::domain::command::WorkflowCommandStep {
        id: "late".into(),
        command: "query".into(),
        connection: None,
        input: serde_json::json!({ "sql": "SELECT 1" }),
        timeout_secs: None,
        on_error: None,
    };
    let past = tokio::time::Instant::from_std(
        std::time::Instant::now() - std::time::Duration::from_secs(10),
    );
    let error = {
        use datazen::workflow::application::host::WorkflowHost as _;
        futures_executor::block_on(host.execute_command(&step, None, None, Some(past)))
            .expect_err("the past deadline is refused")
    };
    assert!(
        error.to_string().contains("deadline"),
        "the refusal names the deadline: {error}"
    );
}

/// Poll the adapter until its inbound job answers (E3).
fn poll_inbound(adapter: &mut LiveAdapter, table: &str) -> Result<Vec<InboundRef>, String> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::InboundRefsRead {
                table: answered,
                refs,
                ..
            } = delivery
            {
                if answered == table {
                    return refs;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the inbound job never answered");
}

#[test]
fn inbound_references_answer_the_scan_over_the_live_session() {
    let dir = temp_dir("inbound");
    let mut adapter = opened_adapter(&dir);

    // The fixture: orders.user_id REFERENCES users(id).
    assert!(adapter.begin_job(AdapterJob::InboundRefs {
        generation: 2,
        table: "users".into(),
    }));
    let refs = poll_inbound(&mut adapter, "users").expect("the scan answers");
    assert_eq!(refs.len(), 1, "one referencing column: {refs:?}");
    assert_eq!(refs[0].table, "orders");
    assert_eq!(refs[0].column, "user_id");
    assert_eq!(refs[0].referenced_column, "id");

    // A table nothing references: the honest empty list.
    assert!(adapter.begin_job(AdapterJob::InboundRefs {
        generation: 3,
        table: "events".into(),
    }));
    let refs = poll_inbound(&mut adapter, "events").expect("the scan answers");
    assert!(refs.is_empty(), "no table references events: {refs:?}");

    // E3: the synchronous scan path stays closed — the catalog walk is
    // unbounded IO and never the frame loop's to wait for.
    let refused = adapter
        .table_inbound_references("users")
        .expect_err("the sync path refuses");
    assert!(
        refused.contains("inbound job"),
        "the sentence names the job path: {refused}"
    );
}

#[test]
fn the_sync_structure_reads_serve_the_job_filled_cache_and_refuse_the_rest() {
    let dir = temp_dir("sync-teardown");
    let mut adapter = opened_adapter(&dir);

    // Before any job: a cache miss is an honest sentence, never a
    // synchronous fetch.
    let missing = adapter
        .table_columns("orders")
        .expect_err("the cache is empty");
    assert!(
        missing.contains("not loaded"),
        "the sentence names the cache: {missing}"
    );

    // One structure job fills the worker-maintained cache; the sync
    // reads answer from it afterwards.
    assert!(adapter.begin_job(AdapterJob::ReadStructure {
        generation: 2,
        table: "orders".into(),
    }));
    poll_structure(&mut adapter, "orders").expect("the structure reads");
    let columns = adapter
        .table_columns("orders")
        .expect("the cache serves the read");
    assert_eq!(columns.len(), 3, "{columns:?}");
    assert!(
        adapter.table_indexes("orders").is_ok(),
        "the same cache serves the indexes"
    );

    // The DDL read is part of the structure job; its sync path refuses.
    let ddl = adapter
        .table_ddl("orders")
        .expect_err("the sync DDL path refuses");
    assert!(
        ddl.contains("structure job"),
        "the sentence names the job: {ddl}"
    );
}

#[test]
fn a_form_connection_lands_sealed_in_the_store() {
    let dir = temp_dir("form-save");
    let store_path = dir.join("connections.json");
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(crate::store::test_support::file_store(&store_path)),
        &dir,
    );
    let draft = ConnectionDraft {
        name: "Warehouse".into(),
        engine: "postgresql".into(),
        address: "db.example.com:5432".into(),
        username: "app".into(),
        password: "s3cret".into(),
        database: "analytics".into(),
    };
    adapter.save_connection(&draft).expect("the form saves");

    // The file holds the config with the password sealed (T10), never
    // the plaintext; the remote fields all land.
    let raw = std::fs::read_to_string(&store_path).unwrap();
    assert!(raw.contains("postgresql"), "the engine lands: {raw}");
    assert!(raw.contains("db.example.com"), "the host lands: {raw}");
    assert!(raw.contains("analytics"), "the database lands: {raw}");
    assert!(
        !raw.contains("s3cret"),
        "the password never lands in plaintext: {raw}"
    );

    // The list serves it back under the slug the name mints.
    let listed = adapter.list_connections().unwrap();
    let saved = listed
        .iter()
        .find(|profile| profile.id == "warehouse")
        .expect("the slug id");
    assert_eq!(saved.engine, "postgresql");
    assert_eq!(saved.name, "Warehouse");
}

#[test]
fn a_form_connection_refuses_what_the_host_does_not_link() {
    let dir = temp_dir("form-refuse");
    let store_path = dir.join("connections.json");
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(crate::store::test_support::file_store(&store_path)),
        &dir,
    );
    // An engine outside the registry's admission is refused before
    // anything lands; the sentence names the linked set.
    let draft = ConnectionDraft {
        name: "Nope".into(),
        engine: "oracle".into(),
        address: "db.example.com".into(),
        ..ConnectionDraft::default()
    };
    let refused = adapter
        .save_connection(&draft)
        .expect_err("oracle is not linked");
    assert!(
        refused.contains("not among them"),
        "the sentence names it: {refused}"
    );
    // The empty engine has no default on the live host — the registry
    // admits types, not guesses.
    let empty = ConnectionDraft {
        engine: String::new(),
        ..draft
    };
    let refused = adapter
        .save_connection(&empty)
        .expect_err("an empty engine is not a linked type");
    assert!(
        refused.contains("not among them"),
        "the empty engine refuses: {refused}"
    );
    // A malformed port is a sentence, not a panic.
    let bad_port = ConnectionDraft {
        engine: "postgresql".into(),
        address: "db.example.com:not-a-port".into(),
        ..empty
    };
    let refused = adapter
        .save_connection(&bad_port)
        .expect_err("a malformed port refuses");
    assert_eq!(
        refused,
        "the address must be host or host:port with a numeric port"
    );
    assert!(
        adapter.list_connections().unwrap().is_empty(),
        "nothing landed"
    );

    // The whitelist answers the linked set — the same eleven the
    // registry admits (E4).
    assert!(adapter.available_engines().contains(&"sqlite".to_string()));
    assert!(adapter
        .available_engines()
        .contains(&"postgresql".to_string()));
    assert_eq!(adapter.available_engines().len(), 11);
}

#[test]
fn remote_drivers_answer_honest_refusals_from_a_closed_port() {
    // Resolve the actual driver without contacting any database service the
    // developer may already have running on its usual port.
    let cases = [
        ("warehouse-pg", "postgresql"),
        ("warehouse-my", "mysql"),
        ("warehouse-redis", "redis"),
    ];
    for (id, engine) in cases {
        let port = {
            let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
                .expect("reserve an unused loopback port");
            listener
                .local_addr()
                .expect("bound loopback address")
                .port()
        };
        let dir = temp_dir(&format!("refused-{engine}"));
        let store_path = dir.join("connections.json");
        let mut config = sqlite_config(id, None);
        config.database_type = engine.into();
        config.host = Some("127.0.0.1".into());
        config.port = Some(port);
        config.username = Some("app".into());
        config.connection_timeout = 2;
        save_connection(&store_path, config);
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );
        assert!(
            adapter.begin_job(AdapterJob::OpenConnection {
                generation: 1,
                id: id.into()
            }),
            "the host takes the open job"
        );
        let error = poll_open(&mut adapter).expect_err("a closed port cannot open");
        assert!(
            !error.contains("no driver"),
            "{engine}: the driver was resolved and invoked, not missing: {error}"
        );
        let lower = error.to_lowercase();
        assert!(
            lower.contains("connect") || lower.contains("refus"),
            "{engine}: the sentence is about the connection: {error}"
        );
    }
}

#[test]
fn a_value_search_finds_the_columns_that_match() {
    let dir = temp_dir("value-search");
    let mut adapter = opened_adapter(&dir);

    // contains "user-4": the users.name column has ten matching rows
    // (user-40..user-49); events.label has none.
    assert!(adapter.begin_job(AdapterJob::ValueSearch {
        generation: 1,
        value: "user-4".into(),
        mode: "contains".into(),
    }));
    let hits = poll_value_search(&mut adapter, 1).expect("the scan answers");
    let users_name = hits
        .iter()
        .find(|hit| hit.table == "users" && hit.column == "name")
        .expect("users.name is a hit");
    assert_eq!(
        users_name.matches, 10,
        "user-40 through user-49: {:?}",
        hits
    );
    assert!(
        !hits.iter().any(|hit| hit.table == "events"),
        "events carries no matching value: {:?}",
        hits
    );

    // suffix "2": the names ending in 2 — user-02, 12, …, 52.
    assert!(adapter.begin_job(AdapterJob::ValueSearch {
        generation: 2,
        value: "2".into(),
        mode: "suffix".into(),
    }));
    let hits = poll_value_search(&mut adapter, 2).expect("the scan answers");
    let users_name = hits
        .iter()
        .find(|hit| hit.table == "users" && hit.column == "name")
        .expect("users.name is a hit");
    assert_eq!(users_name.matches, 6, "six names end in 2: {:?}", hits);

    // exact: one row.
    assert!(adapter.begin_job(AdapterJob::ValueSearch {
        generation: 3,
        value: "user-42".into(),
        mode: "exact".into(),
    }));
    let hits = poll_value_search(&mut adapter, 3).expect("the scan answers");
    assert_eq!(hits.len(), 1, "one column matches exactly: {:?}", hits);
    assert_eq!(hits[0].matches, 1);

    // A value nothing holds: the honest empty list.
    assert!(adapter.begin_job(AdapterJob::ValueSearch {
        generation: 4,
        value: "no such value".into(),
        mode: "contains".into(),
    }));
    let hits = poll_value_search(&mut adapter, 4).expect("the scan answers");
    assert!(hits.is_empty(), "no column matches: {:?}", hits);
}

#[test]
fn scoped_navigator_search_accepts_current_sqlite_and_denies_old_session() {
    let dir = temp_dir("navigator-value-search");
    let mut adapter = opened_adapter(&dir);
    use datazen_ui_api::native_navigator_objects::{Operation, Reply, Request, ValueMatch};
    let attachment = adapter
        .native_navigator_objects_attachment()
        .expect("current SQLite attachment");
    let request = || Request {
        attachment: attachment.clone(),
        operation: Operation::SearchValues {
            target: datazen_ui_api::NativeStructureTarget {
                connection: "live".into(),
                session: 1,
                database: "main".into(),
                schema: "main".into(),
                table: "users".into(),
            },
            mode: ValueMatch::Contains,
            value: "user-42".into(),
            cell_types: ["text"].into_iter().collect(),
        },
    };
    let pending = adapter.begin_native_navigator_objects(request()).unwrap();
    let answer = pending
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert!(
        matches!(answer, Reply::ValueMatches { count: 1, columns } if columns.iter().any(|column| column == "name"))
    );

    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 8,
        id: "live".into(),
    }));
    poll_open(&mut adapter).expect("the same profile opens a new session");
    assert!(adapter.begin_native_navigator_objects(request()).is_err());

    // A queued action is checked again against the actual worker session.
    let (reply, pending) = std::sync::mpsc::channel();
    adapter
        .jobs
        .lock()
        .unwrap()
        .send(HostJob::NavigatorObjects(request(), reply))
        .unwrap();
    assert!(pending
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .is_err());
}

#[test]
fn snippets_persist_through_the_adapter_and_the_file() {
    let dir = temp_dir("snippets");
    let mut adapter = opened_adapter(&dir);

    // Create, refuse a duplicate, update, delete — through the adapter.
    adapter
        .save_snippet("top customers", "SELECT * FROM users")
        .unwrap();
    assert!(adapter.save_snippet("top customers", "SELECT 1").is_err());
    adapter
        .save_snippet("by name", "SELECT * FROM users ORDER BY name")
        .unwrap();
    adapter.update_snippet("by name", "SELECT 1").unwrap();
    let listed = adapter.snippets().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[1].sql, "SELECT 1", "the update landed");
    adapter.delete_snippet("top customers").unwrap();
    assert_eq!(adapter.snippets().unwrap().len(), 1);

    // A fresh store over the same file reads the same snippets back:
    // the file is the store (the live session keeps the sqlite file
    // locked, so the reopen goes through the store, not the adapter).
    let store = crate::snippets::FileSnippets::open(&dir.join("snippets.json")).unwrap();
    let listed = store.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "by name");
    let on_disk = std::fs::read_to_string(dir.join("snippets.json")).unwrap();
    assert!(
        on_disk.contains("by name"),
        "the file carries the snippet: {on_disk}"
    );
}

#[test]
fn sync_copies_a_table_and_compare_finds_the_missing_column() {
    let dir = temp_dir("sync");
    let store_path = dir.join("connections.json");
    // Source: the fixture database (users with 60 rows, orders with an
    // FK, events).
    let source_db = dir.join("live.db");
    create_sqlite_file(&source_db);
    let source_path = source_db.to_string_lossy().into_owned();
    // Target: a second real database. Its users table has the source's
    // shape (the sync's landing zone); its orders table is an older
    // shape — no note column — for the compare to find.
    let target_db = dir.join("target.db");
    std::fs::File::create(&target_db).expect("the empty target file");
    let target_path = target_db.to_string_lossy().into_owned();
    {
        let driver = crate::live::test_support::sqlite_driver();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the fixture runtime starts");
        let value = target_path.clone();
        runtime.block_on(async move {
            let config = sqlite_config("target", Some(value.clone()));
            let handle = driver.connect(&config).await.expect("the target opens");
            driver
                .execute(
                    &handle,
                    "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
                )
                .await
                .expect("the target users table is created");
            driver
                .execute(
                    &handle,
                    "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER)",
                )
                .await
                .expect("the target orders table is created without the note column");
        });
    }

    // Both connections in the store; the adapter over them.
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
    let service = ConnectionService::new(repository.clone());
    futures_executor::block_on(service.save(
        &crate::host_connection_scope(),
        sqlite_config("source", Some(source_path.clone())),
    ))
    .unwrap();
    futures_executor::block_on(service.save(
        &crate::host_connection_scope(),
        sqlite_config("target", Some(target_path.clone())),
    ))
    .unwrap();
    let adapter = LiveAdapter::with_data_dir(repository, &dir);

    let host_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the host runtime starts");

    // The compare: the note column is missing on the target.
    let comparison = host_runtime
        .block_on(async {
            adapter
                .compare_table("source", "orders", "target", "orders")
                .await
        })
        .expect("the compare answers");
    assert!(
        comparison
            .missing_on_target
            .iter()
            .any(|column| column.name == "note"),
        "the missing column is found: {:?}",
        comparison.missing_on_target
    );

    // The sync: 60 rows land in the same-shape target table through the
    // read and execution use cases.
    let landed = host_runtime
        .block_on(async {
            let (runtime, _, _) = crate::backend::assemble_runtime(
                Arc::new(host_registry()),
                Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
                &dir,
            );
            adapter
                .sync_table(&runtime, "source", "users", "target")
                .await
        })
        .expect("the sync lands");
    assert_eq!(landed, 60, "every source row landed");

    // The target really has the rows.
    {
        let driver = crate::live::test_support::sqlite_driver();
        let value = target_path.clone();
        host_runtime.block_on(async move {
            let config = sqlite_config("target", Some(value.clone()));
            let handle = driver.connect(&config).await.expect("the target reopens");
            let result = driver
                .query(&handle, "SELECT COUNT(*) FROM users")
                .await
                .expect("the count answers");
            let count = result
                .rows
                .first()
                .and_then(|row| row.first())
                .and_then(|cell| cell.as_ref())
                .map(|cell| match cell {
                    Cell::Integer(value) => *value,
                    _ => 0,
                })
                .unwrap_or(0);
            assert_eq!(count, 60, "the target has the data");
        });
    }
}

#[test]
fn a_saved_workflow_round_trips_and_survives_a_restart() {
    let dir = temp_dir("workflow-persist");
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
        &dir,
    );
    // A fresh install lists no workflows.
    assert!(adapter.workflows().unwrap().is_empty());
    adapter
        .save_workflow("nightly etl", &["SELECT 1".into(), "SELECT 2".into()])
        .unwrap();
    let listed = adapter.workflows().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "nightly etl");
    assert_eq!(
        listed[0].steps,
        vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()],
        "the UI's steps are the definition's query steps"
    );

    // A restart — a fresh adapter over the same data directory — still
    // lists it (the completion standard of N13).
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
        &dir,
    );
    let listed = adapter.workflows().unwrap();
    assert_eq!(listed.len(), 1, "the workflow survived the restart");
    assert_eq!(
        listed[0].steps,
        vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()]
    );

    // An edit replaces the stored steps; the list stays one workflow.
    adapter
        .save_workflow("nightly etl", &["SELECT 3".into()])
        .unwrap();
    let listed = adapter.workflows().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0].steps,
        vec!["SELECT 3".to_owned()],
        "the edit replaced the steps"
    );

    // The port's contract: an empty name is refused.
    assert!(adapter.save_workflow("   ", &[]).is_err());
}

#[test]
fn dashboard_save_does_not_bind_an_unselected_catalog_fallback() {
    let catalog = ["sales".to_owned(), "inventory".to_owned()];
    assert!(!dashboard_save_namespace_is_verified(
        None,
        Some("sales"),
        &catalog
    ));
    assert!(!dashboard_save_namespace_is_verified(
        Some("deleted"),
        Some("sales"),
        &catalog
    ));
    assert!(!dashboard_save_namespace_is_verified(
        Some("invented"),
        Some("invented"),
        &catalog
    ));
    assert!(!dashboard_save_namespace_is_verified(None, None, &[]));
    assert!(dashboard_save_namespace_is_verified(
        Some("inventory"),
        Some("inventory"),
        &catalog
    ));
    assert!(dashboard_save_namespace_is_verified(
        None,
        Some("sales"),
        &catalog[..1]
    ));
}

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

#[test]
fn a_widget_survives_a_restart_and_its_bars_read_the_live_database() {
    let dir = temp_dir("widget-persist");
    let database = dir.join("live.db");
    create_sqlite_file(&database);
    let store_path = dir.join("connections.json");
    save_connection(
        &store_path,
        sqlite_config("live", Some(database.to_string_lossy().into_owned())),
    );

    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );
    adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into(),
    });
    poll_open(&mut adapter).expect("the session opens");

    // A fresh install answers no widgets; the port's title contract
    // holds on the host path too.
    assert!(adapter.dashboard_widgets().unwrap().is_empty());
    assert!(adapter.save_dashboard_widget("  ", "SELECT 1").is_err());

    let id = adapter
        .save_dashboard_widget(
            "First four",
            "SELECT name, id FROM users ORDER BY id LIMIT 4",
        )
        .unwrap();
    let widgets = adapter.dashboard_widgets().unwrap();
    assert_eq!(widgets.len(), 1);
    assert_eq!(
        widgets[0].id, id,
        "the saved widget lists under the returned id"
    );
    assert_eq!(widgets[0].title, "First four");
    assert_eq!(widgets[0].kind, "bar");

    // The bars are the live query's rows: the first column is the
    // label, the second the value — through the bars job (E2); the
    // synchronous path stays closed for good.
    assert!(
        adapter.widget_bars(id).is_err(),
        "the sync bars path refuses (E2)"
    );
    assert!(adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }));
    let bars = poll_bars(&mut adapter, id).unwrap();
    assert_eq!(
        bars,
        vec![
            ("user-00".to_owned(), 0),
            ("user-01".to_owned(), 1),
            ("user-02".to_owned(), 2),
            ("user-03".to_owned(), 3),
        ],
        "the chart reads the live database"
    );

    // A restart keeps the widget and its chart answers again.
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );
    adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into(),
    });
    poll_open(&mut adapter).expect("the session opens again");
    let widgets = adapter.dashboard_widgets().unwrap();
    assert_eq!(widgets.len(), 1, "the widget survived the restart");
    let scope = crate::dashboards::host_scope();
    let board = dashboard_rules::get_dashboard(
        &scope,
        adapter.dashboard_store.as_ref(),
        crate::dashboards::DEFAULT_DASHBOARD_ID,
    )
    .unwrap();
    let saved = futures_executor::block_on(
        adapter.workflows.get(&scope, &board.widgets[0].workflow_id),
    )
    .unwrap();
    assert_eq!(saved.connection.as_deref(), Some("live"));
    assert_eq!(
        saved.database.as_deref(),
        Some("main"),
        "the actual singleton SQLite catalog namespace survives restart"
    );
    assert_eq!(widgets[0].title, "First four");
    assert!(adapter.begin_job(AdapterJob::WidgetBars {
        generation: 2,
        id: widgets[0].id
    }));
    let bars = poll_bars(&mut adapter, widgets[0].id).unwrap();
    assert_eq!(bars.len(), 4, "the chart answers after the restart");
    assert_eq!(
        bars.first().map(|(label, _)| label.clone()),
        Some("user-00".into())
    );
}

#[test]
fn a_workflow_runs_its_steps_through_the_live_session() {
    let dir = temp_dir("workflow-run");
    let database = dir.join("live.db");
    create_sqlite_file(&database);
    let store_path = dir.join("connections.json");
    save_connection(
        &store_path,
        sqlite_config("live", Some(database.to_string_lossy().into_owned())),
    );
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );
    adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into(),
    });
    poll_open(&mut adapter).expect("the session opens");

    adapter
        .save_workflow(
            "counts",
            &[
                "SELECT count(*) FROM users".into(),
                "SELECT no_such_column FROM users".into(),
            ],
        )
        .unwrap();
    let results = adapter.run_workflow("counts").unwrap();
    assert_eq!(results.len(), 2, "every step reports");
    assert!(results[0].ok, "the count ran: {}", results[0].summary);
    assert!(
        results[0].summary.contains("1 rows"),
        "count answers one row: {}",
        results[0].summary
    );
    assert!(!results[1].ok, "the broken statement failed");
    assert!(
        !results[1].summary.is_empty(),
        "the failure carries a sentence"
    );

    // The port's contract: an unknown workflow is an error.
    assert!(adapter.run_workflow("no-such").is_err());
}
