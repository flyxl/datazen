use super::*;
use crate::store::test_support::sqlite_config;
use datazen::export::TableDataSource;
use datazen_driver_api::Value;

fn item(name: &str) -> TableExportInput {
    TableExportInput {
        table_name: name.into(),
        schema: None,
        columns: vec!["payload".into(), "tenant".into(), "item".into()],
        ddl: None,
        primary_key: None,
        source: TableDataSource::Table,
    }
}

fn updates(script: &str) -> Vec<&str> {
    let mut lines = script
        .lines()
        .filter(|line| line.starts_with("UPDATE "))
        .collect::<Vec<_>>();
    lines.sort_unstable();
    lines
}

#[tokio::test]
async fn sqlite_generated_update_reads_main_not_same_header_temp_and_refuses_null_tuple() {
    let root = tempfile::tempdir().expect("isolated export fixture");
    let db = root.path().join("source.sqlite");
    std::fs::File::create(&db).unwrap();
    let registry = crate::live::host_registry();
    let driver = registry
        .get(&"sqlite".into())
        .await
        .expect("linked SQLite driver");
    let config = sqlite_config("strict-sql-update", Some(db.to_string_lossy().into_owned()));
    let handle = driver
        .connect(&config)
        .await
        .ok()
        .expect("isolated SQLite opens");
    for statement in [
        "CREATE TABLE main.export_rows(payload TEXT, tenant TEXT NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item))",
        "INSERT INTO main.export_rows VALUES ('main-a','shared',7),('main-b','shared',8)",
        "CREATE TABLE main.empty_rows(payload TEXT, tenant TEXT NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item))",
        "CREATE TABLE main.boolean_keys(payload TEXT, k BOOLEAN PRIMARY KEY)",
        "INSERT INTO main.boolean_keys VALUES ('one',1),('two',2),('large',9007199254740993)",
        "CREATE TABLE main.storage_keys(payload TEXT, k BLOB PRIMARY KEY)",
        "CREATE TABLE main.collation_mismatch(payload TEXT, k TEXT COLLATE NOCASE NOT NULL, PRIMARY KEY(k COLLATE BINARY))",
        "INSERT INTO main.collation_mismatch VALUES ('lower','a'),('upper','A')",
        "CREATE TABLE main.collation_match(payload BLOB, k TEXT COLLATE NOCASE PRIMARY KEY)",
        "INSERT INTO main.collation_match VALUES (1.0,'a'),(2.0,'b')",

        "INSERT INTO main.storage_keys VALUES ('int',1),('text','1'),('blob',X'31')",

        "CREATE TEMP TABLE export_rows(payload TEXT, tenant TEXT NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item))",
        "INSERT INTO temp.export_rows VALUES ('temp-decoy-a','shared',7),('temp-decoy-b','shared',8)",
        "CREATE TABLE main.null_keys(payload TEXT, tenant TEXT, item INTEGER, PRIMARY KEY(tenant,item))",
        "INSERT INTO main.null_keys VALUES ('valid-a','shared',7),('ghost-a','shared',NULL),('ghost-b','shared',NULL),('valid-b','shared',8)",
    ] {
        assert!(driver.execute(&handle, statement).await.is_ok(), "disposable fixture DDL/DML failed");
    }
    let bare = driver
        .query(&handle, "SELECT payload,tenant,item FROM export_rows")
        .await
        .unwrap();
    assert_eq!(bare.rows.len(), 2);
    assert!(bare.rows.iter().all(|row| matches!(row.first(), Some(Some(Value::String(text))) if text.starts_with("temp-decoy"))));
    let main_rows = driver
        .query(
            &handle,
            "SELECT payload,tenant,item FROM main.export_rows ORDER BY item",
        )
        .await
        .unwrap()
        .rows;
    let null_rows = driver
        .query(
            &handle,
            "SELECT payload,tenant,item FROM main.null_keys ORDER BY payload",
        )
        .await
        .unwrap()
        .rows;
    assert_eq!(main_rows.len(), 2);
    assert_eq!(null_rows.len(), 4);
    assert!(null_rows.iter().all(|row| row.len() == 3));
    assert_eq!(
        null_rows
            .iter()
            .filter(|row| matches!(&row[2], None | Some(Value::Null)))
            .count(),
        2
    );
    let before = std::fs::read(&db).unwrap();
    let source = Source::new(driver.clone(), handle.clone(), CancelToken::new());
    let target = TableTarget {
        database: "main".into(),
        schema: None,
    };
    let path = root.path().join("main-generated.sql");
    let staged = source
        .stage_table(
            target.clone(),
            item("export_rows"),
            DataFormat::SqlUpdate,
            &path,
            None,
            false,
        )
        .await
        .expect("exact main SQL script stages");
    assert_eq!(staged.rows, 2);
    assert!(!path.exists(), "staging is not publication");
    let script = std::fs::read_to_string(staged.file.path()).unwrap();
    assert_eq!(updates(&script), vec![
        "UPDATE \"export_rows\" SET \"payload\" = CAST(X'6d61696e2d61' AS TEXT) WHERE \"tenant\" = CAST(X'736861726564' AS TEXT) AND \"item\" = 7;",
        "UPDATE \"export_rows\" SET \"payload\" = CAST(X'6d61696e2d62' AS TEXT) WHERE \"tenant\" = CAST(X'736861726564' AS TEXT) AND \"item\" = 8;",
    ]);
    drop(staged); // never execute or publish this diagnostic script
    assert!(!path.exists());
    let exact_target = SqlTarget::new(Some("main"), None);
    let input = item("export_rows");
    let proven = source
        .verified_sql_update_source(&handle.id, &input, exact_target)
        .await
        .unwrap();
    let sql = "SELECT \"payload\",\"tenant\",\"item\" FROM \"main\".\"export_rows\" ORDER BY \"tenant\",\"item\" LIMIT 2";
    let exact = driver
        .inline_table_query()
        .unwrap()
        .query_table_at(&handle, sql, exact_target)
        .await
        .unwrap()
        .results
        .remove(0)
        .rows;
    let wrong = driver
        .inline_table_query()
        .unwrap()
        .query_table_at(
            &handle,
            "SELECT payload,tenant,item FROM export_rows ORDER BY tenant,item LIMIT 2",
            exact_target,
        )
        .await
        .unwrap()
        .results
        .remove(0)
        .rows;
    for (retained, valid) in [(&exact, true), (&wrong, false)] {
        let result = export::format_verified_loaded_update(
            &source,
            &handle.id,
            export::VerifiedLoadedUpdate {
                target: exact_target,
                schema: &proven.schema,
                sql,
                requested_columns: &input.columns,
                selected_ordinals: &[1],
                retained_rows: retained,
                page_size: 2,
            },
            &CancelToken::new(),
        )
        .await;
        if valid {
            let text =
                String::from_utf8(result.expect("actual exact loaded compound row")).unwrap();
            assert_eq!(updates(&text).len(), 1);
            assert!(text.contains("AND \"item\" = 8;"));
        } else {
            assert!(
                result.is_err(),
                "same-header TEMP rows are not verified main rows"
            );
        }
    }
    for (table, predicates) in [
        (
            "boolean_keys",
            vec!["\"k\" = 1;", "\"k\" = 2;", "\"k\" = 9007199254740993;"],
        ),
        (
            "storage_keys",
            vec![
                "\"k\" = 1;",
                "\"k\" = CAST(X'31' AS TEXT);",
                "\"k\" = X'31';",
            ],
        ),
    ] {
        let mut input = item(table);
        input.columns = vec!["payload".into(), "k".into()];
        let path = root.path().join(format!("{table}.sql"));
        let staged = source
            .stage_table(
                target.clone(),
                input,
                DataFormat::SqlUpdate,
                &path,
                None,
                false,
            )
            .await
            .expect("exact SQLite runtime storage classes");
        let content = std::fs::read_to_string(staged.file.path()).unwrap();
        assert_eq!(staged.rows, 3);
        assert_eq!(updates(&content).len(), 3);
        for predicate in predicates {
            assert_eq!(
                updates(&content)
                    .iter()
                    .filter(|line| line.ends_with(predicate))
                    .count(),
                1,
                "distinct actual key"
            );
        }
        assert!(!path.exists());
    }
    for name in ["collation_mismatch", "collation_match"] {
        let mut input = item(name);
        input.columns = vec!["payload".into(), "k".into()];
        let path = root.path().join(format!("{name}.sql"));
        let result = source
            .stage_table(
                target.clone(),
                input,
                DataFormat::SqlUpdate,
                &path,
                None,
                false,
            )
            .await;
        if name == "collation_mismatch" {
            assert!(
                result.is_err(),
                "column equality could match both distinct PKs"
            );
        } else {
            let staged = result.expect("matching built-in key collation");
            let text = std::fs::read_to_string(staged.file.path()).unwrap();
            assert!(
                text.contains("SET \"payload\" = 1.0") && text.contains("SET \"payload\" = 2.0")
            );
            assert_eq!(staged.rows, 2);
        }
        assert!(!path.exists());
    }
    assert!(driver.execute(&handle, "BEGIN").await.is_ok());
    let active_path = root.path().join("active-transaction.sql");
    assert!(source
        .stage_table(
            target.clone(),
            item("export_rows"),
            DataFormat::SqlUpdate,
            &active_path,
            None,
            false
        )
        .await
        .is_err());
    assert!(!active_path.exists());
    assert!(
        driver.execute(&handle, "ROLLBACK").await.is_ok(),
        "export must not end the existing transaction"
    );
    let mut filtered = item("export_rows");
    filtered.source = TableDataSource::Sql {
        sql: "SELECT \"payload\",\"tenant\",\"item\" FROM \"main\".\"export_rows\" WHERE \"item\" = -1".into(),
    };
    for (name, input) in [("empty", item("empty_rows")), ("zero-filter", filtered)] {
        let path = root.path().join(format!("{name}.sql"));
        let staged = source
            .stage_table(
                target.clone(),
                input,
                DataFormat::SqlUpdate,
                &path,
                None,
                false,
            )
            .await
            .expect("verified empty SELECT emits actual header");
        assert_eq!(staged.rows, 0);
        let script = std::fs::read_to_string(staged.file.path()).unwrap();
        assert!(updates(&script).is_empty());
        assert!(script.contains("BEGIN") && script.contains("COMMIT"));
        drop(staged);
        assert!(!path.exists());
    }
    let entries = || {
        let mut names = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| {
                !matches!(
                    name.to_str(),
                    Some(
                        "source.sqlite"
                            | "source.sqlite-wal"
                            | "source.sqlite-shm"
                            | "source.sqlite-journal"
                    )
                )
            })
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    let original_entries = entries();
    let path = root.path().join("nullable-generated.sql");
    let error = source
        .stage_table(
            target,
            item("null_keys"),
            DataFormat::SqlUpdate,
            &path,
            None,
            false,
        )
        .await
        .err()
        .expect("NULL tuple refuses");
    assert!(
        matches!(error, ExportError::Validation(ref text) if text.contains("non-NULL primary-key")),
        "{error:?}"
    );
    assert!(!path.exists());
    assert_eq!(
        entries(),
        original_entries,
        "no usable partial staging artifact remains"
    );
    assert_eq!(std::fs::read(&db).unwrap(), before);
    let mut independent = config.clone();
    independent.id = "strict-sql-update-independent".into();
    independent.read_only = true;
    let reader = driver
        .connect(&independent)
        .await
        .ok()
        .expect("isolated independent SQLite reader");
    assert_ne!(reader.id, handle.id);
    assert_eq!(
        driver
            .query(
                &reader,
                "SELECT payload,tenant,item FROM main.export_rows ORDER BY item"
            )
            .await
            .unwrap()
            .rows,
        main_rows
    );
    assert_eq!(
        driver
            .query(
                &reader,
                "SELECT payload,tenant,item FROM main.null_keys ORDER BY payload"
            )
            .await
            .unwrap()
            .rows,
        null_rows
    );
    assert!(driver.disconnect(reader).await.is_ok());
    assert!(driver.disconnect(handle).await.is_ok());
}

