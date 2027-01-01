//! Shared live adapter fixtures for the domain unit suites below.

use super::{workflow_host::LiveWorkflowHost, *};
use crate::store::test_support::sqlite_config;
use crate::store::FileConnectionRepository;
use datazen_ui_api::ports::{
    ApplicationPort, BackupPort, ConnectionPort, DashboardEditorPort, DashboardPort,
    DashboardQueryPort, ExportPort, LocalizationPort, PreferencesPort, QueryPort, SchemaPort,
    SqlWorkspacePort, WorkflowPort,
};
use datazen_ui_api::{DesktopAdapter, NativeTableRowCount, WorkflowStepResult};
use std::path::PathBuf;
use std::time::Duration;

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
    if !wait_for_expiry {
        let db_before = std::fs::read(&db).unwrap();
        let board_before = std::fs::read(dir.join("dashboards.json")).unwrap();
        let workflow_before = std::fs::read(dir.join("workflows.json")).unwrap();
        let history_before = retained_reports::report_history_files(&dir);
        retained_reports::check_mounted_integer_archive(open(), &target, &id);
        assert_eq!(std::fs::read(&db).unwrap(), db_before);
        assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board_before);
        assert_eq!(std::fs::read(dir.join("workflows.json")).unwrap(), workflow_before);
        assert_eq!(retained_reports::report_history_files(&dir), history_before);
    }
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

/// Wait for a workflow run job's delivery (T8).
fn poll_workflow_run(
    adapter: &mut LiveAdapter,
    generation: u32,
) -> Option<Result<Vec<WorkflowStepResult>, String>> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::WorkflowRun { generation: observed, results } = delivery {
                assert_eq!(observed, generation);
                return Some(results);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn poll_native_workflow_run(
    adapter: &mut LiveAdapter,
    generation: u32,
) -> Option<Result<datazen_ui_api::NativeWorkflowRun, String>> {
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::NativeWorkflowRun {
                generation: g,
                results,
            } = delivery
            {
                if g == generation {
                    return Some(results);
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

mod connection_sessions;
mod retained_reports;
mod dashboard_sources;
mod dashboard_drafts;
mod dashboard_recipe_store;
mod table_browsing;
mod table_editing;
mod catalog_inspection;
mod query_execution;
mod settings_persistence;
mod editor_preferences;
mod backup_and_export;
mod connection_import;
mod workflow_execution;
mod workspace_persistence;
mod data_sync;
