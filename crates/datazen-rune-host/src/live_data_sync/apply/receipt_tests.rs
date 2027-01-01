use super::{job_receipt, terminal_receipt};
use datazen::{
    jobs::job::{JobDetails, JobDomainResult, JobProgress, JobResultCounter, JobState, JobView},
    shared::id::{Counter, JobId, JobStateVersion, StageId, Timestamp},
};

fn details(progress: u64, stages: &[&[(&str, u64)]]) -> JobDetails {
    let timestamp = Timestamp::new("2026-01-01T00:00:00Z");
    JobDetails {
        job: JobView {
            job_id: JobId::new("receipt-fixture"),
            kind: "dataSyncApply".into(),
            state: JobState::Succeeded,
            stage: None,
            execution_ids: vec![],
            artifact_ids: vec![],
            created_at: timestamp.clone(),
            updated_at: timestamp,
            effect_outcome: None,
            cancel_requested: false,
            pending_verification_reason: None,
            error: None,
            progress: JobProgress {
                committed: Counter::new(progress),
                ..Default::default()
            },
        },
        state_version: JobStateVersion::new(9_007_199_254_740_995),
        plan_id: None,
        plan_digest: None,
        selection_revision: None,
        commit_boundaries: vec![],
        recovery: None,
        domain_results: stages
            .iter()
            .enumerate()
            .map(|(i, counters)| JobDomainResult {
                stage_id: StageId::new(format!("stage-{i}")),
                result_code: "fixture".into(),
                outcome_code: "succeeded".into(),
                counters: counters
                    .iter()
                    .map(|(code, value)| JobResultCounter {
                        code: (*code).into(),
                        value: Counter::new(*value),
                    })
                    .collect(),
                items: vec![],
                artifact_ids: vec![],
            })
            .collect(),
        recovery_targets: vec![],
        target_before_fingerprint: None,
        recovery_policy: None,
    }
}

#[test]
fn committed_counter_overrides_progress_at_the_actual_host_projection() {
    for value in [42, 9_007_199_254_740_993, u64::MAX] {
        let receipt = terminal_receipt(&details(7, &[&[("committed", value)]])).unwrap();
        assert_eq!(receipt.committed, Some(value));
        assert_eq!(receipt.state_version, Some(9_007_199_254_740_995));
    }
}

#[test]
fn absent_domain_counter_falls_back_to_known_native_progress() {
    for stages in [&[][..], &[&[("read", 99)][..]][..]] {
        let details = details(u64::MAX, stages);
        assert_eq!(
            terminal_receipt(&details).unwrap().committed,
            Some(u64::MAX)
        );
    }
    let mut live = details(0, &[]);
    live.job.state = JobState::Running;
    assert!(terminal_receipt(&live).is_none());
    let receipt = job_receipt(&live.job);
    assert_eq!(receipt.committed, Some(0));
    assert_eq!(receipt.state_version, None);
}

#[test]
fn confirmed_zero_domain_counter_does_not_fall_back() {
    let receipt = terminal_receipt(&details(7, &[&[("committed", 0)]])).unwrap();
    assert_eq!(receipt.committed, Some(0));
}

#[test]
fn first_matching_domain_counter_wins_across_stages_and_items() {
    for stages in [
        &[&[("read", 99), ("committed", 10), ("committed", 20)][..]][..],
        &[
            &[("read", 99)][..],
            &[("committed", 10)][..],
            &[("committed", 20)][..],
        ][..],
    ] {
        let receipt = terminal_receipt(&details(7, stages)).unwrap();
        assert_eq!(receipt.committed, Some(10));
    }
}
