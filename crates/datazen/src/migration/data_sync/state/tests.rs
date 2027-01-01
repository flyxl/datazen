use super::*;

#[test]
fn happy_path_to_completed() {
    let mut phase = SyncPhase::Draft;
    for next in [
        SyncPhase::Configured,
        SyncPhase::Comparing,
        SyncPhase::Compared,
        SyncPhase::Reviewing,
        SyncPhase::GeneratingSql,
        SyncPhase::ReadyToExecute,
        SyncPhase::Revalidating,
        SyncPhase::Executing,
        SyncPhase::Completed,
    ] {
        phase = phase.transition(next).expect("legal");
    }
    assert!(phase.is_terminal_success());
    assert!(!phase.is_failure());
}

#[test]
fn comparing_cannot_jump_to_execute_pipeline() {
    for to in [
        SyncPhase::GeneratingSql,
        SyncPhase::ReadyToExecute,
        SyncPhase::Revalidating,
        SyncPhase::Executing,
        SyncPhase::Completed,
    ] {
        let err = SyncPhase::Comparing.transition(to).unwrap_err();
        match err {
            DataSyncError::IllegalTransition { from, to: dest } => {
                assert_eq!(from, "COMPARING");
                assert_eq!(dest, to.as_str());
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn draft_cannot_compare_or_execute() {
    assert!(SyncPhase::Draft.transition(SyncPhase::Comparing).is_err());
    assert!(SyncPhase::Draft.transition(SyncPhase::Executing).is_err());
    assert!(SyncPhase::Draft.transition(SyncPhase::Configured).is_ok());
}

#[test]
fn compared_cannot_skip_review() {
    assert!(SyncPhase::Compared
        .transition(SyncPhase::Executing)
        .is_err());
    assert!(SyncPhase::Compared
        .transition(SyncPhase::ReadyToExecute)
        .is_err());
    assert!(SyncPhase::Compared.transition(SyncPhase::Reviewing).is_ok());
}

#[test]
fn cancel_and_retry_paths() {
    assert!(SyncPhase::Comparing
        .transition(SyncPhase::Cancelled)
        .is_ok());
    assert!(SyncPhase::Cancelled.transition(SyncPhase::Draft).is_ok());
    assert!(SyncPhase::CompareFailed
        .transition(SyncPhase::Comparing)
        .is_ok());
    assert!(SyncPhase::ExecutionFailed
        .transition(SyncPhase::RolledBack)
        .is_ok());
    assert!(SyncPhase::RolledBack
        .transition(SyncPhase::Reviewing)
        .is_ok());
    assert!(SyncPhase::Completed
        .transition(SyncPhase::Comparing)
        .is_ok());
    assert!(SyncPhase::ReadyToExecute
        .transition(SyncPhase::ValidationFailed)
        .is_ok());
}

#[test]
fn same_phase_is_not_a_transition() {
    assert!(SyncPhase::Draft.transition(SyncPhase::Draft).is_err());
}

#[test]
fn serde_and_helpers() {
    let json = serde_json::to_string(&SyncPhase::ReadyToExecute).unwrap();
    assert_eq!(json, "\"READY_TO_EXECUTE\"");
    let back: SyncPhase = serde_json::from_str(&json).unwrap();
    assert_eq!(back, SyncPhase::ReadyToExecute);
    assert!(SyncPhase::CompareFailed.is_failure());
    assert!(SyncPhase::Comparing.is_comparing());
    assert!(SyncPhase::Executing.is_execute_related());
    assert!(!SyncPhase::Reviewing.is_execute_related());
    for phase in [
        SyncPhase::Draft,
        SyncPhase::Configured,
        SyncPhase::Comparing,
        SyncPhase::Compared,
        SyncPhase::Reviewing,
        SyncPhase::GeneratingSql,
        SyncPhase::ReadyToExecute,
        SyncPhase::Revalidating,
        SyncPhase::Executing,
        SyncPhase::Completed,
        SyncPhase::CompareFailed,
        SyncPhase::ValidationFailed,
        SyncPhase::ExecutionFailed,
        SyncPhase::Cancelled,
        SyncPhase::RolledBack,
    ] {
        assert!(!phase.as_str().is_empty());
    }
}
