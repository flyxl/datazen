use super::*;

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

#[cfg(target_os = "linux")]
fn report_click(rt: &mut rune::Runtime<datazen_ui::AppState>, key: &str) {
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
#[cfg(target_os = "linux")]
fn report_wait(rt: &mut rune::Runtime<datazen_ui::AppState>, key: &str) {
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

#[cfg(all(
    target_os = "linux",
    feature = "native-legacy-dashboard-report",
    feature = "native-workflow-widget-run"
))]
pub(super) fn check_mounted_integer_archive(
    adapter: LiveAdapter,
    target: &datazen_ui_api::native_dashboard_integer_table::Target,
    run: &str,
) {
    use rune::{Env, Runtime};
    let mut rt = Runtime::new(
        datazen_ui::start_shared_app_state(Some(Box::new(adapter))),
        datazen_ui::view,
        (1440.0, 900.0),
        Env { system_dark: false, scale: 1.0 },
    );
    rt.poll = Some(datazen_ui::app_poll);
    report_click(&mut rt, "rail-dashboards");
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    report_click(&mut rt, &format!("dashboard-integer-{}-history", target.widget));
    report_wait(&mut rt, &format!("run-history-drawer-entry-{run}"));
    report_wait(&mut rt, "dashboard-exact-cell-1-2");
    let drawn = rt.elements();
    let panel = drawn.iter().find(|element| {
        !element.exiting && element.key.as_deref() == Some("run-history-drawer-panel")
    }).expect("mounted archived drawer");
    for (key, value) in [
        ("dashboard-exact-cell-0-1", "NULL"),
        ("dashboard-exact-cell-0-2", "9223372036854775807"),
        ("dashboard-exact-cell-1-1", "-7.25"),
        ("dashboard-exact-cell-1-2", "原始"),
    ] {
        let matches: Vec<_> = drawn.iter()
            .filter(|element| !element.exiting && element.key.as_deref() == Some(key))
            .collect();
        assert_eq!(matches.len(), 1, "{key} must not also render on the tile");
        assert!(matches[0].path.starts_with(&panel.path));
        assert_eq!(matches[0].text.as_deref(), Some(value));
    }
    let lease = rt.state.desktop.native_dashboard_integer_table_display_lease(target)
        .expect("the displayed rows came through the real retained guard");
    assert!(rt.state.desktop.native_dashboard_integer_table_display_current(target, &lease));
    report_click(&mut rt, "run-history-drawer-close");
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert!(!rt.state.desktop.native_dashboard_integer_table_display_current(target, &lease));
}

#[cfg(target_os = "linux")]
pub(super) fn report_history_files(dir: &std::path::Path) -> [Option<Vec<u8>>; 3] {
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
}

#[cfg(all(target_os = "linux", not(feature = "native-legacy-dashboard-report")))]
mod manual_policy_tests;

