
use crate::{AiWriteProposal, McpApprovalDecision, McpApprovalRequest};
use std::sync::mpsc::Receiver;

pub enum ApprovalEvent {
    McpRequested(McpApprovalRequest),
    McpRetired(String),
    McpAuditFailed,
    AiWriteProposed(AiWriteProposal),
    AiWriteRetired(String),
    AiWriteAuditFailed,
}

pub enum ApprovalDecision {
    Mcp {
        request_id: String,
        decision: McpApprovalDecision,
    },
    DenyAiWrite {
        proposal_id: String,
    },
    ApplyAiWrite {
        proposal_id: String,
        connection_id: String,
        database: String,
        sql: String,
    },
}

pub enum ApprovalOutcome {
    Resolved,
    AiWriteApplied {
        row_count: Option<u64>,
    },
}

pub struct ApprovalError;

pub type PendingApproval = Receiver<Result<ApprovalOutcome, ApprovalError>>;

pub trait NativeApprovalPort {
    fn poll_approvals(&mut self) -> Vec<ApprovalEvent>;

    fn submit_decision(
        &mut self,
        decision: ApprovalDecision,
    ) -> Result<PendingApproval, ApprovalError>;
}
