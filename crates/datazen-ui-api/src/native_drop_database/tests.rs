use super::resolve_fallback;

#[test]
fn chooses_postgres_then_configured_then_first_available() {
    let databases = vec!["app".into(), "postgres".into(), "analytics".into()];
    assert_eq!(
        resolve_fallback(&databases, "app", Some("analytics")),
        Some("postgres".into())
    );
    assert_eq!(
        resolve_fallback(&databases, "postgres", Some("app")),
        Some("app".into())
    );
    assert_eq!(
        resolve_fallback(&databases, "app", None),
        Some("postgres".into())
    );
}

#[test]
fn returns_none_when_no_other_catalog_database_exists() {
    assert_eq!(resolve_fallback(&["only".into()], "only", None), None);
}