#[cfg(target_os = "linux")]
#[test]
fn legacy_dashboard_mounted_light_reports_follow_compiled_capability() {
    use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
    use datazen_ui::{AppState, app_poll, view};
    use rune::{Env, Runtime};
    use std::os::unix::fs::PermissionsExt;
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
        let bars_generation_before = rt.state.widget_bars_generation;
        let history_before_mount = report_history_files(&dir);
        report_click(&mut rt, "rail-dashboards");
        let selected = format!("dashboard-legacy-run-{id}");
        let other = format!("dashboard-legacy-run-{sibling}");
        if opt_in {
            assert!(rt.find(&format!("{selected}-idle")).is_some());
            assert!(rt.find(&format!("{other}-idle")).is_some());
            assert!(rt.find(&format!("{selected}-output-rows")).is_none());
            // A real selected card (two deliberately share a title) opens the
            // title-only drawer. Cancel must not trigger Test/Run or write history.
            let edit = format!("dashboard-widget-title-edit-{selected_widget}");
            let history_before = report_history_files(&dir);
            report_click(&mut rt, &edit);
            report_wait(&mut rt, "dashboard-widget-title-input");
            report_click(&mut rt, "dashboard-widget-title-cancel");
            assert!(rt.find("dashboard-widget-title-input").is_none());
            assert!(rt.find(&format!("{selected}-idle")).is_some());
            assert!(rt.find(&format!("{other}-idle")).is_some());
            assert_eq!(report_history_files(&dir), history_before);
            assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board);
            assert_eq!(std::fs::read(&db).unwrap(), original);
            report_click(&mut rt, &edit);
            report_wait(&mut rt, "dashboard-widget-title-input");
            rt.ime(rune::Ime::Commit("Renamed proof".into()));
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }
            report_click(&mut rt, "dashboard-widget-title-save");
            assert!(rt.find("dashboard-widget-title-input").is_none());
            let edited_board_bytes = std::fs::read(dir.join("dashboards.json")).unwrap();
            let edited: serde_json::Value = serde_json::from_slice(&edited_board_bytes).unwrap();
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
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(title.as_str()))
            );
            assert_eq!(report_history_files(&dir), history_before);
            assert_eq!(std::fs::read(&db).unwrap(), original);
            assert!(rt.find(&format!("{selected}-idle")).is_some());
            assert!(rt.find(&format!("{other}-idle")).is_some());
            report_click(&mut rt, &selected);
            report_wait(&mut rt, &format!("{selected}-output-row-3-value"));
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
            report_click(&mut rt, "rail-dashboards");
            let mounted = rt.elements();
            assert!(
                mounted
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(title.as_str()))
            );
            assert!(
                mounted
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some("Same title"))
            );
            assert!(rt.find(&format!("{selected}-output-rows")).is_none());
            assert_eq!(report_history_files(&dir), history_before);
        } else {
            assert!(
                rt.find(&selected).is_none(),
                "ordinary Basic does not enable this opt-in"
            );
            let persisted: serde_json::Value = serde_json::from_slice(&board).unwrap();
            let widgets = persisted["widgets"].as_array().unwrap();
            assert_eq!(widgets.len(), 2);
            assert!(widgets.iter().all(|w| w["refreshMode"] == "manual"));
            // A saved manual chart is not a request to execute SQL on mount.
            // Check the dispatch generation as well as the mounted idle UI;
            // absence of a chart alone would not prove that no read began.
            assert_eq!(rt.state.widget_bars_generation, bars_generation_before);
            assert!(rt.state.widget_bars.is_empty());
            for widget in [id, sibling] {
                assert!(rt.find(&format!("widget-chart-notice-{widget}")).is_some());
                assert!(rt.find(&format!("widget-chart-{widget}")).is_none());
            }
            assert_eq!(report_history_files(&dir), history_before_mount);
            assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board);
            assert_eq!(std::fs::read(&db).unwrap(), original);

            // The ordinary Basic toolbar's actual Refresh All action must still
            // execute the two saved manual reports, not just show chart shells.
            report_click(&mut rt, "widget-refresh");
            report_wait(&mut rt, &format!("widget-chart-{sibling}"));
            report_wait(&mut rt, &format!("widget-chart-{id}"));
            let entry = &rt.state.widget_bars[&id];
            let selected_bars = entry.bars.as_ref().unwrap();
            assert_eq!(selected_bars.len(), 4);
            let observed = rusqlite::Connection::open_with_flags(
                &db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            ).unwrap();
            let values: Vec<f64> = observed.prepare(
                "SELECT value FROM legacy_report_values WHERE label='Same' ORDER BY id",
            ).unwrap().query_map([], |row| row.get(0)).unwrap()
                .collect::<rusqlite::Result<_>>().unwrap();
            assert_eq!(values, vec![-3.25, 2.0]);
            let elements = rt.elements();
            let mut bars = Vec::new();
            for (i, (label, value)) in selected_bars.iter().enumerate().filter(|(_, (label, _))| label == "Same") {
                let identity = format!("{id}-manual-{}-{i}", entry.generation);
                let key = format!("widget-bar-{identity}");
                let mounted = elements.iter().find(|el| {
                    !el.exiting && el.key.as_deref() == Some(key.as_str())
                }).expect("each same-label result keeps its own mounted bar");
                let expected = format!("{label} {value}");
                assert!(elements.iter().any(|el| !el.exiting
                    && el.path.starts_with(&format!("{}/", mounted.path))
                    && el.text.as_deref() == Some(expected.as_str())));
                let block = rt.presented(&format!("widget-block-{identity}"))
                    .expect("each duplicate has a distinct painted body").0;
                bars.push((*value, block));
            }
            assert_eq!(bars.len(), 2);
            assert_eq!([bars[0].0, bars[1].0], [0, 2]);
            assert_ne!(bars[0].1[0], bars[1].1[0]);
            assert!(bars[0].1[3] < bars[1].1[3]);
            assert_eq!(
                rt.state.widget_bars[&sibling].bars.as_deref(),
                Some(&[("Sibling".into(), 77)][..])
            );
            for value in ["Same 2", "Sibling 77"] {
                assert!(
                    rt.elements()
                        .iter()
                        .any(|e| { !e.exiting && e.text.as_deref() == Some(value) }),
                    "actual mounted chart label {value}"
                );
            }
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
