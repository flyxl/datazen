use datazen_ui_api::ports::{DashboardEditorPort, DashboardPort, DashboardQueryPort};
use std::time::Duration;

use super::tests::opened_sqlite_adapter;
use super::*;
use crate::FileConnectionRepository;
use datazen_ui_api::{
    ChartConfig, ChartType, NativeDashboardCaptureError, NativeDashboardWidgetSource,
    NativeWorkflowDashboardBindError, NativeWorkflowDashboardTarget,
};

#[test]
fn dashboard_validation_keeps_no_preview_cells_but_checks_the_whole_sqlite_artifact() {
    const ROWS: usize = 200;
    const COLS: usize = 20;
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(dir.path(), "readonly.sqlite", true);
    let database = dir.path().join("readonly.sqlite");
    let before = std::fs::read(&database).unwrap();
    let mut fields = vec!["n AS c0".to_owned()];
    fields.extend((1..COLS).map(|i| format!("printf('row-%03d-col-%02d',n,{i}) AS c{i}")));
    let sql = format!("WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<{}) SELECT {} FROM seq ORDER BY n", ROWS - 1, fields.join(","));
    assert!(adapter.begin_job(AdapterJob::RunQuery { generation: 2, sql }));
    let artifact = (0..300)
        .find_map(|_| {
            let reply = adapter
                .poll_jobs()
                .into_iter()
                .find_map(|delivery| match delivery {
                    AdapterDelivery::QueryPage {
                        generation: 2,
                        page: Ok(_),
                        artifact,
                        ..
                    } => artifact,
                    _ => None,
                });
            if reply.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            reply
        })
        .expect("real SQLite query publishes a complete artifact");
    assert_eq!(artifact.row_count as usize, ROWS);
    let history = dir.path().join("query-history.json");
    let history_before = std::fs::read(&history).ok();
    let preview = adapter
        .sync_runtime
        .block_on(live_query_export::retained_table(
            &adapter.runtime,
            &artifact,
            1000,
        ))
        .unwrap();
    let verified = adapter
        .sync_runtime
        .block_on(live_query_export::retained_table(
            &adapter.runtime,
            &artifact,
            0,
        ))
        .unwrap();
    assert_eq!(preview.columns, verified.columns);
    assert_eq!(preview.rows.len(), ROWS);
    assert_eq!(preview.rows[ROWS - 1].len(), COLS);
    assert!(verified.rows.is_empty());
    assert!(adapter
        .verify_retained_dashboard_view_artifact(&artifact)
        .is_some());

    let mut wrong_count = artifact.clone();
    wrong_count.row_count += 1;
    assert!(adapter
        .verify_retained_dashboard_view_artifact(&wrong_count)
        .is_none());
    let mut wrong_header = artifact;
    wrong_header.columns[COLS - 1] = "wrong ordinal".into();
    assert!(adapter
        .verify_retained_dashboard_view_artifact(&wrong_header)
        .is_none());
    assert_eq!(std::fs::read(&database).unwrap(), before);
    assert_eq!(std::fs::read(history).ok(), history_before);

    // Actual owned projection buffers, not total process memory: this fixture
    // is just strings and integers, with the original artifact still retained.
    let row_bytes = |rows: &Vec<Vec<serde_json::Value>>| {
        rows.capacity() * std::mem::size_of::<Vec<serde_json::Value>>()
            + rows
                .iter()
                .map(|row| {
                    row.capacity() * std::mem::size_of::<serde_json::Value>()
                        + row
                            .iter()
                            .map(|value| match value {
                                serde_json::Value::String(s) => s.capacity(),
                                _ => 0,
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
    };
    assert_eq!(row_bytes(&verified.rows), 0);
    eprintln!("actual retained SQLite Dashboard {ROWS}x{COLS}: projection {}->0 cells, owned row buffers {}->0 bytes (not RSS)", ROWS * COLS, row_bytes(&preview.rows));
}

#[test]
fn native_query_dashboard_binds_exact_retained_artifact_and_reopens_without_execution() {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(dir.path(), "readonly.sqlite", true);
    let database = dir.path().join("readonly.sqlite");
    let database_before = std::fs::read(&database).unwrap();
    let board = adapter
        .create_first_native_dashboard("Existing board")
        .unwrap();
    let sql = "SELECT '来源' AS label, 42 AS value";
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 2,
        sql: sql.into()
    }));

    let artifact = (0..300)
        .find_map(|_| {
            let reply = adapter
                .poll_jobs()
                .into_iter()
                .find_map(|delivery| match delivery {
                    AdapterDelivery::QueryPage {
                        generation: 2,
                        page: Ok(_),
                        artifact,
                        ..
                    } => artifact,
                    _ => None,
                });
            if reply.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            reply
        })
        .expect("the genuine query publishes an artifact");

    let config = ChartConfig {
        chart_type: ChartType::Line,
        x_axis: Some("label".into()),
        y_axes: vec!["value".into()],
        ..ChartConfig::default()
    };
    let target = NativeWorkflowDashboardTarget::Existing {
        id: board.id.clone(),
    };
    // New hidden recipes use unique temporary files. Obstruct the actual
    // destination after the adapter has opened the initially absent store,
    // so append refuses before either a recipe or board entry is published.
    let workflow_store = dir.path().join("workflows.json");
    let catalog = dir.path().join("dashboards.json");
    let initial_catalog = std::fs::read(&catalog).unwrap();
    assert!(!workflow_store.exists());
    std::fs::create_dir(&workflow_store).unwrap();
    assert_eq!(
        adapter.bind_native_query_dashboard(target.clone(), &artifact, "blocked", config.clone()),
        Err(NativeWorkflowDashboardBindError::WorkflowStoreUnavailable),
    );
    assert!(adapter
        .workflows
        .store()
        .list_workflows(
            &crate::dashboards::host_scope(),
            datazen::workflow::WorkflowVisibility::DashboardHidden,
        )
        .unwrap()
        .is_empty());
    assert_eq!(std::fs::read(&catalog).unwrap(), initial_catalog);
    assert!(std::fs::read_dir(&workflow_store).unwrap().next().is_none());
    std::fs::remove_dir(&workflow_store).unwrap();

    let mut wrong_source = artifact.clone();
    wrong_source.statement_index = 1;
    assert!(!adapter.can_attach_native_query_dashboard(&wrong_source));
    assert_eq!(
        adapter.bind_native_query_dashboard(target.clone(), &wrong_source, "bad", config.clone()),
        Err(NativeWorkflowDashboardBindError::CaptureUnavailable),
    );
    assert!(adapter
        .read_native_dashboard(&board.id)
        .unwrap()
        .unwrap()
        .widgets
        .is_empty());

    assert!(adapter.can_attach_native_query_dashboard(&artifact));
    let existing = adapter
        .bind_native_query_dashboard(target, &artifact, "Exact query chart", config.clone())
        .unwrap();
    let new = adapter
        .bind_native_query_dashboard(
            NativeWorkflowDashboardTarget::New {
                name: "New chart board".into(),
            },
            &artifact,
            "Exact query chart",
            config.clone(),
        )
        .unwrap();
    assert_ne!(existing.board.id, new.board.id);
    let history_file = dir.path().join("query-history.json");
    let history_before = std::fs::read(&history_file).ok();
    drop(adapter);

    let adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap()),
        dir.path(),
    );
    for binding in [existing, new] {
        let dashboard = adapter
            .read_native_dashboard(&binding.board.id)
            .unwrap()
            .unwrap();
        assert_eq!(dashboard.widgets.len(), 1);
        let widget = &dashboard.widgets[0];
        assert_eq!(widget.id, binding.widget_id);
        assert_eq!(
            widget.source,
            NativeDashboardWidgetSource::RetainedQueryChart
        );
        let readback = adapter
            .read_native_dashboard_query_chart(&dashboard.board.id, &widget.id, &widget.workflow_id)
            .unwrap();
        assert_eq!(readback.config, config);
        assert_eq!(
            readback.table.rows,
            vec![vec![serde_json::json!("来源"), serde_json::json!(42)]]
        );
        let recipe = futures_executor::block_on(
            adapter
                .workflows
                .get(&crate::dashboards::host_scope(), &widget.workflow_id),
        )
        .unwrap();
        assert_eq!(recipe.connection.as_deref(), Some("live"));
        assert!(
            matches!(&recipe.steps[..], [WorkflowStep::Query { sql: text, .. }] if text == sql)
        );
        assert_eq!(
            adapter.read_native_dashboard_query_chart(
                "not-the-board",
                &widget.id,
                &widget.workflow_id
            ),
            Err(NativeDashboardCaptureError::IdentityMismatch),
        );
    }
    assert_eq!(std::fs::read(&database).unwrap(), database_before);
    assert_eq!(std::fs::read(history_file).ok(), history_before);
}

