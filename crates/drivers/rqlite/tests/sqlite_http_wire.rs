use datazen_driver_api::DatabaseDriver;
use datazen_driver_rqlite::RqliteDriver;

#[path = "../../http-support/tests/support/sqlite_http_wire.rs"]
mod sqlite_http_wire;

#[tokio::test]
async fn actual_sqlite_http_wire_and_resource_ownership() {
    assert_eq!(RqliteDriver::new().driver_type(), "rqlite");
    tokio::time::timeout(
        std::time::Duration::from_secs(60),
        sqlite_http_wire::run(sqlite_http_wire::Protocol::Rqlite),
    )
    .await
    .expect("bounded synthetic loopback, real driver and provider");
}
