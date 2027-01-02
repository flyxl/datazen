//! verify_recovery：按 §7 决策表把 checkpoint + 当前证据裁决为
//! ResumeAfterVerify / Reject / RequireManualReview。

use crate::jobs::job::{Checkpoint, CommitBoundary, JobDomainResult};
use crate::shared::id::StageId;
use crate::jobs::RecoveryVerdict;

/// 恢复所需证据在 checkpoint.verification_evidence 中的标记协议。
/// 由准备期/应用期写入；恢复核验只读这些标记与边界载荷摘要。
pub const EVIDENCE_SNAPSHOT_PROVEN: &str = "snapshot-proven";
pub const EVIDENCE_SOURCE_CHANGED: &str = "source-changed";
pub const EVIDENCE_UNKNOWN_COMMIT: &str = "unknown-commit";
pub const EVIDENCE_TARGET_VERIFIED: &str = "target-verified";
pub const EVIDENCE_CHECKPOINT_ACK_MISSING: &str = "checkpoint-ack-missing";
pub const EVIDENCE_CLEANUP_UNCONFIRMED: &str = "cleanup-unconfirmed";
pub const EVIDENCE_RESUME_FORBIDDEN: &str = "resume-forbidden";

const FENCE_RESULT: &str = "transferRecoveryFenced";
const FENCE_OUTCOME: &str = "requireManualReview";

pub(super) fn recovery_fence_result(stage_id: &StageId) -> JobDomainResult {
    JobDomainResult {
        stage_id: stage_id.clone(),
        result_code: FENCE_RESULT.into(),
        outcome_code: FENCE_OUTCOME.into(),
        counters: Vec::new(),
        items: Vec::new(),
        artifact_ids: Vec::new(),
    }
}

pub fn is_transfer_recovery_fenced(result: &JobDomainResult) -> bool {
    result.stage_id.as_str() == "data"
        && result.result_code == FENCE_RESULT
        && result.outcome_code == FENCE_OUTCOME
}

pub fn verify_checkpoint(checkpoint: &Checkpoint) -> RecoveryVerdict {
    let evidence = &checkpoint.verification_evidence;
    let has = |marker: &str| evidence.iter().any(|e| e == marker);

    // 版本/能力变化：不自动升级。
    if has(EVIDENCE_SOURCE_CHANGED) {
        return RecoveryVerdict::Reject {
            reason: "SourceChanged: source fingerprint no longer matches the frozen plan".into(),
        };
    }
    // 恢复政策禁止：缺完整 key/快照证明时不自动续写。
    if has(EVIDENCE_RESUME_FORBIDDEN) || checkpoint.recovery_policy == "forbidAutoResume" {
        return RecoveryVerdict::Reject {
            reason: "recovery policy forbids automatic resume".into(),
        };
    }
    if has(EVIDENCE_CLEANUP_UNCONFIRMED) {
        return RecoveryVerdict::RequireManualReview {
            reason: "cleanup was not confirmed; isolated writer scope must be hand-verified".into(),
        };
    }
    if checkpoint.recovery_policy == "requireManualReview" {
        return RecoveryVerdict::RequireManualReview {
            reason: "recovery policy requires manual verification".into(),
        };
    }
    if checkpoint.recovery_policy != "resumeAfterVerify" {
        return RecoveryVerdict::Reject {
            reason: "unrecognized recovery policy".into(),
        };
    }
    // commit 应答丢失、目标已核验：补 checkpoint 后继续。
    if has(EVIDENCE_UNKNOWN_COMMIT) {
        if has(EVIDENCE_TARGET_VERIFIED) {
            return RecoveryVerdict::ResumeAfterVerify {
                resume_through: checkpoint.committed.len(),
            };
        }
        return RecoveryVerdict::RequireManualReview {
            reason: "commit acknowledgement lost and no target proof recorded".into(),
        };
    }
    // checkpoint 缺失但已提交边界存在：不重发已提交批。
    if has(EVIDENCE_CHECKPOINT_ACK_MISSING) {
        if checkpoint
            .committed
            .iter()
            .any(|b| b.evidence.iter().any(|entry| !entry.is_empty()))
        {
            return RecoveryVerdict::ResumeAfterVerify {
                resume_through: checkpoint.committed.len(),
            };
        }
        return RecoveryVerdict::RequireManualReview {
            reason: "checkpoint missing and no committed boundaries to fall back on".into(),
        };
    }
    // 正常：快照证明 + 每批都有确认来源 ⇒ 可补边界继续。
    if has(EVIDENCE_SNAPSHOT_PROVEN)
        && !checkpoint.committed.is_empty()
        && checkpoint
            .committed
            .iter()
            .all(|b| !b.evidence.iter().all(String::is_empty))
    {
        return RecoveryVerdict::ResumeAfterVerify {
            resume_through: checkpoint.committed.len(),
        };
    }
    RecoveryVerdict::RequireManualReview {
        reason: "insufficient recovery evidence; no automatic resume".into(),
    }
}

/// Derive only facts available at terminal handoff. The frozen capability
/// and prior acknowledged boundaries do not verify a current source snapshot
/// or an uncertain target batch. Explicit verification must supply its own
/// protected evidence rather than deriving it from these inputs.
pub fn derive_evidence(
    recovery_policy: &str,
    snapshot_proven: bool,
    unknown_rows: u64,
    _committed: &[CommitBoundary],
) -> Vec<String> {
    let mut markers = Vec::new();
    match recovery_policy {
        "resumeAfterVerify" if snapshot_proven => {}
        "requireManualReview" => {}
        _ => markers.push(EVIDENCE_RESUME_FORBIDDEN.into()),
    }
    if unknown_rows > 0 {
        markers.push(EVIDENCE_UNKNOWN_COMMIT.into());
    }
    markers
}

#[cfg(test)]
mod tests;
