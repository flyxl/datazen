//! Bind a new saved report or attach an existing retained Query artifact.

use super::*;
use datazen::dashboard::application::create::create_widget_from_sql;
use datazen::dashboard::domain::types::DashboardWidget;

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
#[derive(Clone)]
pub(crate) struct CapturedAddSource {
    pub(crate) board: String,
    pub(crate) board_name: String,
    pub(crate) widget: String,
    pub(crate) title: String,
    pub(crate) workflow: String,
    pub(crate) artifact: NativeQueryArtifact,
    pub(crate) refresh_binding: String,
    pub(crate) scope: Scope,
    pub(crate) revision: datazen_ui_api::NativeDashboardQueryChartConfigRevision,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
impl FileDashboardStore {
    pub(crate) fn captured_add_sources(
        &self,
        lease: &super::super::native_widget_edit::ReportLease,
    ) -> Result<Vec<CapturedAddSource>, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        let doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        super::super::native_widget_edit::verified(&lease.raw, &doc)?;
        if !Self::catalog_is_valid(&doc) || doc.query_captures.len() > 128 {
            return Err(Error::Refused);
        }
        Ok(doc
            .query_captures
            .iter()
            .filter_map(|c| {
                let board = doc
                    .dashboards
                    .iter()
                    .find(|b| b.id == c.board_id && b.enabled)?;
                let row = doc.widgets.iter().find(|w| {
                    w.id == c.widget_id
                        && w.dashboard_id == board.id
                        && w.workflow_id == c.workflow_id
                        && w.enabled
                        && w.view_mode == "chart"
                        && w.refresh_mode == "manual"
                        && w.refresh_sec.is_none()
                })?;
                let source = c.displayed_source();
                if source.row_count == 0 || source.row_count > 1000 || source.statement_index != 0 {
                    return None;
                }
                Some(CapturedAddSource {
                    board: board.id.clone(),
                    board_name: board.name.clone(),
                    widget: row.id.clone(),
                    title: row.title.clone(),
                    workflow: c.workflow_id.clone(),
                    artifact: source.clone(),
                    refresh_binding: c.refresh_binding.clone()?,
                    scope: c.scope(&doc)?,
                    revision: super::super::native_chart_config::revision(row, c)?,
                })
            })
            .collect())
    }

