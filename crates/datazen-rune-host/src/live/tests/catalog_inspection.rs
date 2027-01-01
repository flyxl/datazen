use super::*;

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
    // A batch preserves the exact request order and refuses only the invalid
    // identities. The old single-row API is still the same checked operation.
    let wrong_db = datazen_ui_api::native_er_catalog::Identity {
        database: "not-main".into(),
        ..rows[1].relation.clone()
    };
    let wrong_physical_schema = datazen_ui_api::native_er_catalog::Identity {
        schema: Some("not-the-physical-schema".into()),
        ..rows[1].relation.clone()
    };
    let missing = datazen_ui_api::native_er_catalog::Identity {
        table: "not-a-table".into(),
        ..rows[1].relation.clone()
    };
    let identities = [
        &rows[1].relation,
        &wrong_physical_schema,
        &rows[0].relation,
        &wrong_db,
        &missing,
        &rows[2].relation,
    ];
    let targets = adapter
        .native_er_table_targets(
            &request.attachment,
            &request.database,
            &request.display_schema,
            &identities,
        )
        .expect("the current live attachment can project table targets");
    assert_eq!(
        targets
            .iter()
            .map(|target| target.as_ref().map(|t| t.table.as_str()))
            .collect::<Vec<_>>(),
        vec![
            Some("orders"),
            None,
            Some("events"),
            None,
            None,
            Some("users")
        ]
    );
    for (identity, target) in identities.iter().zip(&targets) {
        assert_eq!(
            adapter.native_er_table_target(
                &request.attachment,
                &request.database,
                &request.display_schema,
                identity,
            ),
            target.clone()
        );
        if let Some(target) = target {
            assert_eq!(target.connection, request.attachment.connection);
            assert_eq!(target.session, request.attachment.generation);
            assert_eq!(target.database, request.database);
            assert_eq!(target.schema, request.display_schema);
        }
    }
    let mut wrong_owner = request.attachment.clone();
    wrong_owner.attachment_token.push_str("-wrong");
    assert!(adapter
        .native_er_table_targets(
            &wrong_owner,
            &request.database,
            &request.display_schema,
            &identities,
        )
        .is_none());
    assert_eq!(
        adapter.native_er_table_targets(
            &request.attachment,
            &request.database,
            "not-the-display-schema",
            &[&rows[0].relation],
        ),
        Some(vec![None])
    );
    assert_eq!(
        adapter.native_er_table_targets(
            &request.attachment,
            "not-main",
            &request.display_schema,
            &[&rows[0].relation],
        ),
        Some(vec![None])
    );
    assert!(adapter
        .native_er_table_targets(
            &request.attachment,
            &request.database,
            &request.display_schema,
            &vec![&rows[0].relation; 513],
        )
        .is_none());
    assert!(adapter.schemas.lock().unwrap().is_empty());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: "live".into()
    }));
    poll_open(&mut adapter).unwrap();
    assert!(adapter
        .native_er_table_targets(
            &request.attachment,
            &request.database,
            &request.display_schema,
            &identities,
        )
        .is_none());
    assert!(adapter
        .native_er_table_target(
            &request.attachment,
            &request.database,
            &request.display_schema,
            &rows[1].relation,
        )
        .is_none());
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
