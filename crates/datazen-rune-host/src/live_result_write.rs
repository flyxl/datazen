use std::collections::HashMap;
use std::sync::Mutex;

use datazen::execution::application::ConnectionUseCases;
use datazen::connection::domain::profile::ProfileRepository;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::table_editing::result_write::{
    self, ResultCellWrite, ResultWriteContext, ResultWriteError,
};
use datazen_ui_api::{
    NativeQueryEditPlan, NativeQueryEdits, NativeQueryEditsOutcome, PlannedStatement,
};

use super::{
    live_query_command::{self, WritableResult},
    LiveSession, QueuedSqlAdmission, RuntimeChunks, RuntimeConnectionUseCases,
};

const STALE: &str =
    "The original result session is unavailable. Run the query again before editing.";

pub(super) struct Lease {
    pub owner: String,
    pub write: WritableResult,
}

#[derive(Default)]
pub(super) struct Leases {
    active: HashMap<String, Lease>,
    edits: HashMap<String, Vec<datazen_ui_api::NativeQueryEdit>>,
}

impl Leases {
    pub(super) fn remember(&mut self, owner: String, write: WritableResult) {
        self.active.insert(
            write.binding.execution_id.as_str().into(),
            Lease { owner, write },
        );
    }

    pub(super) fn edits(&self, id: &str) -> &[datazen_ui_api::NativeQueryEdit] {
        self.edits.get(id).map(Vec::as_slice).unwrap_or_default()
    }

    pub(super) async fn release(&mut self, runtime: &RuntimeConnectionUseCases, id: &str) {
        self.edits.remove(id);
        self.close(runtime, id).await;
    }

    async fn close(&mut self, runtime: &RuntimeConnectionUseCases, id: &str) {
        if let Some(lease) = self.active.remove(id) {
            live_query_command::close_result_session(runtime, lease.write.binding.handle).await;
        }
    }

    pub(super) async fn prune(
        &mut self,
        runtime: &RuntimeConnectionUseCases,
        current: Option<&str>,
    ) {
        let mut removed = Vec::new();
        for (id, lease) in &self.active {
            if Some(lease.owner.as_str()) != current
                || runtime
                    .get_session(
                        crate::host_request_context(),
                        lease.write.binding.handle.clone(),
                    )
                    .await
                    .is_err()
            {
                removed.push(id.clone());
            }
        }
        for id in removed {
            self.close(runtime, &id).await;
        }
    }

    pub(super) async fn commit(
        &mut self,
        runtime: &RuntimeConnectionUseCases,
        profiles: &crate::backend::HostProfiles,
        drivers: &DriverRegistry,
        live: &Mutex<LiveSession>,
        request: NativeQueryEdits,
    ) -> NativeQueryEditsOutcome {
        let mut outcome = NativeQueryEditsOutcome::default();
        let result = async {
            if request.cells.is_empty() {
                return Err("There are no pending result edits.".to_owned());
            }
            let owner = attachment(live).ok_or(STALE)?;
            let lease = self
                .active
                .get(&request.execution_id)
                .filter(|lease| lease.owner == owner)
                .ok_or(STALE)?;
            let context = crate::host_request_context();
            let binding = &lease.write.binding;
            let session = runtime
                .get_session(context, binding.handle.clone())
                .await
                .map_err(|_| STALE)?;
            let profile = profiles
                .get(context, session.connection_id.clone())
                .await
                .map_err(|_| STALE)?
                .filter(|profile| profile.enabled)
                .ok_or(STALE)?;
            if profile.read_only {
                return Err("The connection is read-only.".to_owned());
            }
            let driver = drivers
                .get_sql_driver_by_name(&profile.driver_id)
                .await
                .ok_or(STALE)?;
            let chunks = RuntimeChunks {
                runtime: std::sync::Arc::new(runtime.clone()),
            };
            if request
                .cells
                .iter()
                .any(|cell| lease.write.keys.contains(&cell.column))
            {
                return Err("Primary keys cannot be changed in query results.".to_owned());
            }
            let mut statements = Vec::new();
            for cell in request.cells {
                if attachment(live).as_deref() != Some(owner.as_str()) {
                    return Err(STALE.into());
                }
                let value = serde_json::from_value(cell.value.clone())
                    .map_err(|_| "The edited value is invalid.")?;
                let context = ResultWriteContext {
                    runtime,
                    artifacts: &chunks,
                    request: context,
                    driver: driver.as_ref(),
                    connection_id: session.connection_id.as_str(),
                    config_revision: datazen::shared::id::Counter::new(
                        profile.config_revision.get(),
                    ),
                    read_only: profile.read_only,
                };
                let edit = ResultCellWrite {
                    binding: binding.clone(),
                    statement_index: 0,
                    row_index: cell.row,
                    column: cell.column.clone(),
                    value,
                };
                if request.preview {
                    statements.push(
                        result_write::preview_query_result_cell(context, edit)
                            .await
                            .map_err(safe_error)?,
                    );
                } else {
                    result_write::commit_query_result_cell(context, edit)
                        .await
                        .map_err(safe_error)?;
                    let saved = self.edits.entry(request.execution_id.clone()).or_default();
                    if let Some(previous) = saved
                        .iter_mut()
                        .find(|edit| edit.row == cell.row && edit.column == cell.column)
                    {
                        *previous = cell;
                    } else {
                        saved.push(cell);
                    }
                    outcome.applied += 1;
                }
            }
            if request.preview {
                let first = statements
                    .first()
                    .ok_or("There are no pending result edits.")?;
                if statements
                    .iter()
                    .any(|statement| statement.table != first.table)
                {
                    return Err("Result edits no longer share the same verified relation.".into());
                }
                let mut fingerprint = first.fingerprint.clone();
                if statements.len() > 1 {
                    fingerprint.push_str(&format!(" (+{})", statements.len() - 1));
                }
                outcome.plan = Some(NativeQueryEditPlan {
                    table: first.table.clone(),
                    fingerprint,
                    updates: statements
                        .into_iter()
                        .map(|statement| PlannedStatement {
                            sql_template: statement.sql_template,
                            parameter_summary: statement.parameter_summary,
                        })
                        .collect(),
                });
            }
            Ok(())
        }
        .await;
        outcome.error = result.err();
        outcome
    }
}

pub(super) fn attachment(live: &Mutex<LiveSession>) -> Option<String> {
    QueuedSqlAdmission::capture(live).attachment_digest(b"datazen-native-result-write")
}

fn safe_error(error: ResultWriteError) -> String {
    match error {
        ResultWriteError::Validation(message) => message,
        ResultWriteError::Runtime(_) => STALE.into(),
        _ => "The edit failed. Inspect the original session before retrying.".into(),
    }
}
