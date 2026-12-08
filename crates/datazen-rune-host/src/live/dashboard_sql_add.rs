//! Capture one live SQL session and visible board per opening. No SQL or
//! network call is dispatched by either step.
use super::*;
use datazen_ui_api::native_dashboard_sql_add::{Error, LeaseId, Prepared, Request};
pub(super) struct Draft {
    pub(super) id: LeaseId,
    board: crate::dashboards::stock_sql_add::BoardLease,
    owner: QueuedSqlOwner,
    profile_revision: u64,
    databases: Vec<String>,
    #[cfg(all(
        target_os = "linux",
        feature = "native-workflow-widget-run",
        feature = "native-legacy-dashboard-report"
    ))]
    preview_database: Option<String>,
}

impl LiveSession {
    pub(super) fn report_database_options(
        &self,
    ) -> datazen_ui_api::native_dashboard_sql_add::DatabaseOptions {
        let mut names = self.dashboard_databases.clone();
        names.retain(|name| !name.trim().is_empty());
        names.sort();
        names.dedup();
        let default = self
            .database
            .as_ref()
            .filter(|name| self.dashboard_save_database_verified && names.contains(name))
            .cloned();
        datazen_ui_api::native_dashboard_sql_add::DatabaseOptions { names, default }
    }
}

