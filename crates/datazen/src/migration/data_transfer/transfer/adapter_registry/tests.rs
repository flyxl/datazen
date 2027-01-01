use super::*;

#[test]
fn ensure_type_postgresql_succeeds() {
    let registry = SyncAdapterRegistry::new();
    assert!(registry.ensure_type(&"postgresql".to_string()).is_ok());
    assert!(registry.get_source(&"postgresql".to_string()).is_some());
    assert!(registry.get_target(&"postgresql".to_string()).is_some());
}

#[test]
fn ensure_type_unknown_fails() {
    let registry = SyncAdapterRegistry::new();
    let err = registry
        .ensure_type(&"nosuchdb".to_string())
        .expect_err("unknown type must fail");
    assert!(err.contains("No sync adapter"));
}

#[test]
fn ensure_type_wire_aliases_succeed() {
    let registry = SyncAdapterRegistry::new();
    for db in [
        "postgresql",
        "mysql",
        "mariadb",
        "sqlite",
        "cloudberry",
        "questdb",
        "rqlite",
        "turso",
        "doris",
        "starrocks",
        "manticore",
        "ob_oracle",
        #[cfg(feature = "driver-sqlserver")]
        "sqlserver",
        #[cfg(feature = "driver-clickhouse")]
        "clickhouse",
        #[cfg(feature = "driver-duckdb")]
        "duckdb",
        #[cfg(feature = "driver-elasticsearch")]
        "elasticsearch",
        #[cfg(feature = "driver-mongodb")]
        "mongodb",
        #[cfg(feature = "driver-influxdb")]
        "influxdb",
        #[cfg(feature = "driver-victoriametrics")]
        "victoriametrics",
        #[cfg(feature = "driver-hbase")]
        "hbase",
        #[cfg(feature = "driver-vector")]
        "vector",
    ] {
        assert!(
            registry.ensure_type(&db.to_string()).is_ok(),
            "expected sync adapter for {db}"
        );
    }
}