    pub(crate) fn commit_captured_query_add(
        &self,
        lease: super::super::native_widget_edit::ReportLease,
        source: &CapturedAddSource,
        title: &str,
        eligible: impl FnOnce() -> bool,
    ) -> Result<String, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use super::super::native_widget_edit::{append_report_row, error, verified};
        use datazen_ui_api::native_dashboard_widget_edit::{validate_title, Error};
        validate_title(title)?;
        let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&doc) {
            return Err(Error::Refused);
        }
        verified(&lease.raw, &doc)?;
        let old = doc
            .query_captures
            .iter()
            .find(|c| {
                c.board_id == source.board
                    && c.widget_id == source.widget
                    && c.workflow_id == source.workflow
                    && c.displayed_source() == &source.artifact
                    && c.refresh_binding.as_deref() == Some(source.refresh_binding.as_str())
                    && c.scope(&doc).as_ref() == Some(&source.scope)
            })
            .ok_or(Error::Stale)?;
        let old_row = doc
            .widgets
            .iter()
            .find(|w| {
                w.dashboard_id == old.board_id
                    && w.id == old.widget_id
                    && w.workflow_id == old.workflow_id
            })
            .ok_or(Error::Stale)?;
        if super::super::native_chart_config::revision(old_row, old).as_ref() != Some(&source.revision) {
            return Err(Error::Stale);
        }
        let record = doc
            .dashboards
            .iter()
            .find(|b| b.id == lease.board && b.enabled)
            .ok_or(Error::Stale)?;
        let mut rows: Vec<_> = doc
            .widgets
            .iter()
            .filter(|w| w.dashboard_id == record.id)
            .collect();
        rows.sort_by_key(|w| w.sort_order);
        let order = rows
            .last()
            .map_or(Some(0), |w| w.sort_order.checked_add(1))
            .ok_or(Error::Refused)?;
        let siblings = rows
            .into_iter()
            .map(dashboard_rules::widget_from_record)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Error::Refused)?;
        if siblings.iter().any(|w| {
            w.layout
                .y
                .checked_add(w.layout.h)
                .and_then(|y| y.checked_add(4))
                .is_none()
        }) {
            return Err(Error::Refused);
        }
        let board = dashboard_rules::dashboard_from_record(record, siblings);
        // An actual new report with its own scope. Do not inherit any run records,
        // run IDs, editable mappings, alert/refresh settings or arbitrary chart SQL.
        let widget = visible_workflow_widget(
            &board,
            &source.workflow,
            title.trim().into(),
            ViewMode::Chart,
            None,
        );
        let mut row = dashboard_rules::widget_to_record(&widget, &board.id, order);
        row.chart_config_json = old_row.chart_config_json.clone();
        let capture = DashboardQueryCapture {
            board_id: board.id.clone(),
            widget_id: widget.id.clone(),
            workflow_id: source.workflow.clone(),
            source: source.artifact.clone(),
            refreshed_source: None,
            refresh_binding: Some(source.refresh_binding.clone()),
            runs: vec![],
            incarnation: Some(uuid::Uuid::new_v4().to_string()),
        };
        let disk = append_report_row(&lease.raw, "widgets", &row)?;
        let disk = append_report_row(disk.get().as_bytes(), "query_captures", &capture)?;
        let mut candidate = doc.clone();
        candidate.widgets.push(row);
        candidate.query_captures.push(capture);
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::Refused);
        }
        verified(disk.get().as_bytes(), &candidate)?;
        self.publish_checked_document(
            &lease.original,
            &lease.raw,
            &lease.metadata,
            &disk,
            eligible,
        )
        .map_err(error)?;
        *doc = candidate;
        Ok(widget.id)
    }
}

