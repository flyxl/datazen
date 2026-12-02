//! Main-window presentation for host-owned MCP approvals and AI write proposals.

use crate::{AiWriteProposal, McpApprovalDecision, McpApprovalRequest};
use std::sync::mpsc::Receiver;

pub enum ApprovalEvent {
    /// A safe preview built by the MCP approval use case. Never send raw arguments.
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
    /// MCP decisions and AI denials are terminal even if the request expired.
    Resolved,
    AiWriteApplied {
        row_count: Option<u64>,
    },
}

/// Kept opaque to the UI so raw transport/driver messages cannot reach the dialog.
pub struct ApprovalError;

pub type PendingApproval = Receiver<Result<ApprovalOutcome, ApprovalError>>;

pub trait NativeApprovalPort {
    /// Nonblocking. The source and lifecycle belong to the authenticated host.
    fn poll_approvals(&mut self) -> Vec<ApprovalEvent>;

    /// Nonblocking. The host must recheck expiry, ownership and request binding.
    /// An AI write must use the same guarded apply path as its original proposal.
    fn submit_decision(
        &mut self,
        decision: ApprovalDecision,
    ) -> Result<PendingApproval, ApprovalError>;
}
