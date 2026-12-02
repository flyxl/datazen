//! Opt-in PostgreSQL ER projection contract against a disposable loopback server.
//! No credential files/default host/port. Require an explicit test scope marker.
use datazen_driver_api::{ConnectionConfig, DatabaseDriver, ErRelationIdentity};
use datazen_driver_postgres::PostgresDriver;

fn quote(raw: &str) -> String { format!("\"{}\"", raw.replace('"', "\"\"")) }
fn path(schema: &str, table: &str) -> String { format!("{}.{}", quote(schema), quote(table)) }

fn config() -> ConnectionConfig {
    assert_eq!(std::env::var("DATAZEN_PG_ER_TEST_ACK").ok().as_deref(), Some("disposable-loopback"));
    let database = std::env::var("DATAZEN_PG_ER_TEST_DB").expect("explicit disposable DB");
    assert!(database.starts_with("dz_fixture_er_"));
    let port: u16 = std::env::var("DATAZEN_PG_ER_TEST_PORT").expect("explicit fixture port")
        .parse().expect("numeric port");
    assert!(port >= 1024 && port != 5432);
    ConnectionConfig {
        id: "pg-er-test".into(), name: "pg-er-test".into(), database_type: "postgresql".into(),
        host: Some("127.0.0.1".into()), port: Some(port), database: Some(database),
        schema: None, username: Some(std::env::var("DATAZEN_PG_ER_TEST_USER").expect("fixture user")),
        password: std::env::var("DATAZEN_PG_ER_TEST_PASSWORD").ok(), ssl_mode: Default::default(),
        connection_timeout: 5, max_pool_size: 2, ssh_tunnel: None, tunnel_kind: None,
        tunnel_id: None, http_proxy_tunnel: None, websocket_tunnel: None, color_tag: None,
        group: None, last_connected_at: None, server_version: None, options: None,
        read_only: false, pinned: false,
    }
}

#[tokio::test]
#[ignore = "requires explicitly authorized disposable loopback PostgreSQL"]
async fn selected_namespaces_and_composite_ordinals_are_exact() {
    let mut config = config();
    let database = config.database.clone().unwrap();
    let driver = PostgresDriver::new();
    let setup = driver.connect(&config).await.unwrap();
    let id = uuid::Uuid::new_v4().simple().to_string();
    let blue = format!("ER.Blue.\"{id}");
    let green = format!("ER.Green.{id}");
    let same = "same.name\"table";
    let parent = "target.name";
    for namespace in [&blue, &green] {
        driver.execute(&setup, &format!("CREATE SCHEMA {}", quote(namespace))).await.unwrap();
    }
    for sql in [
        format!("CREATE TABLE {} (\"p.1\" int, \"p.2\" int, PRIMARY KEY (\"p.2\",\"p.1\"))", path(&green, parent)),
        format!("CREATE TABLE {} (id int PRIMARY KEY, k1 int, k2 int, FOREIGN KEY (k2,k1) REFERENCES {} (\"p.2\",\"p.1\"))",
            path(&blue, same), path(&green, parent)),
        format!("CREATE TABLE {} (different text)", path(&green, same)),
        format!("CREATE VIEW {} AS SELECT 1 AS value", path(&blue, "not_a_table")),
    ] {
        driver.execute(&setup, &sql).await.unwrap();
    }
    config.id = "pg-er-test-readonly".into();
    config.read_only = true;
    let handle = driver.connect(&config).await.unwrap();
    let results = async {
        let one = &[same.to_owned()];
        let blue_rows = driver.read_er_catalog(&handle, &database, Some(&blue), one).await?;
        let green_rows = driver.read_er_catalog(&handle, &database, Some(&green), one).await?;
        let parents = driver.read_er_catalog(&handle, &database, Some(&green), &[parent.into()]).await?;
        let refused = driver.read_er_catalog(&handle, &database, Some(&blue), &[one[0].clone(), "not_a_table".into()]).await.is_err();
        let no_schema = driver.read_er_catalog(&handle, &database, None, one).await.is_err();
        let wrong_db = driver.read_er_catalog(&handle, &format!("missing_{id}"), Some(&blue), one).await.is_err();
        Ok::<_, datazen_driver_api::DriverError>((blue_rows, green_rows, parents, refused, no_schema, wrong_db))
    }.await;
    driver.disconnect(handle).await.unwrap();
    for namespace in [&blue, &green] {
        driver.execute(&setup, &format!("DROP SCHEMA {} CASCADE", quote(namespace))).await.unwrap();
    }
    driver.disconnect(setup).await.unwrap();
    let (left, right, parents, refused, no_schema, wrong_db) = results.unwrap();
    assert!(refused && no_schema && wrong_db);
    assert_eq!(left[0].relation, ErRelationIdentity { database: database.clone(), schema: Some(blue), table: same.into() });
    assert_eq!(right[0].columns[0].name, "different");
    assert_eq!(left[0].primary_keys, ["id"]);
    assert_eq!(parents[0].primary_keys, ["p.2", "p.1"]);
    let fk = &left[0].foreign_keys[0];
    assert_eq!(fk.target, ErRelationIdentity { database, schema: Some(green), table: parent.into() });
    assert_eq!(fk.columns, ["k2", "k1"]);
    assert_eq!(fk.target_columns, [Some("p.2".to_owned()), Some("p.1".to_owned())]);
}
