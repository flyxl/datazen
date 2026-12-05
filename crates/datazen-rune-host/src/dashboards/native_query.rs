use datazen::dashboard::application::create::create_widget_from_sql;
use datazen::dashboard::domain::types::ChartConfig;
use datazen_ui_api::{NativeDashboardCaptureError, NativeDashboardQueryRefresh, NativeQueryArtifact};

use super::*;

/// Retain exact artifact identities. The existing artifact repository owns
/// the result payload, ACL and retention, including across process restarts.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DashboardQueryCapture {
    pub(super) board_id: String,
    pub(super) widget_id: String,
    pub(super) workflow_id: String,
    source: NativeQueryArtifact,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refreshed_source: Option<NativeQueryArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_binding: Option<String>,
}

pub(crate) struct QueryRefreshRecord {
    pub attachment: NativeQueryArtifact,
    pub displayed_source: NativeQueryArtifact,
    pub binding: Option<String>,
}

impl DashboardQueryCapture {
    pub(super) fn is_valid(&self) -> bool {
        valid_query_source(&self.source)
            && self.source.row_count > 0
            && self.refreshed_source.as_ref().is_none_or(|source| {
                valid_query_source(source) && source.statement_index == 0
            })
            && self.refresh_binding.as_ref().is_none_or(|binding| {
                binding.len() == 64 && binding.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    }

    pub(super) fn displayed_source(&self) -> &NativeQueryArtifact {
        self.refreshed_source.as_ref().unwrap_or(&self.source)
    }

    fn matches(&self, request: &NativeDashboardQueryRefresh) -> bool {
        self.board_id == request.board_id
            && self.widget_id == request.widget_id
            && self.workflow_id == request.workflow_id
    }
}

fn valid_query_source(source: &NativeQueryArtifact) -> bool {
    !source.execution_id.is_empty() && !source.artifact_id.is_empty()
        && (source.row_count == 0 || !source.columns.is_empty())
        && source.writable_keys.is_empty()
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

    pub(crate) fn query_chart(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Result<(NativeQueryArtifact, datazen_ui_api::ChartConfig,
        Option<datazen_ui_api::NativeDashboardQueryChartConfigRevision>), NativeDashboardCaptureError>
    {
        use NativeDashboardCaptureError as Error;

        let current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let capture = current
            .query_captures
            .iter()
            .find(|link| {
                link.board_id == board && link.widget_id == widget && link.workflow_id == workflow
            })
            .ok_or(Error::IdentityMismatch)?;
        let row = current.widgets.iter()
            .find(|row| row.id == widget && row.dashboard_id == board && row.workflow_id == workflow)
            .ok_or(Error::Unavailable)?;
        let config = row.chart_config_json.as_deref()
            .and_then(|config| serde_json::from_str(config).ok())
            .ok_or(Error::Unavailable)?;
        let revision = super::native_chart_config::revision(row, capture);
        Ok((capture.displayed_source().clone(), config, revision))
    }
    pub(crate) fn query_refresh_record(
        &self,
        request: &NativeDashboardQueryRefresh,
    ) -> Result<QueryRefreshRecord, NativeDashboardCaptureError> {
        use NativeDashboardCaptureError as Error;
        let current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let capture = current.query_captures.iter().find(|capture| capture.matches(request))
            .ok_or(Error::IdentityMismatch)?;
        if !current.dashboards.iter().any(|board| board.id == request.board_id && board.enabled)
            || !current.widgets.iter().any(|widget| widget.id == request.widget_id && widget.enabled)
        {
            return Err(Error::PermissionDenied);
        }
        Ok(QueryRefreshRecord {
            attachment: capture.source.clone(),
            displayed_source: capture.displayed_source().clone(),
            binding: capture.refresh_binding.clone(),
        })
    }

    pub(crate) fn update_query_refresh(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        source: NativeQueryArtifact,
        binding: String,
    ) -> Result<(), NativeDashboardCaptureError> {
        use NativeDashboardCaptureError as Error;
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !current.dashboards.iter().any(|board| board.id == request.board_id && board.enabled)
            || !current.widgets.iter().any(|widget| widget.id == request.widget_id && widget.enabled)
        {
            return Err(Error::PermissionDenied);
        }
        let mut candidate = current.clone();
        let capture = candidate.query_captures.iter_mut().find(|capture| capture.matches(request))
            .ok_or(Error::IdentityMismatch)?;
        if capture.source != previous.attachment || capture.displayed_source() != &previous.displayed_source
            || capture.refresh_binding != previous.binding
        {
            return Err(Error::IdentityMismatch);
        }
        capture.refreshed_source = Some(source);
        capture.refresh_binding = Some(binding);
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::IdentityMismatch);
        }
        self.publish_workflow_binding(&current, &candidate).map_err(|error| {
            match error {
                NativeWorkflowDashboardBindError::CatalogChanged => Error::IdentityMismatch,
                _ => Error::Unavailable,
            }
        })?;
        *current = candidate;
        Ok(())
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
