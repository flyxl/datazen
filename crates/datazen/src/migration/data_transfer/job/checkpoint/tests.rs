use super::*;
use crate::shared::clock::FixedClock;

#[test]
fn the_commit_timestamp_comes_from_the_injected_clock() {
    let boundary = commit_boundary(
        &FixedClock::at("2026-03-04T05:06:07.000Z"),
        "data",
        "public.users#b1",
        "sha256:payload",
        3,
        "target-commit-ack",
        "sha256:target",
        None,
    );

    assert_eq!(boundary.committed_at.as_str(), "2026-03-04T05:06:07.000Z");
    assert_eq!(
        boundary.evidence,
        vec![
            "rows=3".to_string(),
            "confirmed=target-commit-ack".to_string()
        ]
    );
}
