use std::collections::HashSet;

pub use datazen_ui_api::{AiWriteImpact, AiWriteProposal, AiWriteStatement};

#[derive(Clone, Debug, PartialEq)]
pub struct AiWriteApplyReceipt {
    pub proposal_id: String,
    pub connection_id: String,
    pub database: String,
    pub sql_hash: String,
    pub row_count: Option<i64>,
    pub result: serde_json::Value,
}

impl AiWriteApplyReceipt {
    pub fn new(proposal_id: impl Into<String>) -> Self {
        Self {
            proposal_id: proposal_id.into(),
            connection_id: String::new(),
            database: String::new(),
            sql_hash: String::new(),
            row_count: None,
            result: serde_json::Value::Null,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiWriteApplyRequest {
    pub proposal_id: String,
    pub connection_id: String,
    pub database: String,
    pub sql: String,
}

fn parse_expires_ms(expires_at: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(expires_at)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

#[derive(Clone, Debug, Default)]
pub struct AiWriteProposalHostState {
    queue: Vec<AiWriteProposal>,
    remaining_ms: u64,
    responding: bool,
    error: Option<String>,
    receipt: Option<AiWriteApplyReceipt>,
    audit_error: Option<String>,
    timed_out: HashSet<String>,
    apply_requests: Vec<AiWriteApplyRequest>,
    deny_requests: Vec<String>,
    open_epoch: u64,
}

impl AiWriteProposalHostState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> Option<&AiWriteProposal> {
        self.queue.first()
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn remaining_ms(&self) -> u64 {
        self.remaining_ms
    }

    pub fn remaining_seconds(&self) -> u64 {
        self.remaining_ms.div_ceil(1000)
    }

    pub fn expired(&self) -> bool {
        self.remaining_ms == 0
    }

    crate::state_macros::getters! {
        pub responding: bool;
        pub error: Option<&str> => as_deref;
        pub receipt: Option<&AiWriteApplyReceipt> => as_ref;
        pub audit_error: Option<&str> => as_deref;
        pub apply_requests: &[AiWriteApplyRequest] => borrow;
        pub deny_requests: &[String] => borrow;
    }

    pub(crate) fn take_apply_request(&mut self) -> Option<AiWriteApplyRequest> {
        self.apply_requests.pop()
    }

    pub(crate) fn take_deny_request(&mut self) -> Option<String> {
        self.deny_requests.pop()
    }

    pub fn open_epoch(&self) -> u64 {
        self.open_epoch
    }

    pub fn is_visible(&self) -> bool {
        self.current().is_some() || self.receipt.is_some() || self.audit_error.is_some()
    }

    pub fn enqueue(&mut self, proposal: AiWriteProposal) -> bool {
        if proposal.proposal_id.is_empty() || proposal.sql.is_empty() {
            return false;
        }
        if self
            .queue
            .iter()
            .any(|item| item.proposal_id == proposal.proposal_id)
        {
            return false;
        }
        let becomes_current = self.queue.is_empty();
        self.queue.push(proposal);
        if becomes_current {
            self.open_epoch += 1;
        }
        true
    }

    pub fn set_audit_error(&mut self, message: impl Into<String>) {
        self.audit_error = Some(message.into());
    }

    pub fn dismiss_receipt(&mut self) {
        self.receipt = None;
    }

    pub fn dismiss_audit_error(&mut self) {
        self.audit_error = None;
    }

    fn drop_by_id(&mut self, proposal_id: &str) {
        self.queue.retain(|item| item.proposal_id != proposal_id);
    }

    pub(crate) fn retire_proposal(&mut self, proposal_id: &str) -> bool {
        let current = self
            .current()
            .is_some_and(|item| item.proposal_id == proposal_id);
        self.drop_by_id(proposal_id);
        if current {
            self.responding = false;
            self.error = None;
            self.apply_requests
                .retain(|item| item.proposal_id != proposal_id);
            self.deny_requests.retain(|id| id != proposal_id);
        }
        current
    }

    pub(crate) fn deny_current(&mut self, id: &str) {
        if self.current().is_some_and(|item| item.proposal_id == id) {
            self.deny();
        }
    }

    pub(crate) fn allow_current(&mut self, id: &str) {
        if self.current().is_some_and(|item| item.proposal_id == id) {
            self.allow();
        }
    }

    pub fn deny(&mut self) {
        let Some(current) = self.queue.first() else {
            return;
        };
        if self.responding {
            return;
        }
        self.responding = true;
        self.error = None;
        self.deny_requests.push(current.proposal_id.clone());
    }

    pub fn allow(&mut self) {
        let Some(current) = self.queue.first() else {
            return;
        };
        if self.responding || self.expired() || !current.apply_allowed {
            return;
        }
        self.responding = true;
        self.error = None;
        self.apply_requests.push(AiWriteApplyRequest {
            proposal_id: current.proposal_id.clone(),
            connection_id: current.connection_id.clone(),
            database: current.database.clone(),
            sql: current.sql.clone(),
        });
    }

    pub fn apply_succeeded(&mut self, receipt: AiWriteApplyReceipt) {
        self.drop_by_id(&receipt.proposal_id);
        self.receipt = Some(receipt);
        self.responding = false;
    }

    pub fn apply_failed(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
        self.responding = false;
    }

    pub fn deny_succeeded(&mut self, proposal_id: &str) {
        self.drop_by_id(proposal_id);
        self.responding = false;
    }

    pub fn deny_failed(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
        self.responding = false;
    }

    pub fn tick(&mut self, now_ms: u64) -> bool {
        let Some(current) = self.queue.first() else {
            if self.remaining_ms != 0 {
                self.remaining_ms = 0;
                return true;
            }
            return false;
        };
        let expires_ms = parse_expires_ms(&current.expires_at).unwrap_or(0);
        let next = expires_ms.saturating_sub(now_ms as i64).max(0) as u64;
        let mut dirty = next != self.remaining_ms;
        self.remaining_ms = next;
        if next == 0 && !self.responding && !self.timed_out.contains(&current.proposal_id) {
            self.timed_out.insert(current.proposal_id.clone());
            self.deny();
            dirty = true;
        }
        dirty
    }
}
