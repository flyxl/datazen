//! The in-process handoff between authenticated approval producers and the Rune window.

use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use datazen::mcp::approval::{McpApprovalDecision, McpApprovalPort, McpApprovalRequest};
use datazen_ui_api::native_approvals::{
    ApprovalDecision, ApprovalError, ApprovalEvent, ApprovalOutcome, NativeApprovalPort,
    PendingApproval,
};
use datazen_ui_api::McpApprovalDecision as WindowMcpDecision;
use tokio::sync::oneshot;

const MAX_EVENTS: usize = 128;
const MAX_MCP_REQUESTS: usize = 32;

type AiDecisions = dyn Fn(ApprovalDecision) -> Result<PendingApproval, ApprovalError> + Send + Sync;

#[derive(Clone, Default)]
pub(crate) struct ApprovalBridge(Arc<Inner>);

#[derive(Default)]
struct Inner {
    state: Mutex<State>,
    ai: OnceLock<Arc<AiDecisions>>,
}

#[derive(Default)]
struct State {
    events: VecDeque<ApprovalEvent>,
    mcp: HashMap<String, McpWaiter>,
}

struct McpWaiter {
    deadline: Instant,
    decision: oneshot::Sender<McpApprovalDecision>,
}

impl ApprovalBridge {
    pub(crate) fn publish(&self, event: ApprovalEvent) -> Result<(), ApprovalError> {
        let mut state = self.0.state.lock().map_err(|_| ApprovalError)?;
        if state.events.len() >= MAX_EVENTS {
            return Err(ApprovalError);
        }
        state.events.push_back(event);
        Ok(())
    }

    pub(crate) fn install_ai_decisions(
        &self,
        apply: Arc<AiDecisions>,
    ) -> Result<(), ApprovalError> {
        self.0.ai.set(apply).map_err(|_| ApprovalError)
    }

    fn register(
        &self,
        request: &McpApprovalRequest,
        wait: Duration,
    ) -> Result<oneshot::Receiver<McpApprovalDecision>, ApprovalError> {
        let mut state = self.0.state.lock().map_err(|_| ApprovalError)?;
        if state.events.len() >= MAX_EVENTS
            || state.mcp.len() >= MAX_MCP_REQUESTS
            || state.mcp.contains_key(&request.request_id)
        {
            return Err(ApprovalError);
        }
        let arguments = request.arguments.as_object().ok_or(ApprovalError)?;
        let (decision, receiver) = oneshot::channel();
        state.mcp.insert(
            request.request_id.clone(),
            McpWaiter {
                deadline: Instant::now() + wait,
                decision,
            },
        );
        state.events.push_back(ApprovalEvent::McpRequested(
            datazen_ui_api::McpApprovalRequest {
                request_id: request.request_id.clone(),
                tool: request.tool.clone(),
                connection_id: request.connection_id.clone(),
                database: request.database.clone(),
                namespace: request.namespace.clone(),
                sql: request.sql.clone(),
                arguments: arguments.clone(),
                created_at: request.created_at.clone(),
                expires_at: request.expires_at.clone(),
                timeout_ms: request.timeout_ms,
            },
        ));
        Ok(receiver)
    }

    fn finish_mcp(
        &self,
        request_id: &str,
        decision: WindowMcpDecision,
    ) -> Result<PendingApproval, ApprovalError> {
        let mut state = self.0.state.lock().map_err(|_| ApprovalError)?;
        let waiter = state.mcp.remove(request_id).ok_or(ApprovalError)?;
        let decision = if Instant::now() >= waiter.deadline {
            McpApprovalDecision::Timeout
        } else {
            match decision {
                WindowMcpDecision::AllowOnce => McpApprovalDecision::AllowOnce,
                WindowMcpDecision::Deny => McpApprovalDecision::Deny,
                WindowMcpDecision::Cancel => McpApprovalDecision::Cancel,
                WindowMcpDecision::Timeout => McpApprovalDecision::Timeout,
            }
        };
        waiter.decision.send(decision).map_err(|_| ApprovalError)?;
        let (reply, pending) = mpsc::channel();
        reply
            .send(Ok(ApprovalOutcome::Resolved))
            .map_err(|_| ApprovalError)?;
        Ok(pending)
    }
}

struct RetireMcp<'a> {
    bridge: &'a ApprovalBridge,
    id: &'a str,
}

impl Drop for RetireMcp<'_> {
    fn drop(&mut self) {
        let Ok(mut state) = self.bridge.0.state.lock() else {
            return;
        };
        if state.mcp.remove(self.id).is_none() {
            return;
        }
        let queued = state.events.iter().position(|event| {
            matches!(event, ApprovalEvent::McpRequested(request) if request.request_id == self.id)
        });
        if let Some(index) = queued {
            state.events.remove(index);
        } else {
            state
                .events
                .push_back(ApprovalEvent::McpRetired(self.id.to_owned()));
        }
    }
}

#[async_trait]
impl McpApprovalPort for ApprovalBridge {
    async fn decide(&self, request: &McpApprovalRequest) -> McpApprovalDecision {
        let Ok(expires) = chrono::DateTime::parse_from_rfc3339(&request.expires_at) else {
            return McpApprovalDecision::Deny;
        };
        let Ok(wait) = (expires.with_timezone(&chrono::Utc) - chrono::Utc::now()).to_std() else {
            return McpApprovalDecision::Timeout;
        };
        let wait = wait.min(Duration::from_millis(request.timeout_ms.min(300_000)));
        let Ok(receiver) = self.register(request, wait) else {
            return McpApprovalDecision::Deny;
        };
        let _retire = RetireMcp {
            bridge: self,
            id: &request.request_id,
        };
        match tokio::time::timeout(wait, receiver).await {
            Ok(Ok(decision)) => decision,
            Ok(Err(_)) => McpApprovalDecision::Cancel,
            Err(_) => McpApprovalDecision::Timeout,
        }
    }
}

impl NativeApprovalPort for ApprovalBridge {
    fn poll_approvals(&mut self) -> Vec<ApprovalEvent> {
        self.0
            .state
            .lock()
            .map(|mut state| state.events.drain(..).collect())
            .unwrap_or_default()
    }

    fn submit_decision(
        &mut self,
        decision: ApprovalDecision,
    ) -> Result<PendingApproval, ApprovalError> {
        match decision {
            ApprovalDecision::Mcp {
                request_id,
                decision,
            } => self.finish_mcp(&request_id, decision),
            ai => self.0.ai.get().ok_or(ApprovalError)?(ai),
        }
    }
}
