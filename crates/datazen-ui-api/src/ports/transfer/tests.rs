use super::*;

#[test]
fn demo_adapter_has_no_migration_execution_or_window_capability() {
    // The demo adapter remains an explicit development surface; unsupported
    // Migration tools must not mint a pretend result or background job.
    let mut adapter = crate::DemoAdapter::default();
    assert!(!adapter.supports_native_transfer());
    assert!(!adapter.supports_native_database_transfer());
    assert!(!adapter.supports_native_transfer_sql_file());
    assert!(!adapter.supports_native_data_sync());
    assert!(!adapter.supports_native_schema_deploy());
    assert!(adapter.open_native_sync_window_port().is_none());
    assert!(adapter.open_native_transfer_window_port().is_none());
    assert!(adapter.open_native_schema_window_port().is_none());
    assert!(!adapter.cancel_native_database_transfer());
    assert!(!adapter.cancel_native_transfer_sql_file());
}
