use super::*;
use datazen_ui_api::native_query_tool_metadata::{
    QualifiedRelation, ReadData, ReadError, ReadKind, ReadRequest, RelationKind,
};

fn target_request(adapter: &LiveAdapter, nonce: u64, kind: ReadKind) -> ReadRequest {
    let target = adapter.native_query_tool_target().expect("live SQL target");
    ReadRequest {
        live_generation: target.live_generation,
        mount_epoch: 17,
        nonce,
        target: target.current,
        kind,
    }
}

fn request(adapter: &mut LiveAdapter, read: ReadRequest) -> Result<ReadData, ReadError> {
    let receiver = adapter
        .begin_native_query_tool_read(read.clone())
        .expect("adapter queued read");
    let reply = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("worker returned");
    assert_eq!(reply.request, read, "all request identities are echoed");
    reply.result
}

fn open(adapter: &mut LiveAdapter, generation: u32, id: &str) {
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation,
        id: id.to_owned()
    }));
    assert!(
        poll_open(adapter).is_ok(),
        "the real test database must open"
    );
}

#[test]
fn qualified_metadata_sqlite_uses_driver_namespace_and_rejects_old_session() {
    let dir = temp_dir("query-tool-qualified-sqlite");
    let database = dir.join("catalog.db");
    create_sqlite_file(&database);
    let store = dir.join("connections.json");
    save_connection(
        &store,
        sqlite_config("qualified", Some(database.to_string_lossy().into_owned())),
    );
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store).unwrap()),
        &dir,
    );

    open(&mut adapter, 21, "qualified");
    let catalog = target_request(&adapter, 1, ReadKind::Catalog);
    let ReadData::Catalog(rows) = request(&mut adapter, catalog.clone()).unwrap() else {
        panic!("expected a catalog");
    };
    let orders = rows
        .into_iter()
        .find(|row| row.name == "orders")
        .expect("real SQLite table");
    assert_eq!(orders.database, "main");
    assert!(
        orders.schema.is_none(),
        "do not manufacture a main schema from navigator labels"
    );
    assert_eq!(orders.kind, RelationKind::Table);

    let columns = target_request(&adapter, 2, ReadKind::Columns(orders.clone()));
    let ReadData::Columns {
        relation,
        columns: fields,
        primary_key,
    } = request(&mut adapter, columns.clone()).unwrap()
    else {
        panic!("expected columns");
    };
    assert_eq!(relation, orders);
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["id", "user_id", "note"]
    );
    assert_eq!(primary_key, ["id"]);

    let fake_namespace = QualifiedRelation {
        schema: Some("main".into()),
        ..orders
    };
    let wrong = target_request(&adapter, 3, ReadKind::Columns(fake_namespace));
    assert_eq!(
        request(&mut adapter, wrong),
        Err(ReadError::UnknownRelation)
    );

    open(&mut adapter, 22, "qualified");
    assert_eq!(request(&mut adapter, columns), Err(ReadError::StaleSession));
    drop(adapter);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "requires a disposable, locally prepared PostgreSQL fixture; see replay instructions"]
fn qualified_metadata_postgres_keeps_same_name_schemas_and_composite_pk_order() {
    let database = std::env::var("DATAZEN_QUERY_TOOL_PG_DATABASE").expect("fixture database");
    let port: u16 = std::env::var("DATAZEN_QUERY_TOOL_PG_PORT")
        .expect("fixture port")
        .parse()
        .unwrap();
    let user = std::env::var("DATAZEN_QUERY_TOOL_PG_USER").expect("fixture role");
    let password = std::env::var("DATAZEN_QUERY_TOOL_PG_PASSWORD").ok();
    let dir = temp_dir("query-tool-qualified-pg");
    let store = dir.join("connections.json");
    let mut config = sqlite_config("qualified-pg", Some(database.clone()));
    config.database_type = "postgresql".into();
    config.host = Some("127.0.0.1".into());
    config.port = Some(port);
    config.username = Some(user);
    config.password = password;
    config.read_only = true;
    save_connection(&store, config);
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store).unwrap()),
        &dir,
    );
    open(&mut adapter, 31, "qualified-pg");

    let catalog = target_request(&adapter, 1, ReadKind::Catalog);
    let ReadData::Catalog(rows) = request(&mut adapter, catalog).unwrap() else {
        panic!("expected live PostgreSQL catalog");
    };
    let mut expected = [
        ("probe.alpha", "alpha_only", ["tenant", "id"]),
        ("probe.beta", "beta_only", ["id", "tenant"]),
    ]
    .into_iter();
    for nonce in 2..=3 {
        let (schema, field, pk) = expected.next().unwrap();
        let relation = rows
            .iter()
            .find(|row| row.name == "inventory" && row.schema.as_deref() == Some(schema))
            .expect("exact inventory relation")
            .clone();
        assert_eq!(relation.database, database);
        assert_eq!(relation.kind, RelationKind::Table);
        let read = target_request(&adapter, nonce, ReadKind::Columns(relation.clone()));
        let ReadData::Columns {
            relation: returned,
            columns,
            primary_key,
        } = request(&mut adapter, read).unwrap()
        else {
            panic!("expected declared columns");
        };
        assert_eq!(returned, relation);
        assert_eq!(
            columns
                .iter()
                .filter(|c| c.name.ends_with("_only"))
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            [field]
        );
        assert_eq!(primary_key, pk);
    }
    let unqualified = target_request(
        &adapter,
        4,
        ReadKind::Columns(QualifiedRelation {
            database,
            schema: None,
            name: "inventory".into(),
            kind: RelationKind::Table,
        }),
    );
    assert_eq!(
        request(&mut adapter, unqualified),
        Err(ReadError::UnknownRelation)
    );

    // Existing PostgreSQL compatibility lookup interprets dotted
    // table names as qualified input. Never send a literal dot name
    // to it where it might read the same-schema decoy's metadata.
    let dotted = rows
        .iter()
        .find(|row| row.name == "inventory.alias")
        .unwrap()
        .clone();
    let exact_dotted = target_request(&adapter, 5, ReadKind::Columns(dotted));
    assert_eq!(
        request(&mut adapter, exact_dotted),
        Err(ReadError::UnsupportedIdentity)
    );
    drop(adapter);
    let _ = std::fs::remove_dir_all(dir);
}
