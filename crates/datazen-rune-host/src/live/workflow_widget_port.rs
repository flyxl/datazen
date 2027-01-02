//! Queue and qualify existing Native workflow widget requests.
use super::*;

impl LiveAdapter {
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn request_native_workflow_widget_run(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<uuid::Uuid>>> {
        let (reply, subscription) = tokio::sync::oneshot::channel();
        self.queue_native_workflow_widget(
            board,
            widget,
            workflow,
            NativeWorkflowWidgetJob::Run(reply),
        )?;
        Some(subscription)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn request_native_workflow_widget_capability(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        let (reply, subscription) = tokio::sync::oneshot::channel();
        self.queue_native_workflow_widget(
            board,
            widget,
            workflow,
            NativeWorkflowWidgetJob::Check(reply),
        )?;
        Some(subscription)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn queue_native_workflow_widget(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        operation: NativeWorkflowWidgetJob,
    ) -> Option<()> {
        let anchor = self
            .startup_diagnostics
            .as_ref()?
            .profile
            .try_clone_current()?;
        let (owner, main_id) = self.native_workflow_widget_owner()?;
        let intent = crate::dashboards::workflow_widget_history::RunIntent::prepare(
            anchor,
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            board,
            widget,
            workflow,
            &main_id,
        )?;
        intent.admits_recipe(
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            &owner.connection,
        )?;
        self.jobs
            .lock()
            .ok()?
            .send(HostJob::RunNativeWorkflowWidget {
                intent,
                owner,
                main_id,
                operation,
            })
            .ok()?;
        Some(())
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn native_workflow_widget_owner(&self) -> Option<(QueuedSqlOwner, String)> {
        let live = self.session.lock().ok()?;
        let provider = local_db::driver();
        if !live.read_only
            || live.database.as_deref() != Some(local_db::CATALOG)
            || !Arc::ptr_eq(live.driver.as_ref()?, &provider)
        {
            return None;
        }
        Some((
            QueuedSqlAdmission::snapshot(&live)?,
            live.opened_file_identity.clone()?,
        ))
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn read_native_workflow_widget_terminal(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        execution: uuid::Uuid,
    ) -> Option<Vec<i64>> {
        let (owner, main_id) = self.native_workflow_widget_owner()?;
        let anchor = self
            .startup_diagnostics
            .as_ref()?
            .profile
            .try_clone_current()?;
        let intent = crate::dashboards::workflow_widget_history::RunIntent::prepare(
            anchor,
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            board,
            widget,
            workflow,
            &main_id,
        )?;
        intent
            .read(
                &self.data_dir,
                &self.dashboard_store,
                &self.workflow_edit_store,
                &owner.connection,
                execution,
                || {
                    self.native_workflow_widget_owner()
                        .is_some_and(|(live, id)| live == owner && id == main_id)
                },
            )
            .map(|table| table.rows)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn list_native_workflow_widget_terminals(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<Vec<crate::dashboards::workflow_widget_history::RunSummary>> {
        let (owner, main_id) = self.native_workflow_widget_owner()?;
        let anchor = self
            .startup_diagnostics
            .as_ref()?
            .profile
            .try_clone_current()?;
        let intent = crate::dashboards::workflow_widget_history::RunIntent::prepare(
            anchor,
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            board,
            widget,
            workflow,
            &main_id,
        )?;
        intent.list(
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            &owner.connection,
            || {
                self.native_workflow_widget_owner()
                    .is_some_and(|(live, id)| live == owner && id == main_id)
            },
        )
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(super) fn run_worker_job(
    runtime: &tokio::runtime::Runtime,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_data_dir: &Path,
    worker_dashboard_store: &Arc<crate::dashboards::FileDashboardStore>,
    worker_workflow_store: &Arc<crate::dashboards::FileWorkflowStore>,
    worker_workflow_widget_physical: &Arc<
        Mutex<
            Option<(
                workflow_widget_ui::Ticket,
                Arc<datazen_driver_bundle::file::ProjectionMainProof>,
            )>,
        >,
    >,
    workflow_projection_proof: &mut Option<(
        workflow_widget_ui::Ticket,
        QueuedSqlOwner,
        Arc<datazen_driver_bundle::file::ProjectionMainProof>,
    )>,
    intent: crate::dashboards::workflow_widget_history::RunIntent,
    owner: QueuedSqlOwner,
    main_id: String,
    operation: NativeWorkflowWidgetJob,
) {
    let read_session = || {
        let live = worker_session.lock().ok()?;
        if QueuedSqlAdmission::snapshot(&live).as_ref() != Some(&owner)
            || !live.read_only
            || live.database.as_deref() != Some(local_db::CATALOG)
            || live.opened_file_identity.as_ref() != Some(&main_id)
        {
            return None;
        }
        Some((live.driver.clone()?, live.handle.clone()?))
    };
    match operation {
        NativeWorkflowWidgetJob::Interactive {
            operation,
            ticket,
            reply,
        } => {
            use workflow_widget_ui::{Operation, Outcome};
            let result = read_session()
                .and_then(|(driver, handle)| {
                    if intent.ticket(owner.generation, &owner.handle_id, &owner.pool_id) != ticket {
                        return None;
                    }
                    let current = || read_session().is_some();
                    let definition_store = worker_workflow_store;
                    let dashboard_store = worker_dashboard_store;
                    let data = worker_data_dir;
                    let connection = &owner.connection;
                    match operation {
                        Operation::Check => {
                            *workflow_projection_proof = None;
                            *worker_workflow_widget_physical.lock().ok()? = None;
                            let physical = runtime.block_on(intent.preflight(
                                data,
                                dashboard_store,
                                definition_store,
                                connection,
                                &driver,
                                &handle,
                                current,
                            ))?;
                            let scoped = worker_session
                                .lock()
                                .ok()
                                .and_then(|live| QueuedSqlAdmission::snapshot(&live))?;
                            if scoped != owner {
                                return None;
                            }
                            let latest = if intent.pending_report {
                                let current = || current() && physical.still_current();
                                match intent
                                    .list(
                                        data,
                                        dashboard_store,
                                        definition_store,
                                        connection,
                                        current,
                                    )?
                                    .first()
                                {
                                    Some(row) => {
                                        let exact = row.execution;
                                        let table = intent.read(
                                            data,
                                            dashboard_store,
                                            definition_store,
                                            connection,
                                            exact,
                                            current,
                                        )?;
                                        Some((exact.to_string(), table))
                                    }
                                    None => None,
                                }
                            } else {
                                None
                            };
                            let physical = Arc::new(physical);
                            *worker_workflow_widget_physical.lock().ok()? =
                                Some((ticket, physical.clone()));
                            *workflow_projection_proof = Some((ticket, scoped, physical));
                            if intent.pending_report {
                                Some(Outcome::QualifiedPending { ticket, latest })
                            } else {
                                Some(Outcome::Qualified(ticket))
                            }
                        }
                        Operation::Run(proof) if proof == ticket => {
                            let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                            if qualified != &ticket || !physical.still_current() {
                                return None;
                            }
                            let execution = runtime.block_on(intent.run(
                                data,
                                dashboard_store,
                                definition_store,
                                connection,
                                &driver,
                                &handle,
                                physical,
                                current,
                            ))?;
                            let table = intent.read(
                                data,
                                dashboard_store,
                                definition_store,
                                connection,
                                execution,
                                current,
                            )?;
                            physical.still_current().then_some(Outcome::Completed {
                                execution: execution.to_string(),
                                table,
                            })
                        }
                        Operation::History(proof) if proof == ticket => {
                            let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                            if qualified != &ticket || !physical.still_current() {
                                return None;
                            }
                            let list = intent.list(
                                data,
                                dashboard_store,
                                definition_store,
                                connection,
                                current,
                            )?;
                            physical.still_current().then_some(Outcome::History(
                                list.into_iter()
                                    .map(|r| workflow_widget_ui::RunSummary {
                                        execution: r.execution.to_string(),
                                        completed_at_ms: r.completed_at_ms,
                                        row_count: r.row_count,
                                    })
                                    .collect(),
                            ))
                        }
                        Operation::Detail(proof, id) if proof == ticket => {
                            let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                            if qualified != &ticket || !physical.still_current() {
                                return None;
                            }
                            let execution = uuid::Uuid::parse_str(&id).ok()?;
                            if execution.to_string() != id {
                                return None;
                            }
                            let table = intent.read(
                                data,
                                dashboard_store,
                                definition_store,
                                connection,
                                execution,
                                current,
                            )?;
                            physical.still_current().then_some(Outcome::Detail {
                                execution: id,
                                table,
                            })
                        }
                        _ => None,
                    }
                })
                .unwrap_or(Outcome::Unavailable);
            let _ = reply.send(result);
        }
        NativeWorkflowWidgetJob::Check(reply) => {
            let qualified = read_session()
                .and_then(|(driver, handle)| {
                    runtime.block_on(intent.preflight(
                        worker_data_dir,
                        worker_dashboard_store,
                        worker_workflow_store,
                        &owner.connection,
                        &driver,
                        &handle,
                        || read_session().is_some(),
                    ))
                })
                .is_some();
            let _ = reply.send(qualified);
        }
        NativeWorkflowWidgetJob::Run(reply) => {
            let result = read_session().and_then(|(driver, handle)| {
                let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                if &intent.ticket(owner.generation, &owner.handle_id, &owner.pool_id) != qualified {
                    return None;
                }
                runtime.block_on(intent.run(
                    worker_data_dir,
                    worker_dashboard_store,
                    worker_workflow_store,
                    &owner.connection,
                    &driver,
                    &handle,
                    physical,
                    || read_session().is_some(),
                ))
            });
            let _ = reply.send(result);
        }
    }
}
