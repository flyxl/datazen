use super::*;
use crate::jobs::job::{Checkpoint, CommitBoundary};
use crate::shared::id::{JobId, JobStateVersion, StageId, Timestamp};

fn cp(policy: &str, evidence: Vec<&str>, committed: Vec<CommitBoundary>) -> Checkpoint {
    Checkpoint {
        job_id: JobId::new("j1"),
        state_version: JobStateVersion::new(1),
        stable_target_fingerprint: "fp".into(),
        committed,
        verification_evidence: evidence.into_iter().map(String::from).collect(),
        recovery_policy: policy.into(),
    }
}

fn boundary(op: &str, evidence: Vec<&str>, verified: bool) -> CommitBoundary {
    CommitBoundary {
        stage_id: StageId::new("apply"),
        stable_target_fingerprint: "fp".into(),
        committed_at: Timestamp::new("2026-01-01T00:00:00Z"),
        operation_id: Some(op.into()),
        batch_id: None,
        payload_digest: None,
        evidence: evidence.into_iter().map(String::from).collect(),
        verified_at: verified.then(|| Timestamp::new("2026-01-01T00:00:01Z")),
    }
}

#[test]
fn versions_changed_rejects() {
    let c = cp("readOnlyVerify", vec!["versionsChanged"], vec![]);
    assert!(matches!(
        decide_recovery(&c),
        RecoveryVerdict::Reject { .. }
    ));
}
#[test]
fn capability_changed_rejects() {
    let c = cp("readOnlyVerify", vec!["capabilityChanged"], vec![]);
    assert!(matches!(
        decide_recovery(&c),
        RecoveryVerdict::Reject { .. }
    ));
}

#[test]
fn all_verified_resume() {
    let c = cp(
        "readOnlyVerify",
        vec![],
        vec![boundary("op-1", vec!["boundaryVerified"], true)],
    );
    assert!(matches!(
        decide_recovery(&c),
        RecoveryVerdict::ResumeAfterVerify { resume_through: 1 }
    ));
}

#[test]
fn ddl_response_lost_requires_manual_review() {
    let c = cp(
        "readOnlyVerify",
        vec![],
        vec![boundary("op-2", vec!["ddlResponseLost"], false)],
    );
    assert!(matches!(
        decide_recovery(&c),
        RecoveryVerdict::RequireManualReview { .. }
    ));
}

#[test]
fn commit_ack_lost_requires_manual_review() {
    let c = cp(
        "readOnlyVerify",
        vec![],
        vec![boundary("op-3", vec!["commitAckLost"], false)],
    );
    assert!(matches!(
        decide_recovery(&c),
        RecoveryVerdict::RequireManualReview { .. }
    ));
}
