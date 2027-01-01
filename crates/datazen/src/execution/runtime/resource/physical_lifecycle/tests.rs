use super::*;

#[test]
fn unconfirmed_close_claims_verification_once_even_after_the_next_interval() {
    let start = Instant::now();
    let mut row = PhysicalLeaseLifecycle::default();
    row.mark_in_use().unwrap();
    assert!(row.can_borrow());
    assert!(row.claim_close().unwrap());
    assert!(!row.can_borrow());
    assert!(!row.claim_close().unwrap());
    row.record_close(false, start).unwrap();
    assert_eq!(row.state(), LeaseState::Quarantined);
    assert!(!row.can_borrow());
    assert!(!row.claim_close_verification(start));
    assert!(row.claim_close_verification(start + VERIFY_INTERVAL));
    assert!(!row.claim_close_verification(start + 5 * VERIFY_INTERVAL));
    let later = start + 5 * VERIFY_INTERVAL;
    row.record_close(false, later).unwrap();
    assert!(!row.claim_close_verification(later));
    assert!(row.claim_close_verification(later + VERIFY_INTERVAL));
    row.record_close(true, later + VERIFY_INTERVAL).unwrap();
    assert_eq!(row.state(), LeaseState::Closed);
    assert!(!row.can_borrow());
    assert!(!row.claim_close().unwrap());
    assert!(!row.claim_close_verification(later + 10 * VERIFY_INTERVAL));
    assert!(row.mark_in_use().is_err());
}

#[test]
fn unsafe_to_close_quarantine_never_claims_automatic_verification() {
    let start = Instant::now();
    let mut row = PhysicalLeaseLifecycle::default();
    assert!(row.claim_close().unwrap());
    row.quarantine_without_close().unwrap();
    assert_eq!(row.state(), LeaseState::Quarantined);
    assert!(!row.can_borrow());
    assert!(!row.claim_close().unwrap());
    assert!(!row.claim_close_verification(start + 10 * VERIFY_INTERVAL));
}

#[test]
fn an_abandoned_unpublished_acquire_can_be_closed_without_a_user_execution() {
    let now = Instant::now();
    let mut row = PhysicalLeaseLifecycle::default();
    row.record_close(false, now).unwrap();
    assert!(!row.can_borrow());
    assert!(row.claim_close_verification(now + VERIFY_INTERVAL));
    row.record_close(true, now + VERIFY_INTERVAL).unwrap();
    assert_eq!(row.state(), LeaseState::Closed);
}
