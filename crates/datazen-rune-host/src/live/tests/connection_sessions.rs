use super::*;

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
        &[crate::live::native_driver_settings::admitted_contribution("redis").unwrap()]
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
