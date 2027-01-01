use super::*;

#[test]
fn migrate_is_idempotent_and_reports_first_run_only() {
    let store = AdminStore::open_in_memory().unwrap();
    let first = store.migrate().unwrap();
    assert_eq!(first.len(), migrations::MIGRATIONS.len());
    let second = store.migrate().unwrap();
    assert!(second.is_empty(), "second run must apply nothing");
    assert_eq!(
        store.schema_version().unwrap(),
        migrations::MIGRATIONS
            .last()
            .map(|m| m.version)
            .unwrap_or(0)
    );
}

#[test]
fn empty_store_reports_version_zero() {
    let store = AdminStore::open_in_memory().unwrap();
    assert_eq!(store.schema_version().unwrap(), 0);
}
