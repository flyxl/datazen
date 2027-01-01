use super::*;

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
        session.catalog_databases = vec![target.database.clone()];
        session.query_database_owner = Some(target.clone());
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
fn shared_catalog_membership_does_not_replace_exact_query_owner() {
    let root = tempfile::tempdir().unwrap();
    let adapter = opened_sqlite_adapter(root.path(), "owner.sqlite", true);
    let active = adapter.native_from_catalog_target().unwrap();
    let alternate = datazen_ui_api::NativeQueryDatabase {
        database: "observed-alternate".into(),
        ..active.clone()
    };
    let unknown = datazen_ui_api::NativeQueryDatabase {
        database: "not-observed".into(),
        ..active.clone()
    };
    let foreign = datazen_ui_api::NativeQueryDatabase {
        connection_id: "different-profile".into(),
        ..alternate.clone()
    };
    let mut live = adapter.session.lock().unwrap();
    live.catalog_databases = vec![active.database.clone(), alternate.database.clone()];
    assert!(live.query_database_owner.is_none());
    assert!(live.allows_editor_query_database(&active));
    assert!(!live.allows_editor_query_database(&alternate));

    // Simulate the already-admitted PostgreSQL scope without enabling it on
    // stock SQLite. The shared catalog still requires the exact query owner.
    live.query_database_owner = Some(active.clone());
    assert!(live.allows_query_database(&active));
    assert!(live.allows_query_database(&alternate));
    assert!(!live.allows_editor_query_database(&unknown));
    assert!(!live.allows_editor_query_database(&foreign));
    live.query_database_owner = Some(foreign);
    assert!(!live.allows_editor_query_database(&active));
    assert!(!live.allows_query_database(&alternate));
}