#[test]
fn mounted_retained_dashboard_history_and_expand_keep_exact_real_capture() {
    use crate::store::test_support::sqlite_config;
    use datazen_ui::{app_poll, view, AppState};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
        (0..300)
            .find_map(|_| {
                let result = f();
                if result.is_none() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                result
            })
            .expect("fixture host job did not complete")
    }
    fn settle(rt: &mut Runtime<AppState>) {
        for _ in 0..24 {
            rt.frame(1.0 / 60.0);
        }
    }
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        settle(rt);
        rt.update(|_, tx| tx.scroll_into_view(key));
        settle(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }
    fn escape(rt: &mut Runtime<AppState>) {
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(rt);
    }
    fn assert_focused(rt: &Runtime<AppState>, key: &str) {
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(key)),
            "no focus on {key}"
        );
    }
    fn assert_chart_settings_description(rt: &Runtime<AppState>) {
        let chart = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dashboard-query-history-chart"))
            .expect("mounted history chart");
        assert!(matches!(
            chart.description.as_deref(),
            Some("Uses current card chart settings." | "使用当前卡片的图表设置。")
        ));
        assert!(rt
            .find("dashboard-query-history-current-chart-settings")
            .is_none());
    }

    fn history_label(rt: &Runtime<AppState>) -> String {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.path.contains("dashboard-query-history-detail")
                    && e.key.as_deref() == Some("dashboard-exact-cell-0-0")
            })
            .and_then(|e| e.text)
            .expect("real history detail row")
    }

    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let mut setup = opened_sqlite_adapter(dir, "readonly.sqlite", true);
    let database = dir.join("readonly.sqlite");
    let board = setup
        .create_first_native_dashboard("Fixture board")
        .unwrap();
    let mut widgets = Vec::new();
    let config = ChartConfig {
        chart_type: ChartType::Line,
        x_axis: Some("label".into()),
        y_axes: vec!["value".into()],
        ..ChartConfig::default()
    };
    // Card C has its own workflow and successful artifact for fullscreen.
    // A later fails; B later returns zero rows. All three have the same title.
    for n in 1..=3 {
        let id = if n == 3 { 1 } else { n };
        let generation = n as u32 + 10;
        assert!(setup.begin_job(AdapterJob::RunQuery {
            generation, // The first numeric column is a decoy. The configured second numeric
            // series has different historical/latest ranges, so drawing the wrong
            // run or silently inferring the first numeric field is observable.
            sql: format!("SELECT name AS label, id AS decoy, CASE WHEN name LIKE '%run1' THEN 12 ELSE 92 END AS value FROM users WHERE id = {id} /* widget {n} */"),
        }));
        let artifact = wait_for(|| {
            setup.poll_jobs().into_iter().find_map(|event| match event {
                AdapterDelivery::QueryPage {
                    generation: g,
                    page: Ok(_),
                    artifact,
                    ..
                } if g == generation => artifact,
                _ => None,
            })
        });
        let bound = setup
            .bind_native_query_dashboard(
                NativeWorkflowDashboardTarget::Existing {
                    id: board.id.clone(),
                },
                &artifact,
                "Same title",
                config.clone(),
            )
            .unwrap();
        widgets.push(bound.widget_id);
    }
    let readback = setup.read_native_dashboard(&board.id).unwrap().unwrap();
    let ordered: Vec<_> = widgets
        .iter()
        .map(|id| {
            readback
                .widgets
                .iter()
                .find(|w| &w.id == id)
                .unwrap()
                .clone()
        })
        .collect();

    // Only fixture preparation explicitly executes a saved report. It uses
    // the same production jobs the UI Refresh action dispatches.
    for round in 1..=2 {
        setup.sync_runtime.block_on(async {
            let driver = host_registry().get(&"sqlite".into()).await.unwrap();
            let cfg = sqlite_config(
                "fixture-writer",
                Some(database.to_string_lossy().into_owned()),
            );
            let writer = driver.connect(&cfg).await.unwrap();
            for n in 1..=2 {
                driver
                    .execute(
                        &writer,
                        &format!("UPDATE users SET name = 'card{n}-run{round}' WHERE id = {n}"),
                    )
                    .await
                    .unwrap();
            }
            driver.disconnect(writer).await.unwrap();
        });
        for (i, w) in ordered.iter().enumerate() {
            let request = datazen_ui_api::NativeDashboardQueryRefresh {
                epoch: 100 + round * 10 + i as u64,
                board_id: board.id.clone(),
                widget_id: w.id.clone(),
                workflow_id: w.workflow_id.clone(),
            };
            assert!(setup.begin_job(AdapterJob::RefreshNativeDashboardQuery(request.clone())));
            wait_for(|| {
                setup.poll_jobs().into_iter().find_map(|event| match event {
                    AdapterDelivery::NativeDashboardQueryRefreshed {
                        request: got,
                        result,
                    } if got.epoch == request.epoch => Some(result),
                    _ => None,
                })
            })
            .expect("real terminal refresh");
        }
    }
    let runs: Vec<Vec<String>> = ordered
        .iter()
        .map(|w| {
            let scope = setup
                .native_dashboard_query_run_scope(&board.id, &w.id, &w.workflow_id)
                .unwrap();
            let runs = setup.read_native_dashboard_query_run_index(&scope).unwrap();
            assert_eq!(runs.len(), 2);
            runs.into_iter().map(|run| run.run_id).collect()
        })
        .collect();
    assert!(runs[0].iter().all(|id| !runs[1].contains(id)));

    // B's last run is genuinely successful with zero rows, not an error.
    setup.sync_runtime.block_on(async {
        let driver = host_registry().get(&"sqlite".into()).await.unwrap();
        let cfg = sqlite_config(
            "fixture-writer",
            Some(database.to_string_lossy().into_owned()),
        );
        let writer = driver.connect(&cfg).await.unwrap();
        driver
            .execute(&writer, "DELETE FROM users WHERE id = 2")
            .await
            .unwrap();
        driver.disconnect(writer).await.unwrap();
    });
    // A explicitly prefers Table before it fails; switching is intentionally
    // unavailable when the live card has a persisted SQL terminal.
    let first = &ordered[0];
    use datazen_ui_api::native_dashboard_widget_edit::{LeaseId, Source, Target};
    use datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay as Display;
    use datazen_ui_api::{
        NativeDashboardQueryChartConfigOutcome as Outcome,
        NativeDashboardQueryChartConfigUpdateError as Error,
    };
    let chart = setup
        .read_native_dashboard_query_chart(&board.id, &first.id, &first.workflow_id)
        .unwrap();
    let target = Target {
        board_id: board.id.clone(),
        widget_id: first.id.clone(),
        workflow_id: first.workflow_id.clone(),
        source: Source::QueryChart {
            expected: chart.config_revision.clone().unwrap(),
        },
    };
    let paths = [
        "dashboards.json",
        "workflows.json",
        "query-history.json",
        "readonly.sqlite",
    ];
    let files = || paths.map(|p| std::fs::read(dir.join(p)).ok());
    let before = files();
    let lease = setup
        .prepare_native_dashboard_widget_title(target.clone())
        .unwrap();
    assert_eq!(
        setup.edit_retained_dashboard_presentation(
            LeaseId::from_host_id("foreign".into()),
            &lease.title,
            &chart.config,
            chart.preferred_display
        ),
        Err(Error::Stale)
    );
    assert!(matches!(
        setup.edit_retained_dashboard_presentation(
            lease.lease_id,
            &lease.title,
            &chart.config,
            chart.preferred_display
        ),
        Ok(Outcome::Unchanged { .. })
    ));
    assert_eq!(before, files());
    let invalid = setup
        .prepare_native_dashboard_widget_title(target.clone())
        .unwrap();
    let mut wrong = chart.config.clone();
    wrong.x_axis = Some("unknown synthetic column".to_owned());
    assert_eq!(
        setup.edit_retained_dashboard_presentation(
            invalid.lease_id,
            &invalid.title,
            &wrong,
            Display::Table
        ),
        Err(Error::InvalidConfig)
    );
    assert_eq!(before, files());
    let changed_title = "Updated only card A";
    let mut config = chart.config.clone();
    config.y_axes = vec!["decoy".into()];
    #[cfg(target_os = "linux")]
    {
        let missing = setup
            .prepare_native_dashboard_widget_title(target.clone())
            .unwrap();
        let artifacts = dir.join("result-artifacts");
        let held = dir.join("held-result-artifacts");
        std::fs::rename(&artifacts, &held).unwrap();
        let unavailable = setup.edit_retained_dashboard_presentation(
            missing.lease_id,
            changed_title,
            &config,
            Display::Table,
        );
        std::fs::rename(&held, &artifacts).unwrap();
        assert_eq!(unavailable, Err(Error::Unavailable));
        assert_eq!(before, files());

        let replaced = setup
            .prepare_native_dashboard_widget_title(target.clone())
            .unwrap();
        let path = dir.join("dashboards.json");
        let copy = dir.join("same-board-bytes");
        std::fs::copy(&path, &copy).unwrap();
        std::fs::rename(copy, &path).unwrap();
        assert_eq!(
            setup.edit_retained_dashboard_presentation(
                replaced.lease_id,
                changed_title,
                &config,
                Display::Table
            ),
            Err(Error::Stale)
        );
        assert_eq!(before, files());

        let busy = setup
            .prepare_native_dashboard_widget_title(target.clone())
            .unwrap();
        let writer = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(".datazen-dashboard-writer-v1.lock"))
            .unwrap();
        writer.try_lock().unwrap();
        let spent = busy.lease_id.clone();
        assert_eq!(
            setup.edit_retained_dashboard_presentation(
                busy.lease_id,
                changed_title,
                &config,
                Display::Table
            ),
            Err(Error::PersistFailed)
        );
        drop(writer);
        assert_eq!(
            setup.edit_retained_dashboard_presentation(
                spent,
                changed_title,
                &config,
                Display::Table
            ),
            Err(Error::Stale)
        );
        assert_eq!(before, files());
    }
    let lease = setup
        .prepare_native_dashboard_widget_title(target.clone())
        .unwrap();
    assert!(matches!(
        setup.edit_retained_dashboard_presentation(
            lease.lease_id,
            changed_title,
            &config,
            Display::Table
        ),
        Ok(Outcome::Updated { .. })
    ));
    let after = files();
    assert_ne!(after[0], before[0]);
    assert_eq!(&after[1..], &before[1..]);
    assert!(setup.prepare_native_dashboard_widget_title(target).is_err());
    let saved = setup
        .read_native_dashboard_query_chart(&board.id, &first.id, &first.workflow_id)
        .unwrap();
    assert_eq!(saved.config, config);
    assert_eq!(saved.preferred_display, Display::Table);
    let all = setup.read_native_dashboard(&board.id).unwrap().unwrap();
    assert_eq!(all.widgets.len(), ordered.len());
    assert_eq!(
        all.widgets.iter().find(|w| w.id == first.id).unwrap().title,
        changed_title
    );
    for old in &ordered[1..] {
        assert_eq!(all.widgets.iter().find(|w| w.id == old.id), Some(old));
    }
    // Restore original axes after proving the save; later history checks use
    // the intentionally different original numeric series.
    let lease = setup
        .prepare_native_dashboard_widget_title(Target {
            board_id: board.id.clone(),
            widget_id: first.id.clone(),
            workflow_id: first.workflow_id.clone(),
            source: Source::QueryChart {
                expected: saved.config_revision.clone().unwrap(),
            },
        })
        .unwrap();
    setup
        .edit_retained_dashboard_presentation(
            lease.lease_id,
            &lease.title,
            &chart.config,
            Display::Table,
        )
        .unwrap();
    let second = &ordered[1];
    let empty_request = datazen_ui_api::NativeDashboardQueryRefresh {
        epoch: 998,
        board_id: board.id.clone(),
        widget_id: second.id.clone(),
        workflow_id: second.workflow_id.clone(),
    };
    assert!(setup.begin_job(AdapterJob::RefreshNativeDashboardQuery(
        empty_request.clone()
    )));
    wait_for(|| {
        setup.poll_jobs().into_iter().find_map(|event| match event {
            AdapterDelivery::NativeDashboardQueryRefreshed { request, result }
                if request.epoch == empty_request.epoch =>
            {
                Some(result)
            }
            _ => None,
        })
    })
    .expect("real terminal zero-row success");
    let second_scope = setup
        .native_dashboard_query_run_scope(&board.id, &second.id, &second.workflow_id)
        .unwrap();
    let second_index = setup
        .read_native_dashboard_query_run_index(&second_scope)
        .unwrap();
    let empty_run = second_index[0].run_id.clone();
    assert!(
        matches!(setup.read_native_dashboard_query_run_detail(&second_scope, &empty_run),
        Ok(datazen_ui_api::NativeDashboardQueryRunDetail::Chartable { table, current_config, .. })
            if table.rows.is_empty() && current_config.x_axis.as_deref() == Some("label")
                && current_config.y_axes == ["value"])
    );

    // Keep the same saved profile and physical DB. On this disposable
    // fixture only, remove the exact source table after successful runs,
    // then observe a real issued SQL terminal error (not a mocked delivery).
    setup.sync_runtime.block_on(async {
        let driver = host_registry().get(&"sqlite".into()).await.unwrap();
        let cfg = sqlite_config(
            "fixture-writer",
            Some(database.to_string_lossy().into_owned()),
        );
        let writer = driver.connect(&cfg).await.unwrap();
        driver
            .execute(&writer, "ALTER TABLE users RENAME TO missing_source")
            .await
            .unwrap();
        driver.disconnect(writer).await.unwrap();
    });
    let first = &ordered[0];
    let failed = datazen_ui_api::NativeDashboardQueryRefresh {
        epoch: 999,
        board_id: board.id.clone(),
        widget_id: first.id.clone(),
        workflow_id: first.workflow_id.clone(),
    };
    assert!(setup.begin_job(AdapterJob::RefreshNativeDashboardQuery(failed.clone())));
    assert_eq!(
        wait_for(
            || setup.poll_jobs().into_iter().find_map(|event| match event {
                AdapterDelivery::NativeDashboardQueryRefreshed { request, result }
                    if request.epoch == failed.epoch =>
                    Some(result),
                _ => None,
            })
        ),
        Err(NativeDashboardCaptureError::Unavailable)
    );
    let first_scope = setup
        .native_dashboard_query_run_scope(&board.id, &first.id, &first.workflow_id)
        .unwrap();
    let first_index = setup
        .read_native_dashboard_query_run_index(&first_scope)
        .unwrap();
    assert_eq!(first_index.len(), 3);
    assert!(matches!(
        first_index[0].status,
        datazen_ui_api::NativeDashboardQueryRunStatus::SqlError
    ));
    let failed_run = first_index[0].run_id.clone();
    let good = setup
        .read_native_dashboard_query_chart(&board.id, &first.id, &first.workflow_id)
        .unwrap();
    assert_eq!(good.table.rows[0][0], serde_json::json!("card1-run2"));
    drop(setup);

    let files = [
        "readonly.sqlite",
        "dashboards.json",
        "workflows.json",
        "query-history.json",
    ];
    let measure = || files.map(|path| std::fs::read(dir.join(path)).ok());
    for size in [(960.0, 640.0), (1440.0, 900.0)] {
        let adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
            dir,
        );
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
        rt.on_key = Some(datazen_ui::app_key);
        click(&mut rt, "rail-dashboards");
        // Both cards explicitly prefer Table before the History acceptance.
        // This is fixture setup, not an effect of opening History.
        assert!(rt
            .find(&format!("dashboard-query-latest-sql-error-{}", widgets[0]))
            .is_some());
        assert!(rt
            .find(&format!("dashboard-exact-retained-expand-{}", widgets[0]))
            .is_none());
        assert!(rt
            .find(&format!("dashboard-query-latest-sql-error-{}", widgets[1]))
            .is_none());
        assert!(rt
            .find(&format!("dashboard-exact-retained-expand-{}", widgets[2]))
            .is_some());
        let tab = rt
            .presented(&format!("dashboard-exact-board-{}", board.id))
            .unwrap()
            .0;
        let strip = rt.presented("dashboard-exact-tabs").unwrap().0;
        assert!(
            tab[2] < strip[2] / 2.0,
            "the selected tab must size to its title"
        );
        for widget in &widgets[1..] {
            let bounds = |part: &str| {
                rt.presented(&format!("dashboard-{part}-{widget}"))
                    .unwrap()
                    .0
            };
            let header = bounds("exact-widget-header");
            let title = bounds("exact-widget-title");
            let chart = bounds("query-view-chart");
            let table = bounds("query-view-table");
            let refresh = bounds("exact-query-refresh");
            let history = bounds("query-history-open");
            for action in [chart, table, refresh, history] {
                assert!((title[1] + title[3] / 2.0 - action[1] - action[3] / 2.0).abs() < 2.0);
                assert!(action[0] + action[2] <= header[0] + header[2] + 1.0);
            }
            assert!(
                title[0] + title[2] <= chart[0]
                    && chart[0] < table[0]
                    && table[0] < refresh[0]
                    && refresh[0] < history[0]
            );
            click(&mut rt, &format!("dashboard-query-view-table-{widget}"));
        }
        let original = measure();
        for (i, widget) in widgets[..2].iter().enumerate() {
            let opener = format!("dashboard-query-history-open-{widget}");
            click(&mut rt, &opener);
            let (hist, _) = rt
                .presented("dashboard-query-history-panel")
                .expect("actual history panel");
            assert!((hist[0] + hist[2] - size.0).abs() < 1.0);
            // Click the actual Settings rail outside the page-mounted scrim.
            // A true modal must contain the pointer even in shell chrome.
            click(&mut rt, "rail-settings");
            assert!(
                rt.presented("dashboard-query-history-panel").is_some(),
                "a click on the uncovered shell rail escaped the History modal"
            );
            #[cfg(target_os = "linux")]
            {
                rt.key(KeyEvent {
                    key: Key::Command(','),
                    mods: Mods {
                        ctrl: true,
                        cmd: true,
                        ..Mods::default()
                    },
                });
                settle(&mut rt);
                assert!(
                    rt.presented("dashboard-query-history-panel").is_some(),
                    "the real Settings shortcut escaped the History modal"
                );
            }

            if i == 0 {
                assert!(rt.find("dashboard-query-history-sql-error").is_some());
                assert!(rt.find("dashboard-query-history-table").is_none());
                assert!(rt.find("dashboard-query-history-show-chart").is_none());
                click(
                    &mut rt,
                    &format!("dashboard-query-history-entry-{}", runs[0][0]),
                );
                assert!(rt.find("dashboard-query-history-sql-error").is_none());
            } else {
                assert!(rt
                    .find(&format!("dashboard-query-history-entry-{failed_run}"))
                    .is_none());
                assert!(rt
                    .find(&format!("dashboard-query-history-entry-{empty_run}"))
                    .is_some());
                assert!(rt.find("dashboard-query-history-show-chart").is_some());
                click(&mut rt, "dashboard-query-history-show-chart");
                assert!(rt.find("dashboard-query-history-chart/dashboard-exact-query-chart/chart-empty-state").is_some());
                click(&mut rt, "dashboard-query-history-show-table");
                click(
                    &mut rt,
                    &format!("dashboard-query-history-entry-{}", runs[1][0]),
                );
            }
            assert_eq!(history_label(&rt), format!("card{}-run2", i + 1));
            let boxes = rt.elements();
            let bounds = |key: &str| {
                boxes
                    .iter()
                    .find(|e| {
                        e.key.as_deref() == Some(key)
                            && e.path.contains("dashboard-query-history-detail")
                    })
                    .unwrap()
                    .rect
            };
            let vp = bounds("dashboard-history-grid-viewport");
            let hdr = bounds("dashboard-exact-data-headers");
            assert!(
                (hdr[2] - vp[2]).abs() < 2.0 && hdr[2] > 400.0,
                "history grid {hdr:?}/{vp:?}"
            );
            assert!(boxes
                .iter()
                .any(|e| e.path.contains("dashboard-query-history-detail")
                    && e.key.as_deref() == Some("dashboard-query-retained-row-number-0")
                    && e.text.as_deref() == Some("1")));
            let toolbar = bounds("dashboard-history-view-toggle");
            let table = bounds("dashboard-query-history-show-table");
            assert!((toolbar[0] + toolbar[2] - table[0] - table[2] - 12.0).abs() < 3.0);

            assert!(rt
                .find(&format!("dashboard-query-history-entry-{}", runs[1 - i][0]))
                .is_none());
            click(
                &mut rt,
                &format!("dashboard-query-history-entry-{}", runs[i][1]),
            );
            assert_eq!(history_label(&rt), format!("card{}-run1", i + 1));
            click(&mut rt, "dashboard-query-history-show-chart");
            assert_chart_settings_description(&rt);
            assert!(rt
                .find("dashboard-query-history-chart/dashboard-exact-query-chart")
                .is_some());
            let elements = rt.elements();
            let chart_element = |key: &str| {
                elements.iter().find(|e| {
                    e.path.contains("dashboard-query-history-chart/")
                        && e.key.as_deref() == Some(key)
                })
            };
            assert!(chart_element("line-chart-series-value").is_some());
            assert!(chart_element("line-chart-series-decoy").is_none());
            assert_eq!(
                chart_element("line-chart-xaxis-tick-0").and_then(|e| e.text.as_deref()),
                Some(format!("card{}-run1", i + 1).as_str())
            );
            let top: f64 = chart_element("line-chart-yaxis-tick-0")
                .and_then(|e| e.text.as_deref())
                .and_then(|v| v.parse().ok())
                .expect("real historical chart axis");
            assert!(
                (12.0..92.0).contains(&top),
                "wrong series or latest-run scale: {top}"
            );
            assert!(rt.find("dashboard-query-history-table").is_none());
            if i == 0 {
                click(
                    &mut rt,
                    &format!("dashboard-query-history-entry-{failed_run}"),
                );
                assert!(rt.find("dashboard-query-history-sql-error").is_some());
                assert!(rt.find("dashboard-query-history-show-chart").is_none());
                click(
                    &mut rt,
                    &format!("dashboard-query-history-entry-{}", runs[0][1]),
                );
                assert_chart_settings_description(&rt);
            }
            click(&mut rt, "dashboard-query-history-show-table");
            assert_eq!(history_label(&rt), format!("card{}-run1", i + 1));
            if i == 0 {
                click(&mut rt, "dashboard-query-history-close");
            } else {
                escape(&mut rt);
            }
            assert!(rt.find("dashboard-query-history-panel").is_none());
            assert_focused(&rt, &opener);
            if i == 0 {
                // If closed in Chart, a new drawer returns to card Table.
                click(&mut rt, &opener);
                click(
                    &mut rt,
                    &format!("dashboard-query-history-entry-{}", runs[0][1]),
                );
                click(&mut rt, "dashboard-query-history-show-chart");
                escape(&mut rt);
                click(&mut rt, &opener);
                click(
                    &mut rt,
                    &format!("dashboard-query-history-entry-{}", runs[0][1]),
                );
                assert_eq!(history_label(&rt), "card1-run1");
                escape(&mut rt);
                assert_focused(&rt, &opener);
            }
        }
        assert_eq!(measure(), original);
        click(
            &mut rt,
            &format!("dashboard-query-view-chart-{}", widgets[2]),
        );
        let chart_snapshot = measure();
        assert_eq!(chart_snapshot[0], original[0]);
        assert_eq!(&chart_snapshot[2..], &original[2..]);
        let expand = format!("dashboard-exact-retained-expand-{}", widgets[2]);
        click(&mut rt, &expand);
        let panel = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.key.as_ref().is_some_and(|k| {
                    k.starts_with("dashboard-exact-retained-expanded-")
                        && k != "dashboard-exact-retained-expanded-content"
                })
            })
            .expect("real fullscreen chart overlay");
        assert!((panel.rect[0] + panel.rect[2] - size.0).abs() < 1.0);
        let box_of = |rt: &Runtime<AppState>, key: &str| rt.presented(key).unwrap().0;
        let layout = box_of(&rt, "dashboard-exact-chart-config-layout");
        assert!(layout[0].abs() < 1.0 && (layout[2] - size.0).abs() < 1.0);
        assert!((box_of(&rt, "dashboard-exact-chart-config")[2] - 208.0).abs() < 1.0);
        click(&mut rt, "chart-axis-config-collapse");
        assert_focused(&rt, "chart-axis-config-toggle");
        assert!(rt.find("chart-axis-x-select-trigger").is_none());
        assert!((box_of(&rt, "dashboard-exact-chart-config")[2] - 24.0).abs() < 1.0);
        // The same control can reopen with Return, not only a pointer click.
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        settle(&mut rt);
        assert_focused(&rt, "chart-axis-config-collapse");
        assert!(rt.find("chart-axis-x-select-trigger").is_some());
        assert_eq!(measure(), chart_snapshot);
        escape(&mut rt);
        assert!(rt.find("dashboard-exact-retained-collapse").is_none());
        assert_focused(&rt, &expand);
        assert_eq!(measure(), chart_snapshot);

        // Explicit Table mode persists display preference, not an execution.
        // Measure its own subsequent opening/closing against the new bytes.
        click(
            &mut rt,
            &format!("dashboard-query-view-table-{}", widgets[2]),
        );
        let grid_snapshot = measure();
        assert_eq!(grid_snapshot[0], original[0]);
        assert_ne!(grid_snapshot[1], chart_snapshot[1]);
        assert_eq!(&grid_snapshot[2..], &original[2..]);
        click(&mut rt, &expand);
        assert!(rt.find("dashboard-exact-chart-config-layout").is_none());
        let full = rt.elements();
        let w = |key: &str| {
            full.iter()
                .find(|e| {
                    e.path.contains("dashboard-exact-retained-expanded-content")
                        && e.key.as_deref() == Some(key)
                })
                .unwrap()
                .rect[2]
        };
        assert!(
            (w("dashboard-exact-data-headers") - w("dashboard-retained-fullscreen-grid-viewport"))
                .abs()
                < 2.0
        );
        assert!(w("dashboard-exact-data-headers") >= size.0 - 3.0);
        assert!(rt.elements().iter().any(|e| {
            e.path.contains("dashboard-exact-retained-expanded-content")
                && e.path.contains("dashboard-query-retained-table")
                && e.text.as_deref() == Some("card1-run2")
        }));
        escape(&mut rt);
        assert_focused(&rt, &expand);
        assert_eq!(measure(), grid_snapshot);
        click(
            &mut rt,
            &format!("dashboard-query-view-chart-{}", widgets[2]),
        );
        if size.0 == 1440.0 {
            // Same live app instance. Establish its genuine read-only connection;
            // submit explicit real jobs through the host (no fake deliveries).
            assert!(rt.state.desktop.begin_job(AdapterJob::OpenConnection {
                generation: 90,
                id: "live".into()
            }));
            wait_for(|| {
                rt.state
                    .desktop
                    .poll_jobs()
                    .into_iter()
                    .find_map(|d| match d {
                        AdapterDelivery::ConnectionOpened {
                            generation: 90,
                            catalog,
                            ..
                        } => Some(catalog),
                        _ => None,
                    })
            })
            .unwrap();
            let c = &ordered[2];
            let run = |rt: &mut Runtime<AppState>, epoch| {
                let req = datazen_ui_api::NativeDashboardQueryRefresh {
                    epoch,
                    board_id: board.id.clone(),
                    widget_id: c.id.clone(),
                    workflow_id: c.workflow_id.clone(),
                };
                assert!(rt
                    .state
                    .desktop
                    .begin_job(AdapterJob::RefreshNativeDashboardQuery(req)));
                wait_for(|| {
                    rt.state
                        .desktop
                        .poll_jobs()
                        .into_iter()
                        .find_map(|d| match d {
                            AdapterDelivery::NativeDashboardQueryRefreshed { request, result }
                                if request.epoch == epoch =>
                            {
                                Some(result)
                            }
                            _ => None,
                        })
                })
            };
            click(&mut rt, &expand);
            assert!(rt.find("dashboard-exact-chart-config-layout").is_some());
            // users was renamed during setup. The issued query must fail on the
            // database, not merely lose the transport or session.
            let before = measure();
            assert_eq!(
                run(&mut rt, 1401),
                Err(NativeDashboardCaptureError::Unavailable)
            );
            let scope = rt
                .state
                .desktop
                .native_dashboard_query_run_scope(&board.id, &c.id, &c.workflow_id)
                .unwrap();
            let index = rt
                .state
                .desktop
                .read_native_dashboard_query_run_index(&scope)
                .unwrap();
            assert_eq!(
                index[0].status,
                datazen_ui_api::NativeDashboardQueryRunStatus::SqlError
            );
            settle(&mut rt);
            assert!(rt.find("dashboard-exact-chart-config-layout").is_none());
            assert!(rt.find("dashboard-exact-retained-collapse").is_none());
            assert!(rt.find(&expand).is_none());
            assert_focused(&rt, &format!("dashboard-query-history-open-{}", c.id));
            assert!(rt
                .find(&format!("dashboard-query-latest-sql-error-{}", c.id))
                .is_some());
            assert!(rt
                .find(&format!("dashboard-exact-retained-expand-{}", widgets[1]))
                .is_some());
            let after = measure();
            assert_eq!(after[0], before[0]);
            assert_eq!(&after[2..], &before[2..]);
            click(&mut rt, &format!("dashboard-query-history-open-{}", c.id));
            click(
                &mut rt,
                &format!("dashboard-query-history-entry-{}", runs[2][0]),
            );
            if rt.find("dashboard-query-history-show-table").is_some() {
                click(&mut rt, "dashboard-query-history-show-table");
            }
            assert_eq!(history_label(&rt), "card1-run2");
            escape(&mut rt);
            // Restore only the synthetic schema; a genuine subsequent success
            // supersedes the terminal for C without clearing A's failure.
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let driver = host_registry().get(&"sqlite".into()).await.unwrap();
                    let cfg = sqlite_config(
                        "fixture-writer",
                        Some(database.to_string_lossy().into_owned()),
                    );
                    let writer = driver.connect(&cfg).await.unwrap();
                    driver
                        .execute(&writer, "ALTER TABLE missing_source RENAME TO users")
                        .await
                        .unwrap();
                    driver.disconnect(writer).await.unwrap();
                });
            // Use the mounted Refresh button, so the completion reaches the
            // application's real event loop rather than being consumed by this test.
            click(&mut rt, &format!("dashboard-exact-query-refresh-{}", c.id));
            wait_for(|| {
                settle(&mut rt);
                let current = rt
                    .state
                    .desktop
                    .read_native_dashboard_query_run_index(&scope)
                    .ok()?;
                (current.first().is_some_and(|r| {
                    r.status == datazen_ui_api::NativeDashboardQueryRunStatus::Succeeded
                }) && rt
                    .find(&format!("dashboard-query-latest-sql-error-{}", c.id))
                    .is_none())
                .then_some(())
            });
            assert!(rt
                .find(&format!("dashboard-query-latest-sql-error-{}", c.id))
                .is_none());
            assert!(rt
                .find(&format!("dashboard-query-latest-sql-error-{}", widgets[0]))
                .is_some());
            assert!(rt.find(&expand).is_some());
            assert!(rt.find("dashboard-exact-retained-collapse").is_none());
            assert!(rt.find("dashboard-exact-chart-config-layout").is_none());
            click(&mut rt, &expand);
            assert!(rt.find("dashboard-exact-chart-config-layout").is_some());
            escape(&mut rt);

            // The same retained card opens the report editor from its pencil.
            // Chart settings are saved while the capture and its recipe remain intact.
            let edit = format!("dashboard-widget-title-edit-{}", c.id);
            let baseline = measure();
            let path = dir.join("dashboards.json");
            let permissions = std::fs::metadata(&path).unwrap().permissions();
            let mut readonly = permissions.clone();
            readonly.set_readonly(true);
            std::fs::set_permissions(&path, readonly).unwrap();
            click(&mut rt, &edit);
            let trigger = "widget-editor-chart-type-select-trigger";
            rt.update(|_, tx| tx.scroll_center_in_instant("widget-editor-drawer-body", trigger));
            click(&mut rt, trigger);
            click(&mut rt, "option0");
            click(&mut rt, "dashboard-widget-title-save");
            assert!(rt.find("dashboard-widget-edit-error").is_some());
            assert!(rt.find("dashboard-widget-title-panel").is_some());
            assert_eq!(measure(), baseline);
            std::fs::set_permissions(&path, permissions).unwrap();
            click(&mut rt, "dashboard-widget-title-save");
            assert!(rt.find("dashboard-widget-title-panel").is_none());
            assert_focused(&rt, &edit);
            let saved = rt
                .state
                .desktop
                .read_native_dashboard_query_chart(&board.id, &c.id, &c.workflow_id)
                .unwrap();
            assert_eq!(saved.config.chart_type, datazen_ui_api::ChartType::Bar);
            let after = measure();
            assert_eq!(after[0], baseline[0]);
            assert_ne!(after[1], baseline[1]);
            assert_eq!(&after[2..], &baseline[2..]);
        }

        #[cfg(target_os = "linux")]
        {
            rt.key(KeyEvent {
                key: Key::Command(','),
                mods: Mods {
                    ctrl: true,
                    cmd: true,
                    ..Mods::default()
                },
            });
            settle(&mut rt);
            assert_eq!(
                rt.state.active,
                datazen_ui::Section::Settings,
                "same shell shortcut must work outside the modal"
            );
        }
    }
}
