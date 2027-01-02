use super::*;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowVisibility};

#[test]
fn saved_workflow_session_admission_rejects_the_same_profile_replacement() {
    let registry = host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let driver = runtime.block_on(registry.get(&"sqlite".into())).unwrap();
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
        app.state.shell.splitter_preview, None,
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
    let reopened = mount_workflow(dir.path());
    assert_eq!(reopened.state.shell.splitter_preview, None);
    assert_eq!(
        width(&reopened),
        356.0,
        "new mount reads the committed disk value"
    );
    assert_eq!(reopened.state.sidebar_rail_width(), 112);
    assert_eq!(reopened.state.navigator_width(), 334);
}

#[test]
fn the_workflow_engine_runs_every_step_kind_over_the_live_session() {
    let dir = temp_dir("workflow-engine");
    let mut adapter = opened_adapter(&dir);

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

    let host = LiveWorkflowHost {
        session: Arc::clone(&adapter.session),
        attachment: super::super::workflow_host::WorkflowAttachment {
            admission: &QueuedSqlAdmission::Legacy,
            scope: None,
        },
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

#[test]
fn named_and_saved_workflow_replies_each_execute_once_on_real_sqlite() {
    use datazen_ui_api::{native_workflow_edit::CreateInput, StepStatus, WorkflowRunRecord};

    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_adapter(dir.path());
    let update = "UPDATE users SET name = name || '!' WHERE id = 1";
    let select = "SELECT name FROM users WHERE id = 1";
    let workflow = format!(
        "id: change-once\nname: Change once\ndescription: ''\nsteps:\n  - type: query\n    id: modify\n    sql: {update}\n  - type: query\n    id: inspect\n    sql: {select}\n"
    );
    adapter
        .create_native_workflow(CreateInput::Yaml(workflow))
        .unwrap();
    let db = rusqlite::Connection::open_with_flags(
        dir.path().join("live.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let observed = || {
        db.query_row(select, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    assert_eq!(observed(), "user-01");

    assert!(adapter.begin_job(AdapterJob::RunWorkflow {
        generation: 12,
        name: "Change once".into(),
        variables: Default::default(),
    }));
    let legacy = poll_workflow_run(&mut adapter, 12).unwrap().unwrap();
    assert_eq!(legacy.len(), 2);
    assert!(legacy.iter().all(|step| step.ok));
    assert_eq!(legacy[0].step, update);
    assert_eq!(legacy[1].step, select);
    assert_eq!(legacy[1].summary, "1 rows");
    assert_eq!(
        observed(),
        "user-01!",
        "the named request executes its mutation once"
    );

    assert!(adapter.begin_job(AdapterJob::RunNativeWorkflowById {
        generation: 13,
        workflow_id: "change-once".into(),
        scope: None,
        variables: Default::default(),
    }));
    let saved = poll_native_workflow_run(&mut adapter, 13).unwrap().unwrap();
    assert_eq!(saved.workflow_id, "change-once");
    assert_eq!(saved.report.steps.len(), 2);
    let inspect = &saved.report.steps[1];
    assert_eq!(inspect.status, StepStatus::Success);
    assert_eq!(inspect.sql_executed.as_deref(), Some(select));
    assert_eq!(
        inspect.result.as_ref().unwrap()["rows"][0]["name"],
        "user-01!!"
    );
    assert_eq!(
        observed(),
        "user-01!!",
        "the saved-ID request executes its mutation once"
    );

    let run_id = saved.history_run_id.as_deref().unwrap();
    let cached = adapter.get_native_workflow_history(run_id).unwrap().unwrap();
    assert!(Arc::ptr_eq(&cached.result, &saved.report));
    let published_rows = inspect.result.as_ref().unwrap()["rows"].as_array().unwrap();
    let cached_rows = cached.result.steps[1].result.as_ref().unwrap()["rows"]
        .as_array()
        .unwrap();
    assert!(std::ptr::eq(cached_rows, published_rows));

    let path = dir.path().join("workflow-run-history.json");
    let persisted = std::fs::read(&path).unwrap();
    let history: Vec<WorkflowRunRecord> = serde_json::from_slice(&persisted).unwrap();
    let reopened = crate::workflow_run_history::FileWorkflowRunHistory::open(&path);
    let loaded = reopened.get(run_id).unwrap().unwrap();
    assert_eq!(loaded.result, saved.report);
    assert!(
        !Arc::ptr_eq(&loaded.result, &saved.report),
        "restart decodes the same report, not an in-memory link"
    );
    assert_eq!(std::fs::read(&path).unwrap(), persisted);
    assert_eq!(
        history.len(),
        2,
        "each completed request records exactly one durable original"
    );
    let named = history.iter().find(|entry| entry.id != run_id).unwrap();
    let saved_entry = history.iter().find(|entry| entry.id == run_id).unwrap();
    assert_eq!(
        named.result.steps[1].result.as_ref().unwrap()["rows"][0]["name"],
        "user-01!"
    );
    assert_eq!(saved_entry.result, saved.report);

    let published = Arc::downgrade(&saved.report);
    adapter.clear_native_workflow_history().unwrap();
    assert!(adapter.get_native_workflow_history(run_id).unwrap().is_none());
    assert_eq!(std::fs::read(path).unwrap().as_slice(), b"[]");
    assert!(published.upgrade().is_some(), "an open view keeps its immutable report");
    drop(cached);
    drop(saved);
    assert!(published.upgrade().is_none(), "cleared history must not keep a report alive");
}

#[test]
fn compact_workflow_checks_its_live_scope_and_writes_once_only_on_an_actual_run() {
    use datazen_ui_api::{
        native_ai_profiles::NativeAiProfileEdit, native_workflow_edit::CreateInput,
        ports::{AiPort, QueryPort},
        NativeWorkflowRunScope,
    };
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_adapter(dir.path());
    adapter.ai_profiles = crate::ai_profiles::NativeAiProfileStore::with_file_key(dir.path());
    adapter
        .create_native_workflow(CreateInput::Yaml(
            "id: compact-run\nname: Compact run\ndescription: ''\nsteps:\n  - type: query\n    id: write\n    sql: UPDATE users SET name = name || '!' WHERE id = 1\n".into(),
        ))
        .unwrap();
    let db = rusqlite::Connection::open_with_flags(
        dir.path().join("live.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let row = || -> String {
        db.query_row("SELECT name FROM users WHERE id = 1", [], |row| row.get(0))
            .unwrap()
    };
    let history = dir.path().join("workflow-run-history.json");
    let request = |generation, scope| AdapterJob::RunNativeWorkflowById {
        generation,
        workflow_id: "compact-run".into(),
        scope: Some(scope),
        variables: Default::default(),
    };
    let exact = NativeWorkflowRunScope {
        target: adapter.native_from_catalog_target().expect("real default SQL target"),
        session_generation: 1,
    };
    assert!(!adapter.begin_job(request(1, exact.clone())), "Compact requires its real profile gate");
    assert_eq!(row(), "user-01");
    assert!(!history.exists());

    adapter
        .edit_native_ai_profiles(NativeAiProfileEdit::Save {
            profile: serde_json::from_value(json!({
                "id": "", "name": "Local test only", "model": "fixture", "providerType": "open_ai",
                "apiKey": "synthetic-never-contacted", "endpoint": "http://127.0.0.1:1/v1",
                "safetyGate": {
                    "redactCredentials": true, "dataEgressLevel": "strict", "maxSampleRows": 0,
                    "dbToolPolicy": "disabled", "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
                    "maxContextBytes": 1024, "maxToolRounds": 1, "maxToolTokens": 1024,
                    "maxToolResultBytes": 1024, "maxToolDurationSecs": 8, "apiRetries": 0
                }
            })).unwrap(),
            existing_id: None,
        })
        .unwrap();
    let mut changed_db = exact.clone();
    changed_db.target.database.push_str("-not-current");
    let mut changed_generation = exact.clone();
    changed_generation.session_generation = 2;
    for (generation, stale) in [(2, changed_db), (3, changed_generation)] {
        assert!(adapter.begin_job(request(generation, stale)));
        assert!(poll_native_workflow_run(&mut adapter, generation).unwrap().is_err());
        assert_eq!(row(), "user-01", "mismatch did not dispatch SQL");
        assert!(!history.exists(), "mismatch did not manufacture a receipt");
    }
    assert!(adapter.begin_job(request(4, exact)));
    let completed = poll_native_workflow_run(&mut adapter, 4).unwrap().unwrap();
    assert_eq!(completed.workflow_id, "compact-run");
    assert!(completed.report.success);
    assert_eq!(row(), "user-01!");
    let saved: Vec<datazen_ui_api::WorkflowRunRecord> =
        serde_json::from_slice(&std::fs::read(&history).unwrap()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, completed.history_run_id.unwrap());
    assert_eq!(saved[0].result, completed.report);
}

#[test]
fn a_workflow_runs_its_steps_through_the_live_session() {
    use datazen_ui_api::{native_workflow_edit::CreateInput, StepStatus};

    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_adapter(dir.path());
    let database = dir.path().join("live.db");
    let source = std::fs::read(&database).unwrap();
    let sql = "SELECT count(*) AS observed FROM users";
    let workflow = format!(
        "id: count-users\nname: Counts\ndescription: ''\nsteps:\n  - type: query\n    id: count\n    sql: {sql}\n  - type: query\n    id: failure\n    sql: SELECT no_such_column FROM users\n"
    );
    adapter
        .create_native_workflow(CreateInput::Yaml(workflow))
        .expect("the real editor port saves an exact-ID definition");
    assert_eq!(
        adapter.run_workflow("Counts").unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "a native workflow never uses the obsolete synchronous executor"
    );
    let path = dir.path().join("workflow-run-history.json");
    assert!(!path.exists());

    assert!(adapter.begin_job(AdapterJob::RunNativeWorkflowById {
        generation: 1,
        workflow_id: "count-users".into(),
        scope: None,
        variables: Default::default(),
    }));
    let answer = poll_native_workflow_run(&mut adapter, 1)
        .expect("the workflow job answers")
        .expect("the engine keeps a report even when a step fails");
    assert_eq!(answer.workflow_id, "count-users");

    assert!(!answer.report.success);
    let [count, failure] = answer.report.steps.as_slice() else {
        panic!("the report retains the successful step and the SQL failure");
    };
    assert_eq!(count.step_id, "count");
    assert_eq!(count.status, StepStatus::Success);
    assert_eq!(count.sql_executed.as_deref(), Some(sql));
    assert_eq!(
        count.result.as_ref().unwrap()["rows_count"],
        serde_json::json!(1)
    );
    assert_eq!(
        count.result.as_ref().unwrap()["rows"][0]["observed"],
        serde_json::json!(60)
    );
    assert_eq!(failure.step_id, "failure");
    assert_eq!(failure.status, StepStatus::Failed);
    assert!(
        failure.error.as_deref().unwrap().contains("no_such_column"),
        "the real database error survives in the report"
    );

    let history = std::fs::read(&path).unwrap();
    let saved = crate::workflow_run_history::FileWorkflowRunHistory::open(&path)
        .get(answer.history_run_id.as_deref().unwrap())
        .unwrap()
        .expect("a fresh history store reads the durable report");
    assert_eq!(saved.workflow_id, answer.workflow_id);
    assert_eq!(saved.workflow_name, "Counts");
    assert_eq!(saved.result, answer.report);
    assert!(adapter.begin_job(AdapterJob::RunNativeWorkflowById {
        generation: 2,
        workflow_id: "no-such".into(),
        scope: None,
        variables: Default::default(),
    }));
    assert_eq!(
        poll_native_workflow_run(&mut adapter, 2)
            .unwrap()
            .unwrap_err(),
        "The selected workflow is no longer available."
    );
    assert_eq!(std::fs::read(path).unwrap(), history);
    assert_eq!(std::fs::read(database).unwrap(), source);
}

#[test]
fn read_only_saved_workflow_merges_and_transforms_real_sqlite_rows_without_changing_source() {
    use datazen::workflow::domain::model::{MergeSource, TransformColumn};
    use datazen_ui_api::StepStatus;
    use serde_json::{json, Map, Value};

    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(dir.path(), "workflow-data-step.db", true);
    let path = dir.path().join("workflow-data-step.db");
    let sql = "SELECT id, name, CASE WHEN id = 2 THEN NULL ELSE 9223372036854775807 END AS precise FROM users WHERE id BETWEEN 1 AND 4 ORDER BY id";
    let read_all = || {
        let db = rusqlite::Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut stmt = db
            .prepare("SELECT id, name FROM users ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        rows
    };
    let before = read_all();
    assert_eq!(before.len(), 60);
    let read_selected = || {
        let db = rusqlite::Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut stmt = db.prepare(sql).unwrap();
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        rows
    };
    let selected = read_selected();
    assert_eq!(
        selected,
        vec![
            (1, "user-01".to_owned(), Some(i64::MAX)),
            (2, "user-02".to_owned(), None),
            (3, "user-03".to_owned(), Some(i64::MAX)),
            (4, "user-04".to_owned(), Some(i64::MAX)),
        ]
    );
    let definition = WorkflowDefinition {
        database: None,
        id: "readonly-data-steps".into(),
        name: "Read-only data steps".into(),
        description: "Synthetic saved workflow".into(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        steps: vec![
            WorkflowStep::Query {
                id: "source".into(),
                sql: sql.into(),
                connection: None,
                database: None,
                timeout_secs: Some(60),
                on_error: None,
            },
            WorkflowStep::Merge {
                id: "merged".into(),
                sources: vec![
                    MergeSource {
                        source: "steps.source.rows".into(),
                        columns: json!({"id":"id","name":"name","precise":"precise"})
                            .as_object()
                            .unwrap()
                            .clone(),
                        add: json!({"origin":"projected"}).as_object().unwrap().clone(),
                    },
                    MergeSource {
                        source: "steps.source.rows".into(),
                        columns: Map::new(),
                        add: json!({"origin":"whole"}).as_object().unwrap().clone(),
                    },
                ],
                columns: None,
                timeout_secs: Some(60),
                on_error: None,
            },
            WorkflowStep::Transform {
                id: "transformed".into(),
                from: "steps.merged.rows".into(),
                add_columns: vec![TransformColumn {
                    name: "score".into(),
                    expr: "id * 2".into(),
                }],
                filter: Some("id >= 2".into()),
                sort_by: Some("-score".into()),
                offset: Some(1),
                limit: Some(5),
                timeout_secs: Some(60),
                on_error: None,
            },
        ],
        blocks: Vec::new(),
        output: None,
        timeout_secs: Some(60),
        error_handling: None,
        schedule: None,
        visibility: WorkflowVisibility::User,
    };
    // The existing typed registry path is how legacy saved definitions reach
    // the runner, independently of the narrower visual/YAML editor create UI.
    futures_executor::block_on(
        adapter
            .workflows
            .save(&crate::dashboards::host_scope(), &definition),
    )
    .unwrap();
    let registry = dir.path().join("workflows.json");
    let registry_before = std::fs::read(&registry).unwrap();
    let db_before = std::fs::read(&path).unwrap();

    assert!(adapter.begin_job(AdapterJob::RunNativeWorkflowById {
        generation: 19,
        workflow_id: definition.id.clone(),
        scope: None,
        variables: Default::default(),
    }));
    let saved = poll_native_workflow_run(&mut adapter, 19).unwrap().unwrap();
    assert_eq!(saved.workflow_id, definition.id);
    assert!(saved.report.success, "{:?}", saved.report.error);
    assert_eq!(
        saved
            .report
            .steps
            .iter()
            .map(|step| (step.step_id.as_str(), step.step_type.as_str()))
            .collect::<Vec<_>>(),
        [
            ("source", "query"),
            ("merged", "merge"),
            ("transformed", "transform")
        ]
    );
    assert!(saved
        .report
        .steps
        .iter()
        .all(|step| step.status == StepStatus::Success));
    let source = saved.report.steps[0].result.as_ref().unwrap();
    let merged = saved.report.steps[1].result.as_ref().unwrap();
    let transformed = saved.report.steps[2].result.as_ref().unwrap();
    let expected_source: Vec<Value> = selected
        .iter()
        .map(|(id, name, precise)| json!({"id":id,"name":name,"precise":precise}))
        .collect();
    assert_eq!(source["rows"], Value::Array(expected_source.clone()));
    assert_eq!(saved.report.steps[0].sql_executed.as_deref(), Some(sql));
    let mut expected_merged = Vec::new();
    for origin in ["projected", "whole"] {
        for row in &expected_source {
            let mut row = row.clone();
            row["origin"] = json!(origin);
            expected_merged.push(row);
        }
    }
    assert_eq!(merged["rows"], Value::Array(expected_merged.clone()));
    assert_eq!(merged["rows_count"], 8);
    let expected_transformed: Vec<Value> = [
        (4, "projected"),
        (3, "whole"),
        (3, "projected"),
        (2, "whole"),
        (2, "projected"),
    ]
    .into_iter()
    .map(|(id, origin)| {
        let mut row = expected_merged
            .iter()
            .find(|row| row["id"] == id && row["origin"] == origin)
            .unwrap()
            .clone();
        row["score"] = json!((id * 2) as f64);
        row
    })
    .collect();
    assert_eq!(transformed["rows"], Value::Array(expected_transformed));
    assert_eq!(transformed["rows_count"], 5);
    assert_eq!(transformed["rows"][0]["precise"].as_i64(), Some(i64::MAX));
    assert!(transformed["rows"][4]["precise"].is_null());

    assert_eq!(read_all(), before);
    assert_eq!(read_selected(), selected);
    assert_eq!(std::fs::read(path).unwrap(), db_before);
    assert_eq!(std::fs::read(registry).unwrap(), registry_before);
    let history = adapter
        .get_native_workflow_history(saved.history_run_id.as_deref().unwrap())
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&history.result, &saved.report));
}
