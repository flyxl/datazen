use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use datazen_ui_api::native_approvals::{
    ApprovalDecision, ApprovalError, ApprovalEvent, ApprovalOutcome, PendingApproval,
};
use datazen_ui_api::{AiWriteProposal, McpApprovalDecision};
use rune::{col, El, Tx};

use crate::components::{
    ai::{AiWriteApplyReceipt, AiWriteProposalHost},
    mcp_approval_host::{McpApprovalHost, McpApprovalHostState},
};
use crate::{i18n::t, state_def::AppState};

fn reviewed_proposal(mut proposal: AiWriteProposal) -> AiWriteProposal {
    for statement in &mut proposal.statements {
        statement.index = statement.index.min(u32::MAX as usize);
    }
    proposal.impact.statement_count = proposal.impact.statement_count.min(u32::MAX as usize);
    proposal.apply_allowed &= !proposal.production_protected;
    proposal
}

#[derive(Default)]
pub(crate) struct AppApprovals {
    mcp: McpApprovalHostState,
    mcp_reply: Option<(String, PendingApproval)>,
    ai_reply: Option<(AiDecision, PendingApproval)>,
    mcp_seconds: u64,
}

enum AiDecision {
    Apply(Box<AiWriteApplyReceipt>),
    Deny(String),
}

impl AiDecision {
    fn proposal_id(&self) -> &str {
        match self {
            Self::Apply(receipt) => &receipt.proposal_id,
            Self::Deny(id) => id,
        }
    }
}

fn reply<T>(
    pending: &mut Option<(T, PendingApproval)>,
) -> Option<(T, Result<ApprovalOutcome, ApprovalError>)> {
    let result = match pending.as_ref()?.1.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Disconnected) => Err(ApprovalError),
        Err(TryRecvError::Empty) => return None,
    };
    pending.take().map(|(owner, _)| (owner, result))
}

pub(crate) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(crate) fn overlay(base: El, state: &AppState) -> El {
    let mut layer = Vec::new();
    let dark = state.dark_theme();
    AiWriteProposalHost::new(&state.ai.ai_write_proposal)
        .host_mut(|state: &mut AppState| &mut state.ai.ai_write_proposal)
        .build(dark, &mut layer);
    let mcp = &state.shell.app_approvals.mcp;
    if mcp.current().is_some() || mcp.audit_error().is_some() {
        let toast = McpApprovalHost::new()
            .on_stop(|state: &mut AppState, id| state.submit_mcp(id, McpApprovalDecision::Cancel))
            .on_deny(|state: &mut AppState, id| state.submit_mcp(id, McpApprovalDecision::Deny))
            .on_allow_once(|state: &mut AppState, id| {
                state.submit_mcp(id, McpApprovalDecision::AllowOnce)
            })
            .on_dismiss_audit(|state: &mut AppState| state.shell.app_approvals.mcp.clear_audit_error())
            .build(mcp, now_ms(), dark, &mut layer);
        if mcp.audit_error().is_some() {
            layer.push(
                col()
                    .key("main-mcp-audit-toasts")
                    .max_w(448.0)
                    .pin(
                        None,
                        None,
                        Some(16.0),
                        Some(if state.ai.ai_write_proposal.audit_error().is_some() {
                            68.0
                        } else {
                            16.0
                        }),
                    )
                    .child(toast),
            );
        }
    }
    base.children(layer)
}

impl AppState {
    pub(crate) fn app_approval_active(&self) -> bool {
        self.ai.ai_write_proposal.current().is_some() || self.shell.app_approvals.mcp.current().is_some()
    }

    pub(crate) fn poll_app_approvals(&mut self, tx: &mut Tx) -> bool {
        let Some(port) = self.desktop.native_approval_port() else {
            return self.sync_ai_write_proposals();
        };
        let events = port.poll_approvals();
        let mut dirty = self.apply_approval_events(events);
        dirty |= self.poll_approval_replies();

        let now = now_ms();
        dirty |= self.sync_ai_write_proposals();
        dirty |= self.submit_ai_decision();

        let mcp = &mut self.shell.app_approvals.mcp;
        let seconds = mcp.seconds_left(now);
        dirty |= std::mem::replace(&mut self.shell.app_approvals.mcp_seconds, seconds) != seconds;
        if !mcp.responding() {
            if let Some(id) = mcp.expire_check(now) {
                dirty = true;
                self.submit_mcp(&id, McpApprovalDecision::Timeout);
            }
        }
        tx.wake_after(Duration::from_millis(100));
        dirty
    }

