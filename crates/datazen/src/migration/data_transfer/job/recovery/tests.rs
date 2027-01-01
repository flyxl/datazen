use super::*;
use crate::shared::id::StageId;

fn boundary(evidence: &[&str]) -> CommitBoundary {
    CommitBoundary {
        stage_id: StageId::new("data"),
        stable_target_fingerprint: "fp".into(),
        committed_at: "2026-07-01T00:00:00Z".into(),
        operation_id: None,
        batch_id: None,
        payload_digest: None,
        evidence: evidence.iter().map(|e| (*e).to_string()).collect(),
        verified_at: None,
    }
}

#[test]
fn derive_evidence_refuses_resume_when_the_freeze_forbids_it() {
    let markers = derive_evidence("forbidAutoResume", true, 0, &[boundary(&["source-row-1"])]);
    assert!(markers.iter().any(|m| m == EVIDENCE_RESUME_FORBIDDEN));
}

#[test]
fn derive_evidence_marks_unknown_commit_only_with_target_proof() {
    let with_proof =
        derive_evidence("resumeAfterVerify", true, 1, &[boundary(&["source-row-1"])]);
    assert!(with_proof.iter().any(|m| m == EVIDENCE_UNKNOWN_COMMIT));
    assert!(with_proof.iter().any(|m| m == EVIDENCE_TARGET_VERIFIED));

    let without_proof = derive_evidence("resumeAfterVerify", true, 1, &[boundary(&[])]);
    assert!(without_proof.iter().any(|m| m == EVIDENCE_UNKNOWN_COMMIT));
    assert!(!without_proof.iter().any(|m| m == EVIDENCE_TARGET_VERIFIED));
}

#[test]
fn derive_evidence_requires_evidence_on_every_boundary() {
    let markers = derive_evidence(
        "resumeAfterVerify",
        true,
        0,
        &[boundary(&["source-row-1"]), boundary(&[])],
    );
    assert!(!markers.iter().any(|m| m == EVIDENCE_SNAPSHOT_PROVEN));
}
