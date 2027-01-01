use super::*;

#[test]
fn pg_mysql_is_supported_ir() {
    let view = classify_transfer_pair("postgresql", "mysql");
    assert!(view.supported);
    assert_eq!(view.path, "ir");
}

#[test]
fn pg_redis_is_unsupported() {
    let view = classify_transfer_pair("postgresql", "redis");
    assert!(!view.supported);
    assert_eq!(view.path, "unsupported");
}

#[test]
fn same_mysql_family_is_direct() {
    let view = classify_transfer_pair("mysql", "mariadb");
    assert!(view.supported);
    assert_eq!(view.path, "direct");
    assert_eq!(view.family.as_deref(), Some("mysql"));
}

#[test]
fn enforce_rejects_cross_category() {
    assert!(enforce_transfer_pairing("postgresql", "mongodb").is_err());
}

#[test]
fn redis_is_rejected_before_adapter_resolution() {
    let view = classify_transfer_pair("redis", "redis");
    assert!(!view.supported);
    assert_eq!(view.path, "unsupported");
    assert!(view.reason.unwrap().contains("Redis"));
    assert!(enforce_transfer_pairing("redis", "redis").is_err());
    assert!(classify_transfer_pair("mongodb", "mongodb").supported);
}
