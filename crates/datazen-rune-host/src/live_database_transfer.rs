//! A detached Transfer window owns a single reviewed database plan.
#[path = "live_database_transfer/execution.rs"]
mod execution;
#[path = "live_database_transfer/plan.rs"]
mod plan;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::HistoryService;
use datazen_ui_api::native_database_transfer::{PlanRequest, Reply, Request};

#[derive(Default)]
pub(super) struct Session(Mutex<State>);

#[derive(Default)]
struct State {
    pending: Option<Arc<AtomicBool>>,
    approved: Option<Approved>,
}

struct Approved {
    request: PlanRequest,
    token: String,
    fingerprint: String,
    destructive: bool,
}

impl Session {
    pub(super) fn queue(&self) -> Option<Arc<AtomicBool>> {
        let mut state = self.0.lock().ok()?;
        if state.pending.is_some() {
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        state.pending = Some(cancelled.clone());
        Some(cancelled)
    }

    pub(super) fn finish(&self, flag: &Arc<AtomicBool>) {
        if let Ok(mut state) = self.0.lock() {
            if state
                .pending
                .as_ref()
                .is_some_and(|pending| Arc::ptr_eq(pending, flag))
            {
                state.pending = None;
            }
        }
    }

    pub(super) fn discard(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.approved = None;
            if let Some(cancelled) = &state.pending {
                cancelled.store(true, Ordering::SeqCst);
            }
        }
    }

    pub(super) fn cancel(&self) -> bool {
        if let Ok(state) = self.0.lock() {
            if let Some(cancelled) = &state.pending {
                cancelled.store(true, Ordering::SeqCst);
                return true;
            }
        }
        false
    }

    pub(super) async fn run(
        &self,
        service: &ConnectionService,
        registry: &DriverRegistry,
        history: &HistoryService,
        request: Request,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        let result = self
            .run_inner(service, registry, history, request, &cancelled)
            .await;
        self.finish(&cancelled);
        result
    }

    async fn run_inner(
        &self,
        service: &ConnectionService,
        registry: &DriverRegistry,
        history: &HistoryService,
        request: Request,
        cancelled: &Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        match request {
            Request::Review(request) => {
                self.0.lock().map_err(|_| UNAVAILABLE)?.approved = None;
                let sides = plan::Sides::load(service, registry, &request).await?;
                let handles = sides.open(&request, false).await?;
                let result = plan::prepare(&sides, &handles, &request).await;
                handles.close(&sides).await;
                let prepared = result?;
                let token = uuid::Uuid::new_v4().to_string();
                let destructive = prepared.job.write_mode.is_destructive();
                let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
                if cancelled.load(Ordering::SeqCst) {
                    return Err("The transfer review was cancelled.".into());
                }
                let response = prepared.review(token.clone(), destructive);
                state.approved = Some(Approved {
                    request,
                    token,
                    fingerprint: prepared.fingerprint,
                    destructive,
                });
                Ok(Reply::Reviewed(response))
            }
            Request::Execute {
                token,
                confirm_destructive,
            } => {
                let approved = {
                    let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
                    let approved = state
                        .approved
                        .as_ref()
                        .filter(|plan| plan.token == token)
                        .ok_or("Review the transfer again before running it.")?;
                    if approved.destructive && !confirm_destructive {
                        return Err("Confirm the destructive target operation first.".into());
                    }
                    state.approved.take().ok_or(UNAVAILABLE)?
                };
                let result =
                    execution::run(service, registry, history, approved, cancelled.clone()).await?;
                Ok(Reply::Applied(result))
            }
        }
    }
}

const UNAVAILABLE: &str = "The transfer review is unavailable.";

#[cfg(test)]
#[path = "live_database_transfer/tests.rs"]
mod tests;
