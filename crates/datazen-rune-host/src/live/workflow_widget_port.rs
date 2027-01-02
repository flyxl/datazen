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
