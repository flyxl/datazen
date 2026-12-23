//! A detached Transfer window owns a single reviewed database plan.
#[path = "live_database_transfer/execution.rs"]
mod execution;
#[path = "live_database_transfer/job_runtime.rs"]
mod job_runtime;
#[path = "live_database_transfer/plan.rs"]
mod plan;
#[path = "live_database_transfer/recovery.rs"]
mod recovery;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::{HistoryService, MigrationRunFilter, MigrationRunRecord};
use datazen::jobs::JobHost;
use datazen_ui_api::native_database_transfer::{PlanRequest, Reply, Request};
use datazen_ui_api::native_transfer::{MigrationOperation, TransferEndpoint};
use sha2::{Digest, Sha256};

use crate::history::{
    transfer_recovery_parent, unresolved_transfer_matches, UNCONFIRMED_TRANSFER_TARGET,
};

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
    recovery: Option<(MigrationRunRecord, Vec<usize>)>,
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
        jobs: &JobHost,
        request: Request,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        let result = self
            .run_inner(service, registry, history, jobs, request, &cancelled)
            .await;
        self.finish(&cancelled);
        result
    }

    async fn run_inner(
        &self,
        service: &ConnectionService,
        registry: &DriverRegistry,
        history: &HistoryService,
        jobs: &JobHost,
        request: Request,
        cancelled: &Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        match request {
            Request::Review(mut request) => {
                self.0.lock().map_err(|_| UNAVAILABLE)?.approved = None;
                let sides = plan::Sides::load(service, registry, &request).await?;
                let handles = sides.open(&request, false).await?;
                let mut recovery = None;
                let mut result = async {
                    if let Some(run) = unresolved_target_run(history, &request.target).await? {
                        let (message, remaining) =
                            recovery::inspect(&sides, &handles.target, &run).await;
                        let Some(remaining) =
                            remaining.filter(|_| recovery::can_review_recovery(&run))
                        else {
                            return Err(message);
                        };
                        let original = plan::prepare(&sides, &handles, &request).await?;
                        let original_scope = recovery::insert_plan(&original, &request)?;
                        if original_scope.is_none()
                            || original_scope.as_ref()
                                != run
                                    .transfer_recovery_scope
                                    .as_ref()
                                    .and_then(|scope| scope.insert_plan.as_ref())
                        {
                            return Err(message);
                        }
                        let selected: std::collections::HashSet<_> = remaining
                            .iter()
                            .map(|ordinal| original.job.tables[ordinal - 1].source_table.as_str())
                            .collect();
                        request
                            .tables
                            .retain(|mapping| selected.contains(mapping.source_table.as_str()));
                        recovery = Some((run, remaining));
                    }
                    plan::prepare(&sides, &handles, &request).await
                }
                .await;
                if let Ok(prepared) = &mut result {
                    prepared
                        .estimate_preview_rows(&sides, &handles.source, cancelled)
                        .await;
                }
                handles.close(&sides).await;
                let prepared = result?;
                let token = uuid::Uuid::new_v4().to_string();
                let destructive = prepared.job.write_mode.is_destructive();
                let mut state = self.0.lock().map_err(|_| UNAVAILABLE)?;
                if cancelled.load(Ordering::SeqCst) {
                    return Err("The transfer review was cancelled.".into());
                }
                let mut response = prepared.review(token.clone(), destructive);
                if recovery.is_some() {
                    response.warnings.push(
                        "Recovery will transfer tables that rolled back or never started. Previously committed tables are excluded.".into(),
                    );
                }
                state.approved = Some(Approved {
                    request,
                    token,
                    fingerprint: prepared.fingerprint,
                    destructive,
                    recovery,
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
                let result = execution::run(
                    service,
                    registry,
                    history,
                    jobs,
                    approved,
                    cancelled.clone(),
                )
                .await?;
                Ok(Reply::Applied(result))
            }
        }
    }
}

const UNAVAILABLE: &str = "The transfer review is unavailable.";

fn recovery_target_digest(target: &TransferEndpoint) -> String {
    let mut digest = Sha256::new();
    digest.update(b"datazen/native-transfer/recovery-target/v1\0");
    // Plans can change foreign-key dependencies across schemas. Keep the
    // fence at the driver-verified physical database boundary.
    digest.update(target.identity.as_bytes());
    format!("{:x}", digest.finalize())
}

async fn unresolved_target_run(
    history: &HistoryService,
    target: &TransferEndpoint,
) -> Result<Option<MigrationRunRecord>, String> {
    let filter = MigrationRunFilter {
        operation: Some(MigrationOperation::DataTransfer.as_str().into()),
        ..Default::default()
    };
    let target_digest = recovery_target_digest(target);
    let mut offset = 0;
    let mut unresolved = Vec::new();
    let mut recovered = std::collections::HashSet::new();
    loop {
        let page = history
            .list_migration_runs(&filter, offset, 100)
            .await
            .map_err(|_| "Could not check transfer recovery history.")?;
        let item_count = page.items.len() as u64;
        for run in page.items {
            if run.outcome == "success" {
                if let Some(parent) = transfer_recovery_parent(&run) {
                    recovered.insert(parent.to_owned());
                }
            }
            if unresolved_transfer_matches(
                &run,
                &target_digest,
                Some(target.connection_id.as_str()),
            ) {
                unresolved.push(run);
            }
        }
        if item_count == 0 || offset + item_count >= page.total {
            return Ok(unresolved
                .into_iter()
                .find(|run| !recovered.contains(&run.id)));
        }
        offset += item_count;
    }
}

#[cfg(test)]
#[path = "live_database_transfer/tests.rs"]
mod tests;
