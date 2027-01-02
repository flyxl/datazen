use super::*;
use datazen_ui_api::native_batch_export::{
    BatchExportMode, DataFormat, Job, Outcome, OutputMode, Relation, Request, Spec,
};

fn wait_export(job: Job) -> Outcome {
    job.result
        .recv_timeout(Duration::from_secs(45))
        .expect("the actual export worker terminates")
}

#[test]
#[ignore = "requires fresh DATAZEN_MYSQL_FIXTURE_CONFIG marker-validated loopback fixture and isolated file keyring"]
fn mysql_navigator_single_committed_export_preserves_live_scope() {
    let fixture: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            std::env::var_os("DATAZEN_MYSQL_FIXTURE_CONFIG").expect("explicit disposable fixture"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(fixture["host"], "127.0.0.1");
    assert_eq!(fixture["database"], "datazen_e2e");
    let port = u16::try_from(fixture["port"].as_u64().unwrap()).unwrap();
    assert_ne!(port, 0);
    let user = fixture["user"].as_str().unwrap();
    let password = fixture["password"].as_str().unwrap();
    let client = Path::new(fixture["client"].as_str().unwrap());
    assert!(client.is_absolute() && client.is_file());
    let sql = |statement: &str| {
        let answer = std::process::Command::new(client)
            .args([
                "--no-defaults",
                "--protocol=TCP",
                "--host=127.0.0.1",
                "--batch",
                "--skip-column-names",
            ])
            .arg(format!("--port={port}"))
            .arg(format!("--user={user}"))
            .args([
                "--database=datazen_e2e",
                "--connect-timeout=8",
                "-e",
                statement,
            ])
            .env("MYSQL_PWD", password)
            .output()
            .expect("disposable mysql client starts");
        assert!(answer.status.success(), "disposable fixture SQL failed");
        String::from_utf8(answer.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(
        sql("SELECT marker FROM rune_e2e_fixture"),
        "datazen-rune-disposable"
    );
    assert!(!sql("SELECT VERSION()").to_lowercase().contains("mariadb"));
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let single = format!("single_{suffix}");
    let compound = format!("compound_{suffix}");
    let side = format!("side_{suffix}");
    let reader = format!("r_{}", &suffix[..20]);
    let reader_password = uuid::Uuid::new_v4().simple().to_string();
    sql(&format!("CREATE TABLE {single}(payload VARCHAR(40), id INTEGER NOT NULL PRIMARY KEY) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4; INSERT INTO {single} VALUES ('base',7); CREATE TABLE {compound}(payload VARCHAR(40), tenant VARCHAR(40) NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4; INSERT INTO {compound} VALUES ('base-a','shared',7),('base-b','shared',8); CREATE TABLE {side}(id INTEGER PRIMARY KEY) ENGINE=InnoDB; CREATE USER '{reader}'@'127.0.0.1' IDENTIFIED BY '{reader_password}'; GRANT SELECT ON datazen_e2e.{single} TO '{reader}'@'127.0.0.1'; GRANT SELECT ON datazen_e2e.{compound} TO '{reader}'@'127.0.0.1';"));
    let snapshot = || {
        sql(&format!("SELECT payload,id FROM {single} ORDER BY id; SELECT payload,tenant,item FROM {compound} ORDER BY item; SELECT COUNT(*) FROM {side}"))
    };
    let before = snapshot();
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("connections.json");
    let mut config = sqlite_config("mysql-committed", Some("datazen_e2e".into()));
    config.database_type = "mysql".into();
    config.host = Some("127.0.0.1".into());
    config.port = Some(port);
    config.max_pool_size = 1;
    config.username = Some(reader.clone());
    config.password = Some(reader_password);
    config.read_only = true;
    let repository = Arc::new(crate::store::test_support::file_store(&store_path));
    let service = ConnectionService::new(repository.clone());
    let save = |config: datazen_driver_api::ConnectionConfig| {
        futures_executor::block_on(service.save(&crate::host_connection_scope(), config)).unwrap()
    };
    save(config.clone());
    let mut adapter = LiveAdapter::with_file_repository(repository, root.path());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: config.id.clone()
    }));
    let catalog = poll_open(&mut adapter).expect("real saved profile opens");
    let owner = adapter.native_navigator_objects_attachment().unwrap();
    assert!(
        !adapter.supports_verified_sql_update_export(),
        "ordinary live MySQL SQL UPDATE stays refused"
    );
    let schema_for = |name: &str| {
        catalog
            .databases
            .iter()
            .find(|db| db.name == "datazen_e2e")
            .unwrap()
            .schemas
            .iter()
            .find(|schema| schema.tables.iter().any(|table| table == name))
            .unwrap()
            .name
            .clone()
    };
    let relation = |name: &str| Relation {
        schema: schema_for(name),
        name: name.into(),
    };
    let target = |name: &str| datazen_ui_api::NativeStructureTarget {
        connection: owner.connection.clone(),
        session: owner.generation,
        database: "datazen_e2e".into(),
        schema: schema_for(name),
        table: name.into(),
    };
    let request = |table: &str, cols: &[&str], format: DataFormat, name: &str| Request {
        spec: Spec {
            owner: owner.clone(),
            database: "datazen_e2e".into(),
            tables: vec![relation(table)],
            columns: Some(cols.iter().map(|name| name.to_string()).collect()),
            mode: BatchExportMode::DataOnly,
            format,
            output: OutputMode::Single,
        },
        path: root.path().join(name),
    };
    for name in [&single, &compound] {
        assert!(
            adapter.supports_committed_snapshot_table_export(&target(name)),
            "genuine attach-time capability for selected persistent table"
        );
    }
    let live = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::SqlUpdate,
        "live.sql",
    );
    assert!(matches!(
        wait_export(adapter.begin_native_batch_export(live).unwrap()),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("live.sql").exists());
    let csv = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::Csv,
        "ordinary.csv",
    );
    assert!(matches!(
        wait_export(adapter.begin_native_batch_export(csv).unwrap()),
        Outcome::Saved
    ));
    let actual_csv = std::fs::read_to_string(root.path().join("ordinary.csv")).unwrap();
    assert!(actual_csv.contains("base-a") && actual_csv.contains("base-b"));
    let invalid = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::Csv,
        "wrong.csv",
    );
    assert!(adapter
        .begin_committed_native_table_export(invalid)
        .is_err());
    let partial = request(
        &compound,
        &["payload", "item"],
        DataFormat::SqlUpdate,
        "partial.sql",
    );
    assert!(matches!(
        wait_export(
            adapter
                .begin_committed_native_table_export(partial)
                .unwrap()
        ),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("partial.sql").exists());
    for (name, columns, file, expected) in [
        (&single,vec!["payload","id"],"single.sql",vec![format!("UPDATE `{single}` SET `payload` = CONVERT(X'62617365' USING utf8mb4) WHERE `id` = 7;")]),
        (&compound,vec!["payload","tenant","item"],"compound.sql",vec![
            format!("UPDATE `{compound}` SET `payload` = CONVERT(X'626173652d61' USING utf8mb4) WHERE `tenant` = CONVERT(X'736861726564' USING utf8mb4) AND `item` = 7;"),
            format!("UPDATE `{compound}` SET `payload` = CONVERT(X'626173652d62' USING utf8mb4) WHERE `tenant` = CONVERT(X'736861726564' USING utf8mb4) AND `item` = 8;"),
        ]),
    ] {
        let result = wait_export(adapter.begin_committed_native_table_export(request(name,&columns,DataFormat::SqlUpdate,file)).unwrap());
        match result { Outcome::Saved => (), Outcome::Failed(reason) => panic!("verified committed export refused: {reason}"), Outcome::Aborted => panic!("unexpected cancel") }
        let body = std::fs::read_to_string(root.path().join(file)).unwrap();
        let mut updates = body.lines().filter(|line|line.starts_with("UPDATE ")).collect::<Vec<_>>();
        updates.sort_unstable();
        let mut expected_refs = expected.iter().map(String::as_str).collect::<Vec<_>>();
        expected_refs.sort_unstable();
        assert_eq!(updates,expected_refs,"generated SQL is inspected, never executed");
    }
    let collision_path = root.path().join("existing.sql");
    std::fs::write(&collision_path, b"older file").unwrap();
    let collision = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::SqlUpdate,
        "existing.sql",
    );
    assert!(matches!(
        wait_export(
            adapter
                .begin_committed_native_table_export(collision)
                .unwrap()
        ),
        Outcome::Failed(_)
    ));
    assert_eq!(std::fs::read(collision_path).unwrap(), b"older file");
    let mut stale = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::SqlUpdate,
        "stale.sql",
    );
    stale.spec.owner.generation = stale.spec.owner.generation.wrapping_add(1);
    assert!(adapter.begin_committed_native_table_export(stale).is_err());
    config.read_only = false;
    save(config.clone());
    let changed = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::SqlUpdate,
        "changed.sql",
    );
    assert!(matches!(
        wait_export(
            adapter
                .begin_committed_native_table_export(changed)
                .unwrap()
        ),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("changed.sql").exists());
    assert_eq!(snapshot(), before, "persistent rows are unchanged");

    config.username = Some(user.into());
    config.password = Some(password.into());
    save(config.clone());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: config.id.clone()
    }));
    poll_open(&mut adapter).expect("actual administrative fixture opens");
    let new_owner = adapter.native_navigator_objects_attachment().unwrap();
    let (driver, handle) = {
        let live = adapter.session.lock().unwrap();
        (live.driver.clone().unwrap(), live.handle.clone().unwrap())
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let read = |query: &str| rt.block_on(driver.query(&handle, query)).unwrap().rows;
    let execute = |query: &str| {
        assert!(
            rt.block_on(driver.execute(&handle, query)).is_ok(),
            "fixture statement failed"
        );
    };
    let identity = read("SELECT CONNECTION_ID()");
    execute(&format!("CREATE TEMPORARY TABLE {compound}(payload VARCHAR(40),tenant VARCHAR(40) NOT NULL,item INTEGER NOT NULL,PRIMARY KEY(tenant,item)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"));
    execute(&format!(
        "INSERT INTO {compound} VALUES ('temp-a','shared',7),('temp-b','shared',8)"
    ));
    execute("START TRANSACTION");
    execute(&format!("INSERT INTO {side} VALUES(99)"));
    let temp_before = read(&format!(
        "SELECT payload,tenant,item FROM {compound} ORDER BY item"
    ));
    assert_eq!(
        read(&format!("SELECT COUNT(*) FROM {side}"))[0][0],
        Some(datazen_driver_api::Value::Integer(1))
    );
    assert_eq!(snapshot(), before);
    let mut temp_job = request(
        &compound,
        &["payload", "tenant", "item"],
        DataFormat::SqlUpdate,
        "persistent-not-temp.sql",
    );
    temp_job.spec.owner = new_owner;
    match wait_export(
        adapter
            .begin_committed_native_table_export(temp_job)
            .unwrap(),
    ) {
        Outcome::Saved => (),
        Outcome::Failed(reason) => panic!("explicit persistent export refused: {reason}"),
        Outcome::Aborted => panic!("unexpected cancel"),
    }
    let updates = |file| {
        let body = std::fs::read_to_string(root.path().join(file)).unwrap();
        assert!(body.contains("COMMIT;"));
        let mut statements = body
            .lines()
            .filter(|row| row.starts_with("UPDATE "))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        statements.sort_unstable();
        statements
    };
    assert_eq!(updates("persistent-not-temp.sql"), updates("compound.sql"));
    assert_eq!(read("SELECT CONNECTION_ID()"), identity);
    assert_eq!(
        read(&format!(
            "SELECT payload,tenant,item FROM {compound} ORDER BY item"
        )),
        temp_before
    );
    assert_eq!(
        read(&format!("SELECT COUNT(*) FROM {side}"))[0][0],
        Some(datazen_driver_api::Value::Integer(1))
    );
    assert_eq!(
        snapshot(),
        before,
        "explicit committed snapshot never committed user's live work"
    );
    execute("ROLLBACK");
    execute(&format!("DROP TEMPORARY TABLE {compound}"));
    assert_eq!(snapshot(), before);
    drop(adapter);
    sql(&format!(
        "DROP TABLE {single},{compound},{side}; DROP USER '{reader}'@'127.0.0.1';"
    ));
}
