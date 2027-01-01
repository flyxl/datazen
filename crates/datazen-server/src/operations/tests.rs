use super::*;

#[test]
fn port_error_mapping_follows_the_status_table() {
    let not_found = port_error_to_api_error(&PortError::NotFound("j".into()));
    assert_eq!(not_found.code, ApiErrorCode::NotFound);
    let quota = port_error_to_api_error(&PortError::QuotaExceeded("full".into()));
    assert_eq!(quota.code, ApiErrorCode::QuotaExceeded);
    let backend = port_error_to_api_error(&PortError::BackendUnavailable("db".into()));
    assert_eq!(backend.code, ApiErrorCode::ServiceUnavailable);
}

#[test]
fn storage_error_maps_to_service_unavailable() {
    let error = storage_error_to_api_error(&crate::storage::StorageError::Query("x".into()));
    assert_eq!(error.code, ApiErrorCode::ServiceUnavailable);
}
