use super::JobState;

#[test]
fn job_state_literals_are_pinned() {
    assert_eq!(JobState::Queued.as_str(), "queued");
    assert_eq!(JobState::Cancelled.as_str(), "cancelled");
    assert!(JobState::Queued.is_active());
    assert!(!JobState::Failed.is_active());
}
