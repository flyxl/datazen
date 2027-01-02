
use datazen_driver_api::{ConnectionConfig, SslMode};

pub(crate) fn file_store(path: &std::path::Path) -> super::FileConnectionRepository {
    let mut store = super::FileConnectionRepository::open(path).unwrap();
    store.load_key = |dir, allow_create| {
        crate::secrets::load_master_key(dir, crate::secrets::KeyBackend::File, allow_create)
    };
    store
}

pub(crate) async fn finish_sqlite_fixture(
    driver: &dyn datazen_driver_api::DatabaseDriver,
    handle: datazen_driver_api::ConnectionHandle,
) {
    let checkpoint = driver
        .query(&handle, "PRAGMA wal_checkpoint(TRUNCATE)")
        .await
        .unwrap();
    assert_eq!(
        checkpoint.rows[0][0],
        Some(datazen_driver_api::Value::Integer(0))
    );
    driver.disconnect(handle).await.unwrap();
}

pub(crate) fn sqlite_config(id: &str, database: Option<String>) -> ConnectionConfig {
    ConnectionConfig {
        id: id.into(),
        name: id.into(),
        database_type: "sqlite".into(),
        host: None,
        port: None,
        database,
        schema: None,
        username: None,
        password: None,
        ssl_mode: SslMode::default(),
        connection_timeout: 30,
        max_pool_size: 10,
        ssh_tunnel: None,
        tunnel_kind: None,
        tunnel_id: None,
        http_proxy_tunnel: None,
        websocket_tunnel: None,
        color_tag: None,
        group: None,
        last_connected_at: None,
        server_version: None,
        options: None,
        read_only: false,
        pinned: false,
    }
}