impl FileDashboardStore {
    #[allow(clippy::too_many_arguments)] // Exact source, display and execution recipe cross this boundary.
    pub(crate) fn bind_query_chart(
        &self,
        registry: &WorkflowRegistry,
        target: NativeWorkflowDashboardTarget,
        mut source: NativeQueryArtifact,
        connection: &str,
        sql: &str,
        title: &str,
        config: ChartConfig,
        database: Option<String>,
        refresh_binding: String,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;

        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::PersistFailed)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let board = match target {
            NativeWorkflowDashboardTarget::Existing { id } => {
                let row = current
                    .dashboards
                    .iter()
                    .find(|board| board.id == id)
                    .ok_or(Error::BoardNotFound)?;
                let mut widgets = current
                    .widgets
                    .iter()
                    .filter(|widget| widget.dashboard_id == id)
                    .collect::<Vec<_>>();
                widgets.sort_by_key(|widget| widget.sort_order);
                let widgets = widgets
                    .into_iter()
                    .map(dashboard_rules::widget_from_record)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| Error::InvalidCatalog)?;
                dashboard_rules::dashboard_from_record(row, widgets)
            }
            NativeWorkflowDashboardTarget::New { name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::InvalidBoardName);
                }
                empty_dashboard(&uuid::Uuid::new_v4().to_string(), name)
            }
        };
        if board
            .widgets
            .iter()
            .any(|widget| widget.layout.y.checked_add(widget.layout.h).is_none())
        {
            return Err(Error::InvalidCatalog);
        }
        let board_id = board.id.clone();
        let scope = host_scope();
        let stage = StagedQueryWidget {
            board,
            workflow: Mutex::new(None),
            dashboard: Mutex::new(None),
            registry,
            database,
        };
        let created = futures_executor::block_on(create_widget_from_sql(
            &scope,
            &stage,
            &board_id,
            connection,
            sql,
            Some(title.to_owned()),
            ViewMode::Chart,
            Some(config),
        ))
        .map_err(|_| Error::PersistFailed)?;
        let definition = stage
            .workflow
            .into_inner()
            .ok()
            .flatten()
            .ok_or(Error::PersistFailed)?;
        let board = stage
            .dashboard
            .into_inner()
            .ok()
            .flatten()
            .ok_or(Error::PersistFailed)?;
        let mut candidate = current.clone();
        let widget_id = created.widget.id.clone();
        if candidate.widgets.iter().any(|row| row.id == widget_id) {
            return Err(Error::CatalogChanged);
        }
        let order = candidate
            .widgets
            .iter()
            .filter(|row| row.dashboard_id == board.id)
            .map(|row| row.sort_order)
            .max()
            .map_or(Some(0), |last| last.checked_add(1))
            .ok_or(Error::InvalidCatalog)?;
        let mut row = dashboard_rules::dashboard_to_record(&board);
        row.updated_at = chrono::Utc::now().to_rfc3339();
        if let Some(existing) = candidate
            .dashboards
            .iter_mut()
            .find(|row| row.id == board.id)
        {
            *existing = row;
        } else {
            candidate.dashboards.push(row);
        }
        candidate.widgets.push(dashboard_rules::widget_to_record(
            &created.widget,
            &board.id,
            order,
        ));
        // Writable-mapping data belongs to the original result session.
        source.writable_keys.clear();
        candidate.query_captures.push(DashboardQueryCapture {
            board_id: board.id.clone(),
            widget_id: widget_id.clone(),
            workflow_id: definition.id.clone(),
            source,
            incarnation: Some(uuid::Uuid::new_v4().to_string()),
            runs: Vec::new(),
            refreshed_source: None,
            refresh_binding: Some(refresh_binding),
        });
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::InvalidCatalog);
        }
        futures_executor::block_on(registry.save(&scope, &definition))
            .map_err(|_| Error::WorkflowStoreUnavailable)?;
        if let Err(error) = self.publish_workflow_binding(&current, &candidate) {
            if futures_executor::block_on(registry.delete(&scope, &definition.id)).is_err() {
                tracing::error!("could not clean up an unpublished dashboard recipe");
            }
            return Err(error);
        }
        *current = candidate;
        Ok(NativeWorkflowDashboardBinding {
            board: NativeDashboardBoard {
                id: board.id,
                name: board.name,
            },
            widget_id,
        })
    }
}

/// Stage the two records generated by the domain before publishing a board.
struct StagedQueryWidget<'a> {
    board: Dashboard,
    workflow: Mutex<Option<WorkflowDefinition>>,
    dashboard: Mutex<Option<Dashboard>>,
    registry: &'a WorkflowRegistry,
    database: Option<String>,
}

#[async_trait]
impl WidgetCreationHost for StagedQueryWidget<'_> {
    fn dashboard(&self, _: &OrganizationScope, id: &str) -> Result<Dashboard, String> {
        if id != self.board.id {
            return Err("The dashboard target changed.".into());
        }
        Ok(self.board.clone())
    }

    fn save_dashboard(&self, _: &OrganizationScope, dashboard: Dashboard) -> Result<(), String> {
        if dashboard.id != self.board.id {
            return Err("The dashboard target changed.".into());
        }
        *self
            .dashboard
            .lock()
            .map_err(|_| "The dashboard is unavailable.")? = Some(dashboard);
        Ok(())
    }

    fn workflow_summary(
        &self,
        scope: &OrganizationScope,
        id: &str,
    ) -> Result<(String, WorkflowVisibility), String> {
        self.registry
            .store()
            .get_workflow(scope, id)?
            .map(|record| (record.name, record.visibility))
            .ok_or_else(|| "The workflow is unavailable.".into())
    }

    async fn workflow(&self, scope: &OrganizationScope, id: &str) -> Option<WorkflowDefinition> {
        self.registry.get(scope, id).await
    }

    async fn save_workflow(
        &self,
        _: &OrganizationScope,
        workflow: &WorkflowDefinition,
    ) -> Result<(), String> {
        let mut workflow = workflow.clone();
        workflow.database.clone_from(&self.database);
        *self
            .workflow
            .lock()
            .map_err(|_| "The workflow is unavailable.")? = Some(workflow);
        Ok(())
    }
}
