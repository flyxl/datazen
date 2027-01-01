use super::InventoryRequest;

#[test]
fn ordinary_mounts_share_one_read_without_a_followup() {
    let mut request = InventoryRequest::default();
    assert!(request.begin(false));
    assert!(!request.begin(false));
    assert!(!request.finish());
    assert!(request.begin(false));
    assert!(!request.finish());
}

#[test]
fn explicit_refresh_supersedes_old_snapshot_and_reserves_only_one_new_read() {
    let mut request = InventoryRequest::default();
    assert!(request.begin(false));
    for _ in 0..10 {
        assert!(!request.begin(true));
        assert!(!request.begin(false));
    }
    assert!(request.finish()); // ignore old success or failure
    assert!(request.begin(false)); // only one follow-up
    assert!(!request.finish()); // deliver its result, never auto-retry
}
