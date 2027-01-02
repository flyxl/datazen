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
fn derive_evidence_never_promotes_prior_ack_to_current_target_proof() {
    for known in [boundary(&["source-row-1"]), boundary(&[])] {
        let markers = derive_evidence("resumeAfterVerify", true, 1, &[known]);
        assert!(markers.iter().any(|m| m == EVIDENCE_UNKNOWN_COMMIT));
        assert!(!markers.iter().any(|m| m == EVIDENCE_TARGET_VERIFIED));
        assert!(!markers.iter().any(|m| m == EVIDENCE_SNAPSHOT_PROVEN));
    }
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

#[test]
fn prior_ack_and_frozen_snapshot_capability_are_not_current_verification() {
    let markers = derive_evidence("resumeAfterVerify", true, 0, &[boundary(&["confirmed=target-commit-ack"])]);
    assert!(!markers.iter().any(|m| m == EVIDENCE_TARGET_VERIFIED));
    assert!(!markers.iter().any(|m| m == EVIDENCE_SNAPSHOT_PROVEN));
}

#[test]
fn only_exact_data_stage_receipt_is_a_transfer_recovery_fence() {
    let actual = recovery_fence_result(&StageId::new("data"));
    assert!(is_transfer_recovery_fenced(&actual));
    for wrong in [
        JobDomainResult { stage_id: StageId::new("structure"), ..actual.clone() },
        JobDomainResult { result_code: "not-transferRecoveryFenced".into(), ..actual.clone() },
        JobDomainResult { outcome_code: "not-requireManualReview".into(), ..actual.clone() },
    ] {
        assert!(!is_transfer_recovery_fenced(&wrong));
    }
}