    fn apply_approval_events(&mut self, events: Vec<ApprovalEvent>) -> bool {
        let dirty = !events.is_empty();
        for event in events {
            match event {
                ApprovalEvent::McpRequested(request) => {
                    self.shell.app_approvals.mcp.push_request(request.into());
                }
                ApprovalEvent::McpRetired(id) => {
                    if self.shell.app_approvals.mcp.retire_request(&id) {
                        self.shell.app_approvals.mcp_reply = None;
                    }
                }
                ApprovalEvent::McpAuditFailed => {
                    self.shell.app_approvals.mcp.set_audit_error(None);
                }
                ApprovalEvent::AiWriteProposed(proposal) => {
                    self.ai.ai_write_proposal.enqueue(reviewed_proposal(proposal));
                }
                ApprovalEvent::AiWriteRetired(id) => {
                    if self.ai.ai_write_proposal.retire_proposal(&id) {
                        self.shell.app_approvals.ai_reply = None;
                    }
                }
                ApprovalEvent::AiWriteAuditFailed => {
                    self.ai.ai_write_proposal
                        .set_audit_error(t("ai.write.auditFailed"));
                }
            }
        }
        dirty
    }

    fn submit_mcp(&mut self, id: &str, decision: McpApprovalDecision) {
        let mcp = &mut self.shell.app_approvals.mcp;
        if mcp.responding()
            || !mcp
                .current()
                .is_some_and(|current| current.request_id == id)
            || (decision == McpApprovalDecision::AllowOnce && mcp.seconds_left(now_ms()) == 0)
        {
            return;
        }
        mcp.begin_responding();
        let request = ApprovalDecision::Mcp {
            request_id: id.to_owned(),
            decision,
        };
        match self.submit_approval(request) {
            Ok(pending) => self.shell.app_approvals.mcp_reply = Some((id.to_owned(), pending)),
            Err(_) => {
                let message = crate::i18n::with_language(self.builtin_language(), || {
                    t("mcp.approval.respondFailed")
                });
                self.shell.app_approvals
                    .mcp
                    .fail_response(Some(message.to_owned()));
            }
        }
    }

    fn submit_ai_decision(&mut self) -> bool {
        let proposal = &mut self.ai.ai_write_proposal;
        let (request, owner) = if let Some(request) = proposal.take_apply_request() {
            let Some(current) = proposal
                .current()
                .filter(|item| item.proposal_id == request.proposal_id)
            else {
                return false;
            };
            if proposal.expired() {
                proposal.apply_failed(t("ai.write.expired"));
                return true;
            }
            let mut receipt = AiWriteApplyReceipt::new(&request.proposal_id);
            receipt.connection_id = request.connection_id.clone();
            receipt.database = request.database.clone();
            receipt.sql_hash = current.sql_hash.clone();
            (
                ApprovalDecision::ApplyAiWrite {
                    proposal_id: request.proposal_id,
                    connection_id: request.connection_id,
                    database: request.database,
                    sql: request.sql,
                },
                AiDecision::Apply(Box::new(receipt)),
            )
        } else if let Some(id) = proposal.take_deny_request() {
            (
                ApprovalDecision::DenyAiWrite {
                    proposal_id: id.clone(),
                },
                AiDecision::Deny(id),
            )
        } else {
            return false;
        };

        match self.submit_approval(request) {
            Ok(pending) => self.shell.app_approvals.ai_reply = Some((owner, pending)),
            Err(error) => self.finish_ai_decision(owner, Err(error)),
        }
        true
    }

    fn submit_approval(
        &mut self,
        request: ApprovalDecision,
    ) -> Result<PendingApproval, ApprovalError> {
        self.desktop
            .native_approval_port()
            .ok_or(ApprovalError)?
            .submit_decision(request)
    }

    fn poll_approval_replies(&mut self) -> bool {
        let mut dirty = false;
        if let Some((id, outcome)) = reply(&mut self.shell.app_approvals.mcp_reply) {
            let mcp = &mut self.shell.app_approvals.mcp;
            match outcome {
                Ok(ApprovalOutcome::Resolved) => mcp.finish_response(&id),
                _ => mcp.fail_response(None),
            }
            dirty = true;
        }
        if let Some((owner, outcome)) = reply(&mut self.shell.app_approvals.ai_reply) {
            self.finish_ai_decision(owner, outcome);
            dirty = true;
        }
        dirty
    }

    fn finish_ai_decision(
        &mut self,
        owner: AiDecision,
        outcome: Result<ApprovalOutcome, ApprovalError>,
    ) {
        let proposal = &mut self.ai.ai_write_proposal;
        if !proposal
            .current()
            .is_some_and(|current| current.proposal_id == owner.proposal_id())
        {
            return;
        }
        match (owner, outcome) {
            (AiDecision::Apply(mut receipt), Ok(ApprovalOutcome::AiWriteApplied { row_count })) => {
                receipt.row_count = row_count.and_then(|count| i64::try_from(count).ok());
                proposal.apply_succeeded(*receipt);
            }
            (AiDecision::Deny(id), Ok(ApprovalOutcome::Resolved)) => proposal.deny_succeeded(&id),
            (AiDecision::Apply(_), _) => proposal.apply_failed(t("ai.write.respondFailed")),
            (AiDecision::Deny(_), _) => proposal.deny_failed(t("ai.write.respondFailed")),
        }
    }
}

#[cfg(test)]
#[path = "app_approvals/reviewed_proposal_tests.rs"]
mod reviewed_proposal_tests;
