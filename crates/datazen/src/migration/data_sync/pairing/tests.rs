use super::*;

#[test]
fn mysql_mariadb_is_direct_mysql_family() {
    assert_eq!(
        require_data_sync_family("mysql", "mariadb").unwrap(),
        "mysql"
    );
    assert_eq!(
        require_data_sync_family("mariadb", "mysql").unwrap(),
        "mysql"
    );
}

#[test]
fn postgres_aliases_are_direct() {
    assert_eq!(
        require_data_sync_family("postgresql", "postgres").unwrap(),
        "postgresql"
    );
    assert_eq!(family_of("cloudberry"), "postgresql");
}

#[test]
fn sqlserver_is_direct_only_within_its_family() {
    assert_eq!(
        require_data_sync_family("sqlserver", "mssql").unwrap(),
        "sqlserver"
    );
    assert!(classify_data_sync_pair("sqlserver", "postgresql")
        .reason
        .is_some());
}

#[test]
fn pg_to_mysql_is_transfer_not_sync() {
    let err = require_data_sync_family("postgresql", "mysql").unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("Transfer"), "{msg}");
}

#[test]
fn sqlite_same_family_not_v1() {
    let err = require_data_sync_family("sqlite", "sqlite").unwrap_err();
    assert!(err.to_string().contains("V1"));
}

#[test]
fn redis_and_kiwi_rejected() {
    assert!(require_data_sync_family("redis", "redis").is_err());
    assert!(require_data_sync_family("kiwi", "postgresql").is_err());
    assert!(require_data_sync_family("mysql", "mongodb").is_err());
}

#[test]
fn v1_family_helpers() {
    assert!(is_v1_family("mysql"));
    assert!(is_v1_family("postgresql"));
    assert!(is_v1_family("sqlserver"));
    assert!(!is_v1_family("sqlite"));
    assert_eq!(V1_FAMILIES.len(), 3);
}

#[test]
fn classify_view_marks_ir_and_sqlite_unsupported() {
    let ok = classify_data_sync_pair("mysql", "mariadb");
    assert!(ok.supported);
    assert_eq!(ok.path, "direct");
    assert_eq!(ok.family.as_deref(), Some("mysql"));

    let ir = classify_data_sync_pair("postgresql", "mysql");
    assert!(!ir.supported);
    assert_eq!(ir.path, "ir");
    assert!(ir.reason.as_deref().unwrap().contains("Transfer"));

    let sqlite = classify_data_sync_pair("sqlite", "sqlite");
    assert!(!sqlite.supported);
    assert_eq!(sqlite.path, "direct");

    let redis = classify_data_sync_pair("redis", "mysql");
    assert!(!redis.supported);
    assert_eq!(redis.path, "unsupported");
}