#[tokio::test]
#[ignore = "requires fresh DATAZEN_PG_FIXTURE_CONFIG marker-validated loopback fixture"]
async fn postgres_generated_update_uses_exact_schema_not_same_header_decoy() {
    let fixture_path =
        std::env::var_os("DATAZEN_PG_FIXTURE_CONFIG").expect("explicit disposable fixture");
    let fixture: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture_path).unwrap()).unwrap();
    assert_eq!(fixture["host"], "127.0.0.1");
    assert_eq!(fixture["database"], "datazen_e2e");
    let port = u16::try_from(fixture["port"].as_u64().unwrap()).unwrap();
    assert_ne!(port, 0);
    let user = fixture["user"].as_str().unwrap();
    let password = fixture["password"].as_str().unwrap();
    let client = std::path::Path::new(fixture["client"].as_str().unwrap());
    assert!(client.is_absolute() && client.is_file());
    let sql = |statement: &str| {
        let result = std::process::Command::new(client)
            .args([
                "-X",
                "-qAt",
                "-w",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                "127.0.0.1",
                "-p",
            ])
            .arg(port.to_string())
            .args(["-U", user, "-d", "datazen_e2e", "-c"])
            .arg(format!("SET statement_timeout='8s'; {statement}"))
            .env("PGPASSWORD", password)
            .env("PGCONNECT_TIMEOUT", "8")
            .output()
            .expect("isolated psql starts");
        assert!(
            result.status.success(),
            "isolated psql failed (no connection diagnostics emitted)"
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(
        sql("SELECT marker FROM public.rune_e2e_fixture;"),
        "datazen-rune-disposable"
    );
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let selected = format!("export_src_{suffix}");
    let decoy = format!("export_decoy_{suffix}");
    sql(&format!("CREATE SCHEMA {selected}; CREATE SCHEMA {decoy};
        CREATE TABLE {selected}.export_rows(payload TEXT, tenant TEXT NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item));
        INSERT INTO {selected}.export_rows VALUES ('selected-a','shared',7),('selected-b','shared',8);
        CREATE TABLE {decoy}.export_rows(payload TEXT, tenant TEXT, item INTEGER);
        INSERT INTO {decoy}.export_rows VALUES ('decoy-a','shared',7),('decoy-b','shared',7);
        CREATE TABLE {selected}.included_key(id INTEGER NOT NULL, payload TEXT, PRIMARY KEY(id) INCLUDE(payload));
        CREATE TABLE {selected}.jsonb_keys(payload TEXT, k JSONB PRIMARY KEY);
        INSERT INTO {selected}.jsonb_keys VALUES ('precise-a','{{\"n\":1.00000000000000000000000001}}'),('precise-b','{{\"n\":1.00000000000000000000000002}}'),('decoy','{{\"n\":1}}');
        CREATE TABLE {selected}.deferrable_key(id INTEGER PRIMARY KEY DEFERRABLE INITIALLY DEFERRED, payload TEXT);
        INSERT INTO {selected}.deferrable_key VALUES (7,'unchanged');
        CREATE TABLE {selected}.\"MixedCase\"(id INTEGER PRIMARY KEY,payload TEXT);
        CREATE TABLE {selected}.mixedcase(id INTEGER PRIMARY KEY,payload TEXT);
        INSERT INTO {selected}.\"MixedCase\" VALUES (1,'exact');
        INSERT INTO {selected}.mixedcase VALUES (9,'decoy');
        INSERT INTO {selected}.included_key VALUES (7,'only-payload');
        CREATE TABLE {selected}.inherited_parent(payload TEXT, tenant TEXT NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item));
        CREATE TABLE {selected}.inherited_child() INHERITS ({selected}.inherited_parent);
        INSERT INTO {selected}.inherited_parent VALUES ('parent','shared',7);
        INSERT INTO {selected}.inherited_child VALUES ('child','shared',7);"));
    let snapshot = |schema: &str| {
        sql(&format!(
            "SELECT payload,tenant,item FROM {schema}.export_rows ORDER BY payload;"
        ))
    };
    let selected_before = snapshot(&selected);
    let decoy_before = snapshot(&decoy);
    let inherited_snapshot = || {
        sql(&format!(
            "SELECT payload,tenant,item FROM {selected}.inherited_parent ORDER BY payload;"
        ))
    };
    let inherited_before = inherited_snapshot();
    assert_eq!(
        inherited_before.lines().count(),
        2,
        "parent and inherited child share one key tuple"
    );
    let mut config = sqlite_config("strict-pg-sql-update", Some("datazen_e2e".into()));
    config.database_type = "postgresql".into();
    config.host = Some("127.0.0.1".into());
    config.port = Some(port);
    config.username = Some(user.to_owned());
    config.password = Some(password.to_owned());
    config.schema = Some(decoy.clone()); // different default, same bare relation name
    config.read_only = true;
    let registry = crate::live::host_registry();
    let driver = registry
        .get(&"postgresql".into())
        .await
        .expect("linked PostgreSQL driver");
    let handle = driver
        .connect(&config)
        .await
        .ok()
        .expect("isolated marker-validated PostgreSQL opens");
    let source = Source::new(driver.clone(), handle.clone(), CancelToken::new());
    let target = TableTarget {
        database: "datazen_e2e".into(),
        schema: Some(selected.clone()),
    };
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("selected-generated.sql");
    let staged = source
        .stage_table(
            target.clone(),
            item("export_rows"),
            DataFormat::SqlUpdate,
            &path,
            None,
            false,
        )
        .await
        .expect("exact selected schema stages");
    assert_eq!(staged.rows, 2);
    let script = std::fs::read_to_string(staged.file.path()).unwrap();
    assert_eq!(updates(&script), vec![
        "UPDATE \"export_rows\" SET \"payload\" = $datazen$selected-a$datazen$ WHERE \"tenant\" = $datazen$shared$datazen$ AND \"item\" = 7;",
        "UPDATE \"export_rows\" SET \"payload\" = $datazen$selected-b$datazen$ WHERE \"tenant\" = $datazen$shared$datazen$ AND \"item\" = 8;",
    ]);
    drop(staged); // inspection only; generated UPDATE never executed
    assert!(!path.exists());
    assert_eq!(snapshot(&selected), selected_before);
    assert_eq!(snapshot(&decoy), decoy_before);
    let exact_target = SqlTarget::new(Some("datazen_e2e"), Some(&selected));
    let input = item("export_rows");
    let proof = source
        .verified_sql_update_source(&handle.id, &input, exact_target)
        .await
        .unwrap();
    let selected_sql = format!("SELECT \"payload\",\"tenant\",\"item\" FROM \"{selected}\".\"export_rows\" ORDER BY \"tenant\",\"item\" LIMIT 2");
    let selected_rows = driver
        .inline_table_query()
        .unwrap()
        .query_table_at(&handle, &selected_sql, exact_target)
        .await
        .unwrap()
        .results
        .remove(0)
        .rows;
    let body = export::format_verified_loaded_update(
        &source,
        &handle.id,
        export::VerifiedLoadedUpdate {
            target: exact_target,
            schema: &proof.schema,
            sql: &selected_sql,
            requested_columns: &input.columns,
            selected_ordinals: &[1],
            retained_rows: &selected_rows,
            page_size: 2,
        },
        &CancelToken::new(),
    )
    .await
    .expect("verified actual PG bounded compound row");
    let body = String::from_utf8(body).unwrap();
    assert_eq!(updates(&body).len(), 1);
    assert!(body.contains("$datazen$selected-b$datazen$") && body.contains("AND \"item\" = 8;"));
    assert_eq!(snapshot(&selected), selected_before);
    let included_before = sql(&format!(
        "SELECT id,payload FROM {selected}.included_key ORDER BY id;"
    ));
    let include_path = root.path().join("included-generated.sql");
    let mut included = item("included_key");
    included.columns = vec!["payload".into(), "id".into()];
    let staged = source
        .stage_table(
            target.clone(),
            included,
            DataFormat::SqlUpdate,
            &include_path,
            None,
            false,
        )
        .await
        .expect("INCLUDE is not part of a primary key");
    assert_eq!(staged.rows, 1);
    assert_eq!(updates(&std::fs::read_to_string(staged.file.path()).unwrap()), vec!["UPDATE \"included_key\" SET \"payload\" = $datazen$only-payload$datazen$ WHERE \"id\" = 7;"]);
    drop(staged);
    assert!(!include_path.exists());
    assert_eq!(
        sql(&format!(
            "SELECT id,payload FROM {selected}.included_key ORDER BY id;"
        )),
        included_before
    );
    for (name, expected) in [("MixedCase", Some("exact")), ("deferrable_key", None)] {
        let mut input = item(name);
        input.columns = vec!["payload".into(), "id".into()];
        let path = root.path().join(format!("{name}.sql"));
        let result = source
            .stage_table(
                target.clone(),
                input,
                DataFormat::SqlUpdate,
                &path,
                None,
                false,
            )
            .await;
        match expected {
            Some(value) => {
                let staged = result.expect("exact quoted physical table");
                let text = std::fs::read_to_string(staged.file.path()).unwrap();
                assert!(text.contains(value) && !text.contains("decoy"));
            }
            None => assert!(
                result.is_err(),
                "deferred constraint cannot prove an immediate unique key"
            ),
        }
        assert!(!path.exists());
    }
    for sql_text in [
        format!("SELECT \"payload\", \"id\" FROM \"{selected}\".MixedCase"),
        format!("SELECT \"payload\", id AS \"id\" FROM \"{selected}\".\"MixedCase\""),
    ] {
        let mut input = item("MixedCase");
        input.columns = vec!["payload".into(), "id".into()];
        input.source = TableDataSource::Sql { sql: sql_text };
        let path = root.path().join("ambiguous-quote.sql");
        assert!(source
            .stage_table(
                target.clone(),
                input,
                DataFormat::SqlUpdate,
                &path,
                None,
                false
            )
            .await
            .is_err());
        assert!(!path.exists());
    }
    assert_eq!(
        sql(&format!("SELECT id,payload FROM {selected}.\"MixedCase\"")),
        "1|exact"
    );
    assert_eq!(
        sql(&format!("SELECT id,payload FROM {selected}.mixedcase")),
        "9|decoy"
    );
    assert_eq!(
        sql(&format!("SELECT id,payload FROM {selected}.deferrable_key")),
        "7|unchanged"
    );
    let mut jsonb = item("jsonb_keys");
    jsonb.columns = vec!["payload".into(), "k".into()];
    let before_jsonb = sql(&format!(
        "SELECT payload,k::text FROM {selected}.jsonb_keys ORDER BY payload;"
    ));
    let path = root.path().join("jsonb.sql");
    let staged = source
        .stage_table(
            target.clone(),
            jsonb,
            DataFormat::SqlUpdate,
            &path,
            None,
            false,
        )
        .await
        .expect("exact raw JSONB key text");
    let body = std::fs::read_to_string(staged.file.path()).unwrap();
    assert_eq!(updates(&body).len(), 3);
    assert_eq!(
        updates(&body)
            .iter()
            .filter(|line| line.contains("1.00000000000000000000000001"))
            .count(),
        1
    );
    assert_eq!(
        updates(&body)
            .iter()
            .filter(|line| line.contains("1.00000000000000000000000002"))
            .count(),
        1
    );
    drop(staged);
    assert!(!path.exists());
    assert_eq!(
        sql(&format!(
            "SELECT payload,k::text FROM {selected}.jsonb_keys ORDER BY payload;"
        )),
        before_jsonb
    );
    let unstable = root.path().join("inherited-generated.sql");
    let error = source
        .stage_table(
            target,
            item("inherited_parent"),
            DataFormat::SqlUpdate,
            &unstable,
            None,
            false,
        )
        .await
        .err()
        .expect("inherited key is not a verified unique physical tuple");
    assert!(
        matches!(error, ExportError::Validation(ref msg) if msg.contains("verified stable table")),
        "{error:?}"
    );
    assert!(!unstable.exists());
    assert_eq!(inherited_snapshot(), inherited_before);
    assert!(driver.disconnect(handle).await.is_ok());
    sql(&format!(
        "DROP SCHEMA {selected} CASCADE; DROP SCHEMA {decoy} CASCADE;"
    ));
}

#[tokio::test]
#[ignore = "requires fresh DATAZEN_MYSQL_FIXTURE_CONFIG marker-validated loopback fixture"]
async fn mysql_generated_update_refuses_unproven_session_and_preserves_other_exports() {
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
    let client = std::path::Path::new(fixture["client"].as_str().unwrap());
    assert!(client.is_absolute() && client.is_file());
    let sql = |statement: &str| {
        let result = std::process::Command::new(client)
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
            .expect("isolated mysql starts");
        assert!(
            result.status.success(),
            "isolated mysql failed (no connection diagnostics emitted)"
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(
        sql("SELECT marker FROM rune_e2e_fixture"),
        "datazen-rune-disposable"
    );
    assert!(!sql("SELECT VERSION()").to_lowercase().contains("mariadb"));
    let table = format!("export_rows_{}", uuid::Uuid::new_v4().simple());
    sql(&format!("CREATE TABLE `{table}`(payload TEXT, tenant VARCHAR(40) NOT NULL, item INTEGER NOT NULL, PRIMARY KEY (tenant,item)) ENGINE=InnoDB; INSERT INTO `{table}` VALUES ('real-a','shared',7),('real-b','shared',8)"));
    let snapshot = || {
        sql(&format!(
            "SELECT payload,tenant,item FROM `{table}` ORDER BY item"
        ))
    };
    let before = snapshot();
    let mut config = sqlite_config("strict-mysql-sql-update", Some("datazen_e2e".into()));
    config.database_type = "mysql".into();
    config.host = Some("127.0.0.1".into());
    config.port = Some(port);
    config.username = Some(user.to_owned());
    config.password = Some(password.to_owned());
    let driver = crate::live::host_registry()
        .get(&"mysql".into())
        .await
        .expect("linked MySQL driver");
    let handle = driver
        .connect_fixed_session(&config)
        .await
        .expect("disposable fixed MySQL connection");
    let source = Source::new(driver.clone(), handle.clone(), CancelToken::new());
    let target = TableTarget {
        database: "datazen_e2e".into(),
        schema: None,
    };
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("verified.sql");
    assert!(source
        .stage_table(
            target.clone(),
            item(&table),
            DataFormat::SqlUpdate,
            &path,
            None,
            false
        )
        .await
        .is_err());
    assert!(!path.exists());
    let csv_path = root.path().join("base.csv");
    let staged = source
        .stage_table(
            target.clone(),
            item(&table),
            DataFormat::Csv,
            &csv_path,
            None,
            false,
        )
        .await
        .expect("unrelated CSV scope stays available");
    assert_eq!(staged.rows, 2);
    let csv = std::fs::read_to_string(staged.file.path()).unwrap();
    assert!(csv.contains("real-a") && csv.contains("real-b"));
    drop(staged);
    assert!(!csv_path.exists());
    assert_eq!(snapshot(), before);
    driver.execute(&handle, &format!("CREATE TEMPORARY TABLE `{table}`(payload TEXT, tenant VARCHAR(40) NOT NULL, item INTEGER NOT NULL, PRIMARY KEY (tenant,item)) ENGINE=InnoDB")).await.unwrap();
    driver
        .execute(
            &handle,
            &format!("INSERT INTO `{table}` VALUES ('temp-a','shared',7),('temp-b','shared',8)"),
        )
        .await
        .unwrap();
    let temp = driver
        .query(
            &handle,
            &format!("SELECT payload FROM datazen_e2e.`{table}` ORDER BY item"),
        )
        .await
        .unwrap();
    assert!(temp.rows.iter().all(
        |row| matches!(row.first(), Some(Some(Value::String(text))) if text.starts_with("temp-"))
    ));
    assert!(source
        .stage_table(
            target.clone(),
            item(&table),
            DataFormat::SqlUpdate,
            &path,
            None,
            false
        )
        .await
        .is_err());
    assert!(!path.exists());
    assert_eq!(snapshot(), before);
    driver
        .execute(&handle, &format!("DROP TEMPORARY TABLE `{table}`"))
        .await
        .unwrap();
    driver.execute(&handle, "START TRANSACTION").await.unwrap();
    driver
        .execute(
            &handle,
            &format!("INSERT INTO `{table}` VALUES ('uncommitted-fixture','shared',99)"),
        )
        .await
        .unwrap();
    assert_eq!(snapshot(), before);
    assert!(source
        .stage_table(
            target.clone(),
            item(&table),
            DataFormat::SqlUpdate,
            &path,
            None,
            false
        )
        .await
        .is_err());
    assert!(!path.exists());
    assert_eq!(snapshot(), before, "export must not commit existing work");
    driver.execute(&handle, "ROLLBACK").await.unwrap();
    assert_eq!(snapshot(), before);
    driver
        .execute(
            &handle,
            "SET SESSION TRANSACTION ISOLATION LEVEL READ COMMITTED",
        )
        .await
        .unwrap();
    assert!(source
        .stage_table(
            target.clone(),
            item(&table),
            DataFormat::SqlUpdate,
            &path,
            None,
            false
        )
        .await
        .is_err());
    assert!(!path.exists());
    driver
        .execute(
            &handle,
            "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ",
        )
        .await
        .unwrap();
    assert!(source
        .stage_table(
            target,
            item(&table),
            DataFormat::SqlUpdate,
            &path,
            None,
            false
        )
        .await
        .is_err());
    assert!(!path.exists());
    assert_eq!(snapshot(), before);
    assert!(driver.disconnect(handle).await.is_ok());
    sql(&format!("DROP TABLE `{table}`"));
}
