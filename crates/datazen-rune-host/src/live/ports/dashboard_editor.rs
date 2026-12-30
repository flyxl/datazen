use super::*;
use datazen_ui_api::ports::DashboardPort;

impl datazen_ui_api::ports::DashboardEditorPort for LiveAdapter {
    fn supports_retained_dashboard_presentation_edit(&self) -> bool {
        true
    }

    fn commit_retained_dashboard_presentation(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        config: &datazen_ui_api::ChartConfig,
        display: datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay,
    ) -> Result<
        datazen_ui_api::NativeDashboardQueryChartConfigOutcome,
        datazen_ui_api::NativeDashboardQueryChartConfigUpdateError,
    > {
        self.edit_retained_dashboard_presentation(lease, title, config, display)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn supports_native_dashboard_report_create(&self) -> bool {
        self.native_workflow_widget_owner().is_some()
            && self
                .startup_diagnostics
                .as_ref()
                .is_some_and(|diag| diag.profile.workflow_projection_store_revision().is_some())
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn prepare_native_dashboard_report(
        &mut self,
        board: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::PreparedReport,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen::workflow::domain::model::WorkflowVisibility;
        use datazen_ui_api::native_dashboard_widget_edit::{
            Error, LeaseId, PreparedReport, WorkflowChoice,
        };
        self.dashboard_manual_report = None;
        let (owner, main) = self
            .native_workflow_widget_owner()
            .ok_or(Error::Unavailable)?;
        let anchor = self
            .startup_diagnostics
            .as_ref()
            .and_then(|d| d.profile.try_clone_current())
            .ok_or(Error::Unavailable)?;
        let profile = anchor
            .workflow_projection_store_revision()
            .ok_or(Error::Unavailable)?;
        let scope = crate::dashboards::host_scope();
        let lease = self.dashboard_store.prepare_manual_report(&scope, board)?;
        let mut revisions = std::collections::HashMap::new();
        let mut choices = Vec::new();
        let records = self
            .workflows
            .store()
            .list_workflows(&scope, WorkflowVisibility::User)
            .map_err(|_| Error::Unavailable)?;
        if records.len() > 128 {
            return Err(Error::Refused);
        }
        for row in records {
            let Some(revision) =
                crate::dashboards::workflow_widget_history::manual_report_source_revision(
                    &anchor,
                    &self.data_dir,
                    &self.workflow_edit_store,
                    &row.id,
                    &owner.connection,
                )
            else {
                continue;
            };
            if revisions.insert(row.id.clone(), revision).is_some() {
                return Err(Error::Refused);
            }
            choices.push(WorkflowChoice {
                id: row.id,
                name: row.name,
            });
        }
        if choices.is_empty() {
            return Err(Error::Unavailable);
        }
        let id = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        self.dashboard_manual_report = Some(NativeManualReportDraft {
            id: id.clone(),
            lease,
            owner,
            main,
            profile,
            revisions,
        });
        Ok(PreparedReport {
            lease_id: id,
            choices,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn commit_native_dashboard_report(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        workflow: &str,
        title: &str,
    ) -> Result<String, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        if !self
            .dashboard_manual_report
            .as_ref()
            .is_some_and(|draft| draft.id == lease)
        {
            return Err(Error::Stale);
        }
        let NativeManualReportDraft {
            lease,
            owner,
            main,
            profile,
            revisions,
            ..
        } = self.dashboard_manual_report.take().ok_or(Error::Stale)?;
        let expected = revisions.get(workflow).ok_or(Error::Refused)?;
        let anchor = self
            .startup_diagnostics
            .as_ref()
            .and_then(|d| d.profile.try_clone_current())
            .ok_or(Error::Unavailable)?;
        let eligible = || {
            self.native_workflow_widget_owner()
                .is_some_and(|(o, m)| o == owner && m == main)
                && anchor.workflow_projection_store_revision() == Some(profile)
                && crate::dashboards::workflow_widget_history::manual_report_source_revision(
                    &anchor,
                    &self.data_dir,
                    &self.workflow_edit_store,
                    workflow,
                    &owner.connection,
                )
                .as_ref()
                    == Some(expected)
        };
        if !eligible() {
            return Err(Error::Stale);
        }
        self.dashboard_store.commit_manual_report(
            &crate::dashboards::host_scope(),
            lease,
            workflow,
            title,
            eligible,
        )
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn release_native_dashboard_report(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) {
        if self
            .dashboard_manual_report
            .as_ref()
            .is_some_and(|draft| draft.id == lease)
        {
            self.dashboard_manual_report = None;
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn supports_native_dashboard_pending_query(&self) -> bool {
        self.supports_native_dashboard_report_create()
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn prepare_native_dashboard_pending_query(
        &mut self,
        target: datazen_ui_api::native_dashboard_widget_edit::PendingTarget,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::PreparedPendingQuery,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{Error, LeaseId, PreparedPendingQuery};
        self.dashboard_pending_query = None;
        let (owner, main) = self
            .native_workflow_widget_owner()
            .ok_or(Error::Unavailable)?;
        let profile = self
            .startup_diagnostics
            .as_ref()
            .and_then(|d| d.profile.workflow_projection_store_revision())
            .ok_or(Error::Unavailable)?;
        let (lease, title, sql) = self.dashboard_store.prepare_pending_query(target)?;
        if let Some((old_sql, binding)) = &lease.original {
            if crate::dashboards::pending_query_report::projection_binding(
                profile,
                &main,
                &owner.connection,
                old_sql,
            )
            .as_ref()
                != Some(binding)
            {
                return Err(Error::Stale);
            }
        }
        let id = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        self.dashboard_pending_query = Some(NativePendingQueryDraft {
            id: id.clone(),
            lease,
            owner,
            main,
            profile,
        });
        Ok(PreparedPendingQuery {
            lease_id: id,
            title,
            sql,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn commit_native_dashboard_pending_query(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        sql: &str,
    ) -> Result<String, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen_ui_api::native_dashboard_widget_edit::{validate_title, Error};
        if !self
            .dashboard_pending_query
            .as_ref()
            .is_some_and(|d| d.id == lease)
        {
            return Err(Error::Stale);
        }
        validate_title(title)?;
        let draft = self.dashboard_pending_query.as_ref().ok_or(Error::Stale)?;
        use crate::dashboards::pending_query_report::projection_binding;
        let binding = projection_binding(draft.profile, &draft.main, &draft.owner.connection, sql)
            .ok_or(Error::Refused)?;
        let NativePendingQueryDraft {
            lease,
            owner,
            main,
            profile,
            ..
        } = self.dashboard_pending_query.take().ok_or(Error::Stale)?;
        let original = lease.original.clone();
        let eligible = || {
            self.native_workflow_widget_owner()
                .is_some_and(|(o, m)| o == owner && m == main)
                && self
                    .startup_diagnostics
                    .as_ref()
                    .and_then(|d| d.profile.workflow_projection_store_revision())
                    == Some(profile)
                && projection_binding(profile, &main, &owner.connection, sql).as_ref()
                    == Some(&binding)
                && original.as_ref().is_none_or(|(old, proof)| {
                    projection_binding(profile, &main, &owner.connection, old).as_ref()
                        == Some(proof)
                })
        };
        if !eligible() {
            return Err(Error::Stale);
        }
        self.dashboard_store.commit_pending_query(
            lease,
            &owner.connection,
            &binding,
            title,
            sql,
            eligible,
        )
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn release_native_dashboard_pending_query(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) {
        if self
            .dashboard_pending_query
            .as_ref()
            .is_some_and(|draft| draft.id == lease)
        {
            self.dashboard_pending_query = None;
        }
    }

    fn supports_native_dashboard_captured_query_add(&self) -> bool {
        self.supports_native_dashboard_report_create()
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn prepare_native_dashboard_captured_query_add(
        &mut self,
        board: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::PreparedReport,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{
            Error, LeaseId, PreparedReport, WorkflowChoice,
        };
        self.dashboard_captured_report = None;
        let (owner, main) = self
            .native_workflow_widget_owner()
            .ok_or(Error::Unavailable)?;
        let anchor = self
            .startup_diagnostics
            .as_ref()
            .and_then(|d| d.profile.try_clone_current())
            .ok_or(Error::Unavailable)?;
        let profile = anchor
            .workflow_projection_store_revision()
            .ok_or(Error::Unavailable)?;
        let lease = self
            .dashboard_store
            .prepare_manual_report(&crate::dashboards::host_scope(), board)?;
        let mut sources = std::collections::HashMap::new();
        let mut choices = Vec::new();
        for source in self
            .dashboard_store
            .captured_add_sources(&lease)?
            .into_iter()
            .take(24)
        {
            let Some(workflow_revision) = self.captured_report_authority(&anchor, &owner, &source)
            else {
                continue;
            };
            let id = source.widget.clone();
            choices.push(WorkflowChoice {
                id: id.clone(),
                name: format!("{} · {}", source.board_name, source.title),
            });
            sources.insert(id, (source, workflow_revision));
        }
        if choices.is_empty() {
            return Err(Error::Unavailable);
        }
        let id = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        self.dashboard_captured_report = Some(NativeCapturedReportDraft {
            id: id.clone(),
            lease,
            owner,
            main,
            profile,
            sources,
        });
        Ok(PreparedReport {
            lease_id: id,
            choices,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn commit_native_dashboard_captured_query_add(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        requested: &str,
        title: &str,
    ) -> Result<String, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        if !self
            .dashboard_captured_report
            .as_ref()
            .is_some_and(|d| d.id == lease)
        {
            return Err(Error::Stale);
        }
        let NativeCapturedReportDraft {
            lease,
            owner,
            main,
            profile,
            sources,
            ..
        } = self.dashboard_captured_report.take().ok_or(Error::Stale)?;
        let (source, revision) = sources.get(requested).ok_or(Error::Refused)?;
        let anchor = self
            .startup_diagnostics
            .as_ref()
            .and_then(|d| d.profile.try_clone_current())
            .ok_or(Error::Stale)?;
        let current = || {
            self.native_workflow_widget_owner()
                .is_some_and(|(o, m)| o == owner && m == main)
                && anchor.workflow_projection_store_revision() == Some(profile)
                && self
                    .captured_report_authority(&anchor, &owner, source)
                    .as_ref()
                    == Some(revision)
        };
        if !current() {
            return Err(Error::Stale);
        }
        self.dashboard_store
            .commit_captured_query_add(lease, source, title, current)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn release_native_dashboard_captured_query_add(
        &mut self,
        lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) {
        if self
            .dashboard_captured_report
            .as_ref()
            .is_some_and(|d| d.id == lease)
        {
            self.dashboard_captured_report = None;
        }
    }

    fn commit_native_dashboard_report_edit(
        &mut self,
        request: datazen_ui_api::native_dashboard_widget_edit::EditReport,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::EditedReport,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{Error, Source};
        if !self
            .dashboard_widget_title
            .as_ref()
            .is_some_and(|(lease, _)| lease == &request.lease)
        {
            return Err(Error::Stale);
        }
        let (_, lease) = self.dashboard_widget_title.take().ok_or(Error::Stale)?;
        let lease = match lease {
            DashboardTitleLease::Existing(lease) => lease,
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            DashboardTitleLease::Legacy(_) => return Err(Error::Unsupported),
        };
        let next_recipe = if request.sql == request.original_sql {
            None
        } else {
            let old = request.original_sql.as_ref().ok_or(Error::Refused)?;
            let input = request.sql.as_ref().ok_or(Error::Refused)?;
            if input.sql.trim().is_empty()
                || input.sql.len() > 128 * 1024
                || input.sql.contains('\0')
            {
                return Err(Error::Refused);
            }
            let profile = self
                .plain_config(&input.connection_id)
                .map_err(|_| Error::Refused)?;
            let catalog = self
                .native_dashboard_editor_databases(&input.connection_id)
                .ok_or(Error::Refused)?;
            let database = input.database.clone().or(catalog.default);
            if database.as_ref().is_none_or(|database| {
                !catalog.names.contains(database)
                    && (old.connection_id != input.connection_id
                        || old.database.as_ref() != Some(database))
            }) {
                return Err(Error::Refused);
            }
            if matches!(lease.target.source, Source::QueryChart { .. })
                && !self.drivers.single_read(&profile.database_type, &input.sql)
            {
                return Err(Error::Refused);
            }
            let mut definition = datazen::dashboard::application::create::hidden_sql_workflow(
                &format!("dash-wf-{}", uuid::Uuid::new_v4()),
                request.title.trim(),
                &input.connection_id,
                &input.sql,
            );
            definition.database = database;
            let refresh_binding = query_dashboard::refresh_binding(
                &profile,
                definition.database.as_deref(),
                &input.sql,
            );
            Some(crate::dashboards::report_edit::RecipeEdit {
                definition,
                refresh_binding,
            })
        };
        let widget = lease.target.widget_id.clone();
        let result = self.dashboard_store.update_edited_report(
            lease,
            request,
            &self.workflow_edit_store,
            next_recipe,
        )?;
        self.query_dashboard.forget_chart(&widget);
        if let Some(monitor) = &self.report_monitor {
            monitor.reload();
        }
        Ok(result)
    }

    fn supports_native_dashboard_widget_title_edit(&self) -> bool {
        true
    }

    fn prepare_native_dashboard_widget_title(
        &mut self,
        target: datazen_ui_api::native_dashboard_widget_edit::Target,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::Prepared,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{LeaseId, Prepared};
        if let datazen_ui_api::native_dashboard_widget_edit::Source::Projection { ticket } =
            &target.source
        {
            if self
                .native_dashboard_workflow_widget_scope(
                    &datazen_ui_api::native_dashboard_workflow_widget::Target {
                        board: target.board_id.clone(),
                        widget: target.widget_id.clone(),
                        workflow: target.workflow_id.clone(),
                    },
                )
                .as_ref()
                != Some(ticket)
            {
                return Err(datazen_ui_api::native_dashboard_widget_edit::Error::Stale);
            }
        }
        if matches!(
            &target.source,
            datazen_ui_api::native_dashboard_widget_edit::Source::SavedSqlReport
        ) {
            let definition = futures_executor::block_on(
                self.workflows
                    .get(&crate::dashboards::host_scope(), &target.workflow_id),
            );
            if !definition
                .as_ref()
                .is_some_and(crate::dashboards::stock_sql_add::is_generated_sql_definition)
            {
                return Err(datazen_ui_api::native_dashboard_widget_edit::Error::Refused);
            }
        }
        self.dashboard_widget_title = None;
        let (lease, title) = if matches!(
            &target.source,
            datazen_ui_api::native_dashboard_widget_edit::Source::LegacyReport
        ) {
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            {
                let generation = self
                    .legacy_title_generation
                    .checked_add(1)
                    .ok_or(datazen_ui_api::native_dashboard_widget_edit::Error::Unavailable)?;
                self.legacy_title_generation = generation;
                let (lease, title) =
                    legacy_dashboard_report::prepare_title(self, target, generation)?;
                (DashboardTitleLease::Legacy(lease), title)
            }
            #[cfg(not(all(target_os = "linux", feature = "native-legacy-dashboard-report")))]
            return Err(datazen_ui_api::native_dashboard_widget_edit::Error::Unsupported);
        } else {
            let (lease, title) = self
                .dashboard_store
                .prepare_widget_title(&crate::dashboards::host_scope(), target)?;
            (DashboardTitleLease::Existing(lease), title)
        };
        let lease_id = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        self.dashboard_widget_title = Some((lease_id.clone(), lease));
        Ok(Prepared { lease_id, title })
    }

    fn commit_native_dashboard_widget_title(
        &mut self,
        lease_id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        new_title: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::Outcome,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{validate_title, Error};
        if !self
            .dashboard_widget_title
            .as_ref()
            .is_some_and(|(id, _)| *id == lease_id)
        {
            return Err(Error::Stale);
        }
        validate_title(new_title)?;
        let (_, lease) = self.dashboard_widget_title.take().ok_or(Error::Stale)?;
        let lease = match lease {
            DashboardTitleLease::Existing(lease) => lease,
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            DashboardTitleLease::Legacy(lease) => return lease.commit(self, new_title),
        };
        if let datazen_ui_api::native_dashboard_widget_edit::Source::Projection { ticket } =
            &lease.target.source
        {
            #[cfg(not(all(target_os = "linux", feature = "native-workflow-widget-run")))]
            {
                let _ = ticket;
                return Err(Error::Unsupported);
            }
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            {
                let workflow = lease.target.workflow_id.clone();
                let target = datazen_ui_api::native_dashboard_workflow_widget::Target {
                    board: lease.target.board_id.clone(),
                    widget: lease.target.widget_id.clone(),
                    workflow: workflow.clone(),
                };
                let (owner, main) = self.native_workflow_widget_owner().ok_or(Error::Stale)?;
                let anchor = self
                    .startup_diagnostics
                    .as_ref()
                    .and_then(|d| d.profile.try_clone_current())
                    .ok_or(Error::Stale)?;
                let profile = anchor
                    .workflow_projection_store_revision()
                    .ok_or(Error::Stale)?;
                let revision =
                    crate::dashboards::workflow_widget_history::manual_report_source_revision(
                        &anchor,
                        &self.data_dir,
                        &self.workflow_edit_store,
                        &workflow,
                        &owner.connection,
                    )
                    .ok_or(Error::Stale)?;
                if self.native_dashboard_workflow_widget_scope(&target) != Some(*ticket) {
                    return Err(Error::Stale);
                }
                // This callback runs in the locked publisher and cannot call
                // the dashboard store recursively. Its exact raw document was
                // already compared there; only re-read external authority.
                let eligible = || {
                    self.native_workflow_widget_owner()
                        .is_some_and(|(o, m)| o == owner && m == main)
                        && anchor.workflow_projection_store_revision() == Some(profile)
                        && crate::dashboards::workflow_widget_history::manual_report_source_revision(
                            &anchor,
                            &self.data_dir,
                            &self.workflow_edit_store,
                            &workflow,
                            &owner.connection,
                        ) == Some(revision)
                };
                if !eligible() {
                    return Err(Error::Stale);
                }
                return self.dashboard_store.commit_widget_title_checked(
                    &crate::dashboards::host_scope(),
                    lease,
                    new_title,
                    eligible,
                );
            }
        }
        self.dashboard_store
            .commit_widget_title(&crate::dashboards::host_scope(), lease, new_title)
    }

    fn release_native_dashboard_widget_title(
        &mut self,
        lease_id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) {
        if self
            .dashboard_widget_title
            .as_ref()
            .is_some_and(|(id, _)| *id == lease_id)
        {
            self.dashboard_widget_title = None;
        }
    }

    fn supports_native_dashboard_sql_add(&self) -> bool {
        true
    }

    fn prepare_native_dashboard_sql_add(
        &mut self,
        board_id: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_sql_add::Prepared,
        datazen_ui_api::native_dashboard_sql_add::Error,
    > {
        self.prepare_stock_add(board_id)
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-workflow-widget-run",
        feature = "native-legacy-dashboard-report"
    ))]
    fn preview_native_dashboard_sql_add_columns(
        &self,
        lease: &datazen_ui_api::native_dashboard_sql_add::LeaseId,
        database: &str,
        sql: &str,
    ) -> Result<Vec<String>, datazen_ui_api::native_dashboard_sql_add::Error> {
        self.preview_stock_add_columns(lease, database, sql)
    }

    fn save_native_dashboard_sql_add(
        &mut self,
        request: datazen_ui_api::native_dashboard_sql_add::Request,
    ) -> Result<String, datazen_ui_api::native_dashboard_sql_add::Error> {
        self.save_stock_add(request)
    }

    fn release_native_dashboard_sql_add(
        &mut self,
        lease: &datazen_ui_api::native_dashboard_sql_add::LeaseId,
    ) {
        if self
            .dashboard_sql_add_draft
            .as_ref()
            .is_some_and(|draft| &draft.id == lease)
        {
            self.dashboard_sql_add_draft = None;
        }
    }

    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String> {
        if title.trim().is_empty() {
            return Err("a widget needs a title".into());
        }
        // A native report has no database input. Only persist a source
        // namespace established independently when this SQL lease opened.
        // Keep that same lease locked through this synchronous local store
        // operation, so reconnect cannot install a successor before save.
        let session = self
            .session
            .lock()
            .map_err(|_| "The SQL connection is unavailable.")?;
        let owner = QueuedSqlAdmission::snapshot(&session)
            .filter(|owner| !owner.connection.trim().is_empty())
            .ok_or("connect a database first — a widget carries its query's connection")?;
        let database = session
            .database
            .as_ref()
            .filter(|db| session.dashboard_save_database_verified && !db.trim().is_empty())
            .cloned();
        let host = crate::dashboards::HostWidgets::new(
            Arc::clone(&self.workflows),
            Arc::clone(&self.dashboard_store),
        )
        .with_report_database(database);
        // The widget use case decides everything: the hidden workflow, the
        // layout, the refresh policy; the two files land through it.
        let result = futures_executor::block_on(create_widget_from_sql(
            &crate::dashboards::host_scope(),
            &host,
            crate::dashboards::DEFAULT_DASHBOARD_ID,
            &owner.connection,
            query,
            Some(title.trim().to_owned()),
            crate::dashboards::form_view_mode(),
            None,
        ))
        .map_err(|error| error.to_string())?;
        drop(session);
        Ok(crate::dashboards::widget_ui_id(&result.widget.id))
    }
}