impl LiveAdapter {
    pub(super) fn prepare_stock_add(&mut self, board_id: &str) -> Result<Prepared, Error> {
        self.dashboard_sql_add_draft = None;
        let session = self.session.lock().map_err(|_| Error::Unavailable)?;
        let owner = QueuedSqlAdmission::snapshot(&session)
            .filter(|o| !o.connection.trim().is_empty())
            .ok_or(Error::Unavailable)?;
        let database_options = session.report_database_options();
        if database_options.names.is_empty() {
            return Err(Error::Unavailable);
        }
        #[cfg(all(
            target_os = "linux",
            feature = "native-workflow-widget-run",
            feature = "native-legacy-dashboard-report"
        ))]
        let preview_database = (board_id == crate::dashboards::DEFAULT_DASHBOARD_ID
            && session.dashboard_save_database_verified)
            .then(|| legacy_dashboard_report::current_sql(&session))
            .flatten()
            .map(|(_, name, _, _)| name);
        #[cfg(not(all(
            target_os = "linux",
            feature = "native-workflow-widget-run",
            feature = "native-legacy-dashboard-report"
        )))]
        let preview_database = None;
        let profile_revision = self.profiles.revision_of(&owner.connection);
        let board = self
            .dashboard_store
            .report_add_lease(board_id)
            .map_err(|_| Error::Unavailable)?;
        let id = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        let prepared = Prepared {
            lease: id.clone(),
            board_id: board_id.to_owned(),
            connection_id: owner.connection.clone(),
            database_options: database_options.clone(),
            preview_database: preview_database.clone(),
        };
        self.dashboard_sql_add_draft = Some(Draft {
            id,
            board,
            owner,
            profile_revision,
            databases: database_options.names,
            #[cfg(all(
                target_os = "linux",
                feature = "native-workflow-widget-run",
                feature = "native-legacy-dashboard-report"
            ))]
            preview_database,
        });
        Ok(prepared)
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-workflow-widget-run",
        feature = "native-legacy-dashboard-report"
    ))]
    pub(super) fn preview_stock_add_columns(
        &self,
        lease: &LeaseId,
        requested_database: &str,
        sql: &str,
    ) -> Result<Vec<String>, Error> {
        use datazen_driver_api::retained_report::ScalarReportProjection;
        let draft = self
            .dashboard_sql_add_draft
            .as_ref()
            .filter(|d| &d.id == lease)
            .ok_or(Error::Stale)?;
        if draft.preview_database.as_deref() != Some(requested_database) {
            return Err(Error::Unavailable);
        }
        let plan = crate::dashboards::stock_scalar_plan(sql).ok_or(Error::InvalidInput)?;
        let plan = ScalarReportProjection {
            table: plan.table,
            primary_key: plan.primary_key,
            additional: plan.additional,
            limit: plan.limit,
        };
        let repo = self.rename_repository.as_ref().ok_or(Error::Unavailable)?;
        let snapshot = || {
            let session = self.session.lock().map_err(|_| Error::Unavailable)?;
            let (owner, database, source, handle) =
                legacy_dashboard_report::current_sql(&session).ok_or(Error::Unavailable)?;
            if owner != draft.owner
                || database != requested_database
                || !draft
                    .databases
                    .iter()
                    .any(|name| name == requested_database)
            {
                return Err(Error::Stale);
            }
            let ticket = session
                .opened_report_profile
                .as_ref()
                .cloned()
                .ok_or(Error::Unavailable)?;
            if !legacy_dashboard_report::source_current(repo, &ticket) {
                return Err(Error::Stale);
            }
            Ok((source, handle, ticket))
        };
        self.dashboard_store
            .stock_add_board(&draft.board)
            .map_err(|_| Error::Stale)?;
        let revision = self.profiles.revision_of(&draft.owner.connection);
        if revision != draft.profile_revision {
            return Err(Error::Stale);
        }
        let (source, handle, ticket) = snapshot()?;
        let (columns, proof) = self.sync_runtime.block_on(async {
            let proof = source.open(&handle).await.map_err(|_| Error::Unavailable)?;
            let columns = proof
                .preview_scalar_columns(&handle, &plan)
                .await
                .map_err(|_| Error::Unavailable)?;
            Ok::<_, Error>((columns, proof))
        })?;
        let (current, _, current_ticket) = snapshot()?;
        self.dashboard_store
            .stock_add_board(&draft.board)
            .map_err(|_| Error::Stale)?;
        if !Arc::ptr_eq(&source, &current)
            || !Arc::ptr_eq(&ticket, &current_ticket)
            || self.profiles.revision_of(&draft.owner.connection) != revision
            || !proof.still_current()
            || !columns
                .iter()
                .eq(std::iter::once(&plan.primary_key).chain(&plan.additional))
        {
            return Err(Error::Stale);
        }
        Ok(columns)
    }

    pub(super) fn save_stock_add(&mut self, request: Request) -> Result<String, Error> {
        let draft = self
            .dashboard_sql_add_draft
            .as_ref()
            .filter(|d| d.id == request.lease)
            .ok_or(Error::Stale)?;
        if !draft.databases.contains(&request.database) {
            return Err(Error::InvalidInput);
        }
        #[cfg(all(
            target_os = "linux",
            feature = "native-workflow-widget-run",
            feature = "native-legacy-dashboard-report"
        ))]
        if draft.preview_database.as_deref() == Some(request.database.as_str())
            && request.view_mode == datazen_ui_api::dashboard_types::ViewMode::Chart
            && crate::dashboards::stock_scalar_plan(&request.sql).is_some()
        {
            let config = request.chart_config.as_ref().ok_or(Error::InvalidInput)?;
            let columns =
                self.preview_stock_add_columns(&request.lease, &request.database, &request.sql)?;
            let contains = |name: &String| columns.contains(name);
            if !config.x_axis.as_ref().is_some_and(contains)
                || config.y_axes.is_empty()
                || !config.y_axes.iter().all(contains)
                || config.group_by.as_ref().is_some_and(|g| !contains(g))
                || config
                    .y_axes
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != config.y_axes.len()
            {
                return Err(Error::InvalidInput);
            }
        }
        let session = self.session.lock().map_err(|_| Error::Unavailable)?;
        if request.board_id != draft.board.board_id()
            || request.connection_id != draft.owner.connection
            || QueuedSqlAdmission::snapshot(&session).as_ref() != Some(&draft.owner)
            || self.profiles.revision_of(&draft.owner.connection) != draft.profile_revision
            || !session.dashboard_databases.contains(&request.database)
        {
            return Err(Error::Stale);
        }
        if request.sql.len() > 1024 * 1024
            || request.sql.trim().is_empty()
            || request.sql.contains('\0')
            || request.title.as_deref().is_some_and(|t| {
                datazen_ui_api::native_dashboard_widget_edit::validate_title(t).is_err()
            })
        {
            return Err(Error::InvalidInput);
        }
        let chart = request
            .chart_config
            .map(|c| {
                if c.time_domain.is_some()
                    || c.time_ticks.is_some()
                    || c.y_axes.len() > 256
                    || c.y_axes
                        .iter()
                        .chain(c.x_axis.iter())
                        .chain(c.group_by.iter())
                        .chain(std::iter::once(&c.color_scheme))
                        .any(|s| s.len() > 1024 || s.chars().any(char::is_control))
                {
                    return Err(Error::InvalidInput);
                }
                let raw = serde_json::to_value(c).map_err(|_| Error::InvalidInput)?;
                serde_json::from_value::<datazen::dashboard::domain::types::ChartConfig>(raw)
                    .map_err(|_| Error::InvalidInput)
            })
            .transpose()?;
        let mut draft = self.dashboard_sql_add_draft.take().ok_or(Error::Stale)?;
        if draft.board.requires_writer() {
            self.dashboard_store
                .stock_add_hold_writer(&mut draft.board)
                .map_err(|_| Error::Stale)?;
        }
        let host = crate::dashboards::HostWidgets::new(
            Arc::new(self.workflow_edit_store.stock_add_registry()),
            Arc::clone(&self.dashboard_store),
        )
        .with_report_database(Some(request.database))
        .with_stock_add(draft.board);
        let view = match request.view_mode {
            datazen_ui_api::dashboard_types::ViewMode::Chart => ViewMode::Chart,
            datazen_ui_api::dashboard_types::ViewMode::Table => ViewMode::Table,
        };
        let result = futures_executor::block_on(create_widget_from_sql(
            &crate::dashboards::host_scope(),
            &host,
            &request.board_id,
            &request.connection_id,
            &request.sql,
            request.title.map(|t| t.trim().to_owned()),
            view,
            chart,
        ))
        .map_err(|_| Error::PersistFailed)?;
        // Keep the same owner locked through the commit; no reconnect/retry.
        drop(session);
        Ok(result.widget.id)
    }
}
