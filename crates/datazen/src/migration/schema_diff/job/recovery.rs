//! §7 故障窗口决策：verifyRecovery 的纯判定核心。
//!
//! 规则（与 data-migration-jobs.md §7 表一一对应）：
//!
//! * 版本/能力变化 → Reject（不自动升级）；
//! * 所有已提交边界都已确认（verified_at 已写）→ ResumeAfterVerify；
//! * 任一边界带 `ddlResponseLost` 证据但未核验 → RequireManualReview（先只读比较）；
//! * 任一边界带 `commitAckLost` 证据但未核验 → RequireManualReview（只读比较后补边界或暂停）；
//! * 空 checkpoint 且恢复策略未声明 → RequireManualReview。

use crate::jobs::job::Checkpoint;
use crate::jobs::RecoveryVerdict;

/// checkpoint 证据标记（由 apply 阶段的 handler 在边界里写入）。
pub const EVIDENCE_DDL_RESPONSE_LOST: &str = "ddlResponseLost";
pub const EVIDENCE_COMMIT_ACK_LOST: &str = "commitAckLost";
pub const EVIDENCE_BOUNDARY_VERIFIED: &str = "boundaryVerified";
pub const EVIDENCE_VERSIONS_CHANGED: &str = "versionsChanged";
pub const EVIDENCE_CAPABILITY_CHANGED: &str = "capabilityChanged";

/// 纯函数：给定 checkpoint 判定恢复裁决。不能核验的副作用一律转人工核验，
/// **未知提交不自动重跑**。
pub fn decide_recovery(checkpoint: &Checkpoint) -> RecoveryVerdict {
    let evidence: Vec<&str> = checkpoint
        .verification_evidence
        .iter()
        .map(String::as_str)
        .collect();
    if evidence
        .iter()
        .any(|e| e.contains(EVIDENCE_VERSIONS_CHANGED))
    {
        return RecoveryVerdict::Reject {
            reason: "plan/credential versions changed; re-authorize and re-prepare".into(),
        };
    }
    if evidence
        .iter()
        .any(|e| e.contains(EVIDENCE_CAPABILITY_CHANGED))
    {
        return RecoveryVerdict::Reject {
            reason: "driver capability changed; re-authorize and re-prepare".into(),
        };
    }
    // 任一层证据含未核验的 DDL 响应丢失 / commit 应答丢失 → 只读核验后才可补边界或暂停。
    let any_ddl_lost = evidence
        .iter()
        .any(|e| e.contains(EVIDENCE_DDL_RESPONSE_LOST))
        || checkpoint.committed.iter().any(|b| {
            b.evidence
                .iter()
                .any(|e| e.contains(EVIDENCE_DDL_RESPONSE_LOST))
        });
    let any_ack_lost = evidence
        .iter()
        .any(|e| e.contains(EVIDENCE_COMMIT_ACK_LOST))
        || checkpoint.committed.iter().any(|b| {
            b.evidence
                .iter()
                .any(|e| e.contains(EVIDENCE_COMMIT_ACK_LOST))
        });
    if any_ddl_lost {
        return RecoveryVerdict::RequireManualReview {
            reason: "ddl response lost; run read-only before/after comparison before resuming"
                .into(),
        };
    }
    if any_ack_lost {
        return RecoveryVerdict::RequireManualReview {
            reason: "commit ack lost; run read-only comparison before filling boundary".into(),
        };
    }
    if checkpoint.committed.is_empty() {
        // 没有已确认边界：能否继续取决于恢复策略是否允许只读核验。
        if checkpoint.recovery_policy.contains("readOnlyVerify") {
            return RecoveryVerdict::ResumeAfterVerify { resume_through: 0 };
        }
        return RecoveryVerdict::RequireManualReview {
            reason: "no committed boundaries and recovery policy is not read-only-verifiable"
                .into(),
        };
    }
    let mut resume_through = 0usize;
    for boundary in &checkpoint.committed {
        let verified = boundary.verified_at.is_some()
            || boundary
                .evidence
                .iter()
                .any(|e| e.contains(EVIDENCE_BOUNDARY_VERIFIED));
        if !verified {
            return RecoveryVerdict::RequireManualReview {
                reason: format!(
                    "boundary {} lacks verification evidence",
                    boundary.operation_id.as_deref().unwrap_or("?")
                ),
            };
        }
        resume_through += 1;
    }
    RecoveryVerdict::ResumeAfterVerify { resume_through }
}

#[cfg(test)]
mod tests;
