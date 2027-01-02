//! Saved dashboard draft leases, exact source checks, and authorized edits.
use super::*;

pub(super) struct BasicDashboardSqlPreflight {
    pub(super) lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    pub(super) board: crate::dashboards::stock_sql_add::BoardLease,
    pub(super) session: QueuedSqlOwner,
    pub(super) databases: datazen_ui_api::native_dashboard_sql_add::DatabaseOptions,
    pub(super) profile_revision: u64,
}

pub(super) fn same_basic_dashboard_sql_source(
    original: &QueuedSqlOwner,
    original_namespace: &str,
    original_revision: u64,
    current: Option<&QueuedSqlOwner>,
    namespace: Option<&str>,
    profile_revision: u64,
) -> bool {
    !original_namespace.trim().is_empty()
        && current == Some(original)
        && namespace == Some(original_namespace)
        && profile_revision == original_revision
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(super) struct NativeManualReportDraft {
    pub(super) id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    pub(super) lease: crate::dashboards::native_widget_edit::ReportLease,
    pub(super) owner: QueuedSqlOwner,
    pub(super) main: String,
    pub(super) profile: [u8; 32],
    pub(super) revisions: std::collections::HashMap<String, [u8; 32]>,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(super) struct NativeCapturedReportDraft {
    pub(super) id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    pub(super) lease: crate::dashboards::native_widget_edit::ReportLease,
    pub(super) owner: QueuedSqlOwner,
    pub(super) main: String,
    pub(super) profile: [u8; 32],
    pub(super) sources:
        std::collections::HashMap<String, (crate::dashboards::CapturedAddSource, [u8; 32])>,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(super) struct NativePendingQueryDraft {
    pub(super) id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    pub(super) lease: crate::dashboards::pending_query_report::PendingLease,
    pub(super) owner: QueuedSqlOwner,
    pub(super) main: String,
    pub(super) profile: [u8; 32],
}

impl LiveAdapter {
    // Linux only: other platforms do not yet have a verified real gate.
    #[cfg(target_os = "linux")]
    pub(super) fn commit_basic_dashboard_sql_draft(
        &mut self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        query: &str,
    ) -> Result<u64, String> {
        if title.trim().is_empty() {
            return Err("a widget needs a title".into());
        }
        if query.trim().is_empty() {
            return Err("a widget needs SQL".into());
        }
        let live = self.session.lock().map_err(|_| "SQL session unavailable")?;
        let draft = self
            .basic_dashboard_sql_preflight
            .as_mut()
            .filter(|draft| &draft.lease == lease)
            .ok_or("report draft is no longer current")?;
        let owner = QueuedSqlAdmission::snapshot(&live);
        let namespace = draft
            .databases
            .default
            .as_ref()
            .ok_or("Select a database for this report.")?;
        let current_namespace = live
            .catalog_databases
            .contains(namespace)
            .then_some(namespace.as_str());
        if !same_basic_dashboard_sql_source(
            &draft.session,
            namespace,
            draft.profile_revision,
            owner.as_ref(),
            current_namespace,
            self.profiles.revision_of(&draft.session.connection),
        ) {
            return Err("report draft source changed".into());
        }
        // No recipe writes until the exact board is revalidated with the gate held.
        // Busy/stale preflight retains the draft. After entering the two-file
        // write, consume it even on error: retry could create another orphan.
        self.dashboard_store
            .stock_add_hold_writer(&mut draft.board)
            .map_err(|e| format!("dashboard save preflight failed: {e}"))?;
        let draft = self
            .basic_dashboard_sql_preflight
            .take()
            .ok_or("report draft is no longer current")?;
        let board_id = draft.board.board_id().to_owned();
        let host = crate::dashboards::HostWidgets::new(
            Arc::clone(&self.workflows),
            Arc::clone(&self.dashboard_store),
        )
        .with_report_database(draft.databases.default)
        .with_stock_add(draft.board);
        let result = futures_executor::block_on(create_widget_from_sql(
            &crate::dashboards::host_scope(),
            &host,
            &board_id,
            &draft.session.connection,
            query,
            Some(title.trim().to_owned()),
            if board_id == crate::dashboards::DEFAULT_DASHBOARD_ID {
                crate::dashboards::form_view_mode()
            } else {
                ViewMode::Table
            },
            None,
        ))
        .map_err(|error| error.to_string());
        drop(host);
        drop(live);
        result.map(|saved| crate::dashboards::widget_ui_id(&saved.widget.id))
    }

    #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
    pub(super) fn prepare_selected_basic_dashboard_sql_draft(
        &mut self,
        board_id: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        let board = self
            .dashboard_store
            .selected_basic_add_lease(board_id)
            .map_err(|_| Error::Unavailable)?;
        self.prepare_basic_dashboard_sql_draft_for_lease(board)
    }

    pub(super) fn prepare_basic_dashboard_sql_draft_for_lease(
        &mut self,
        board: crate::dashboards::stock_sql_add::BoardLease,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{Error, LeaseId};
        if self.basic_dashboard_sql_preflight.is_some() {
            return Err(Error::Refused);
        }
        let live = self.session.lock().map_err(|_| Error::Unavailable)?;
        let session = QueuedSqlAdmission::snapshot(&live)
            .filter(|owner| !owner.connection.trim().is_empty())
            .ok_or(Error::Unavailable)?;
        let databases = live.report_database_options();
        if databases.names.is_empty() {
            return Err(Error::Unavailable);
        }
        let profile_revision = self.profiles.revision_of(&session.connection);
        let lease = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        self.basic_dashboard_sql_preflight = Some(BasicDashboardSqlPreflight {
            lease: lease.clone(),
            board,
            session,
            databases,
            profile_revision,
        });
        Ok(lease)
    }
}

pub(super) enum DashboardTitleLease {
    Existing(crate::dashboards::native_widget_edit::TitleLease),
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    Legacy(legacy_dashboard_report::TitleJob),
}

impl LiveAdapter {
    pub(super) fn edit_retained_dashboard_presentation(
        &mut self,
        lease_id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        config: &datazen_ui_api::ChartConfig,
        display: datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay,
    ) -> Result<
        datazen_ui_api::NativeDashboardQueryChartConfigOutcome,
        datazen_ui_api::NativeDashboardQueryChartConfigUpdateError,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::Source;
        use datazen_ui_api::{
            NativeDashboardQueryChartConfigOutcome as Outcome,
            NativeDashboardQueryChartConfigUpdateError as Error,
        };
        if !self.dashboard_widget_title.as_ref().is_some_and(|(id, l)| {
            *id == lease_id
                && matches!(l, DashboardTitleLease::Existing(l)
                if matches!(&l.target.source, Source::QueryChart { .. }))
        }) {
            return Err(Error::Stale);
        }
        let Some((_, DashboardTitleLease::Existing(lease))) = self.dashboard_widget_title.take()
        else {
            return Err(Error::Stale);
        };
        let widget = lease.target.widget_id.clone();
        let result = self.dashboard_store.edit_retained_presentation(
            lease,
            title,
            config,
            display,
            |source| {
                self.verify_retained_dashboard_view_artifact(source)
                    .is_some()
            },
        )?;
        if matches!(result, Outcome::Updated { .. }) {
            self.query_dashboard.forget_chart(&widget);
        }
        Ok(result)
    }
}
