
mod board_catalog;
mod board_disk;
mod dashboard_repository;
mod workflow_binding;
mod workflow_store;
use board_disk::known_dashboard_document;

mod connection_impact;
mod native_chart_config;
pub(crate) use connection_impact::persistent_workflow_and_dashboard_impact;
mod native_delete;
mod native_query;
pub(crate) mod native_widget_edit;
pub(crate) mod pending_query_report;
pub(crate) mod report_edit;
pub(crate) mod stock_sql_add;
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
mod workflow_projection_recipe;
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(crate) mod workflow_widget_history;
mod workflow_widget_lifetime;
mod writer_gate;
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(crate) use native_query::CapturedAddSource;
pub(crate) use native_query::RunResult as DashboardQueryRunResult;
#[cfg(all(
    target_os = "linux",
    any(test, feature = "native-legacy-dashboard-report")
))]
pub(crate) mod legacy_report_candidate;
#[cfg(all(
    target_os = "linux",
    any(test, feature = "native-legacy-dashboard-report")
))]
pub(crate) mod legacy_report_title;
mod workflow_edit;
#[cfg(target_os = "linux")]
mod workflow_observation;
#[cfg(target_os = "linux")]
mod workflow_transaction_lock;

use async_trait::async_trait;
use datazen::dashboard::application::create::{visible_workflow_widget, WidgetCreationHost};
use datazen::dashboard::domain::records::{DashboardRecord, WidgetRecord};
use datazen::dashboard::domain::repository as dashboard_rules;
use datazen::dashboard::domain::repository::{DashboardRepository, DashboardRepositoryError};
use datazen::dashboard::domain::types::{
    Dashboard, DashboardLayout, DashboardWorkflowRef, ViewMode,
};
use datazen::shared::scope::OrganizationScope;
use datazen::workflow::application::registry::WorkflowRegistry;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep, WorkflowVisibility};
use datazen::workflow::domain::repository::{
    WorkflowDefinitionRecord, WorkflowDefinitionRepository,
};
use datazen_ui_api::{
    NativeDashboardBoard, NativeDashboardCatalogError, NativeDashboardReadback,
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource, NativeWorkflowDashboardBindError,
    NativeWorkflowDashboardBinding, NativeWorkflowDashboardTarget,
};
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) const DEFAULT_DASHBOARD_ID: &str = "default";

const UNSUPPORTED_BOARDS: &str = "This native workspace can only open its default dashboard. Existing dashboards were not changed.";
const DASHBOARD_UNAVAILABLE: &str =
    "Could not open the local dashboard. Existing dashboards were not changed.";

fn empty_dashboard(id: &str, name: &str) -> Dashboard {
    let now = chrono::Utc::now().to_rfc3339();
    Dashboard {
        id: id.to_owned(),
        name: name.to_owned(),
        created_at: now.clone(),
        updated_at: now,
        layout: DashboardLayout {
            cols: 12,
            row_height: 4,
        },
        widgets: Vec::new(),
        enabled: true,
        refresh_paused: false,
    }
}

pub(crate) fn host_scope() -> OrganizationScope {
    OrganizationScope::from_context(crate::host_request_context())
}

pub(crate) fn widget_ui_id(id: &str) -> u64 {
    id.replace('-', "")
        .get(..16)
        .and_then(|hex| u64::from_str_radix(hex, 16).ok())
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct FileWorkflowStore {
    path: PathBuf,
    edit_root: Option<PathBuf>,
    state: Arc<Mutex<Vec<WorkflowDefinitionRecord>>>,
    strict_stock_append: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DashboardWorkflowCapture {
    board_id: String,
    widget_id: String,
    workflow_id: String,
    run_id: String,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct DashboardDocument {
    #[serde(default)]
    dashboards: Vec<DashboardRecord>,
    #[serde(default)]
    widgets: Vec<WidgetRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    workflow_captures: Vec<DashboardWorkflowCapture>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    query_captures: Vec<native_query::DashboardQueryCapture>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_query_reports: Vec<pending_query_report::Recipe>,
}

impl DashboardDocument {
    fn binding_board(&self, id: &str) -> Result<Dashboard, NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;
        let record = self
            .dashboards
            .iter()
            .find(|record| record.id == id)
            .ok_or(Error::BoardNotFound)?;
        let mut rows: Vec<_> = self
            .widgets
            .iter()
            .filter(|row| row.dashboard_id == id)
            .collect();
        rows.sort_by_key(|row| row.sort_order);
        let widgets = rows
            .into_iter()
            .map(dashboard_rules::widget_from_record)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Error::InvalidCatalog)?;
        Ok(dashboard_rules::dashboard_from_record(record, widgets))
    }

    fn binding_widget_order(&self, board_id: &str) -> Result<i32, NativeWorkflowDashboardBindError> {
        self.widgets
            .iter()
            .filter(|row| row.dashboard_id == board_id)
            .map(|row| row.sort_order)
            .max()
            .map_or(Some(0), |last| last.checked_add(1))
            .ok_or(NativeWorkflowDashboardBindError::InvalidCatalog)
    }

    fn remove_board(&mut self, id: &str) {
        self.dashboards.retain(|record| record.id != id);
        self.widgets.retain(|widget| widget.dashboard_id != id);
        self.workflow_captures.retain(|link| link.board_id != id);
        self.query_captures.retain(|link| link.board_id != id);
        self.pending_query_reports.retain(|row| row.board_id != id);
    }

    fn remove_widget(&mut self, id: &str) {
        self.widgets.retain(|widget| widget.id != id);
        self.workflow_captures.retain(|link| link.widget_id != id);
        self.query_captures.retain(|link| link.widget_id != id);
        self.pending_query_reports.retain(|row| row.widget_id != id);
    }
}

pub struct FileDashboardStore {
    path: PathBuf,
    state: Mutex<DashboardDocument>,
    known_board_shape: bool,
}

impl FileDashboardStore {
    fn catalog_is_valid(document: &DashboardDocument) -> bool {
        let mut ids = HashSet::with_capacity(document.dashboards.len());
        document.dashboards.iter().all(|row| {
            !row.id.trim().is_empty() && !row.name.trim().is_empty() && ids.insert(row.id.as_str())
        }) && {
            let mut widgets = std::collections::HashMap::with_capacity(document.widgets.len());
            document.widgets.iter().all(|widget| {
                !widget.id.trim().is_empty()
                    && widgets.insert(widget.id.as_str(), widget).is_none()
                    && ids.contains(widget.dashboard_id.as_str())
            }) && {
                let mut linked = HashSet::with_capacity(document.workflow_captures.len());
                document.workflow_captures.iter().all(|capture| {
                    !capture.run_id.trim().is_empty()
                        && linked.insert(capture.widget_id.as_str())
                        && widgets.get(capture.widget_id.as_str()).is_some_and(|row| {
                            row.dashboard_id == capture.board_id
                                && row.workflow_id == capture.workflow_id
                                && row.view_mode == "table"
                        })
                }) && document.query_captures.iter().all(|capture| {
                    linked.insert(capture.widget_id.as_str())
                        && capture.is_valid()
                        && widgets.get(capture.widget_id.as_str()).is_some_and(|row| {
                            row.dashboard_id == capture.board_id
                                && row.workflow_id == capture.workflow_id
                                && row.view_mode == "chart"
                        })
                }) && {
                    let mut known_recipes = HashSet::new();
                    document.pending_query_reports.iter().all(|recipe| {
                        linked.insert(recipe.widget_id.as_str())
                            && known_recipes.insert(recipe.recipe_id.as_str())
                            && recipe.structurally_valid()
                            && document.dashboards.iter().any(|board| {
                                board.id == recipe.board_id
                                    && board.created_at == recipe.board_birth
                            })
                            && widgets.get(recipe.widget_id.as_str()).is_some_and(|row| {
                                row.dashboard_id == recipe.board_id
                                    && row.workflow_id == recipe.recipe_id
                                    && row.view_mode == "table"
                                    && row.refresh_mode == "manual"
                                    && row.refresh_sec.is_none()
                                    && row.chart_config_json.is_none()
                                    && row.alert_json.is_none()
                            })
                    })
                }
            }
        }
    }
}

pub(crate) struct HostWidgets {
    registry: Arc<WorkflowRegistry>,
    store: Arc<FileDashboardStore>,
    report_database: Option<String>,
    stock_add: Option<stock_sql_add::BoardLease>,
}

impl HostWidgets {
    pub fn new(registry: Arc<WorkflowRegistry>, store: Arc<FileDashboardStore>) -> Self {
        Self {
            registry,
            store,
            report_database: None,
            stock_add: None,
        }
    }

    pub(crate) fn with_stock_add(mut self, lease: stock_sql_add::BoardLease) -> Self {
        self.stock_add = Some(lease);
        self
    }

    pub(crate) fn with_report_database(mut self, database: Option<String>) -> Self {
        self.report_database = database;
        self
    }
}

#[async_trait]
impl WidgetCreationHost for HostWidgets {
    fn dashboard(&self, scope: &OrganizationScope, id: &str) -> Result<Dashboard, String> {
        if let Some(lease) = self.stock_add.as_ref() {
            if *scope != host_scope() || id != lease.board_id() {
                return Err("wrong report owner".into());
            }
            return self.store.stock_add_board(lease);
        }
        match dashboard_rules::get_dashboard(scope, self.store.as_ref(), id) {
            Ok(dashboard) => Ok(dashboard),
            Err(DashboardRepositoryError::NotFound(_)) => {
                let dashboard = empty_dashboard(id, "Dashboard");
                dashboard_rules::save_dashboard(scope, self.store.as_ref(), dashboard.clone())
                    .map_err(|error| error.to_string())?;
                Ok(dashboard)
            }
            Err(error) => Err(error.to_string()),
        }
    }

    fn save_dashboard(
        &self,
        scope: &OrganizationScope,
        dashboard: Dashboard,
    ) -> Result<(), String> {
        if let Some(lease) = self.stock_add.as_ref() {
            if *scope != host_scope() {
                return Err("wrong report owner".into());
            }
            return self.store.stock_add_append(lease, &dashboard);
        }
        dashboard_rules::save_dashboard(scope, self.store.as_ref(), dashboard)
            .map_err(|error| error.to_string())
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
            .ok_or_else(|| format!("Workflow '{id}' not found"))
    }

    async fn workflow(&self, scope: &OrganizationScope, id: &str) -> Option<WorkflowDefinition> {
        self.registry.get(scope, id).await
    }

    async fn save_workflow(
        &self,
        scope: &OrganizationScope,
        workflow: &WorkflowDefinition,
    ) -> Result<(), String> {
        if let Some(lease) = &self.stock_add {
            self.store.stock_add_verify_held_gate(lease)?;
        }
        if let Some(database) = &self.report_database {
            let mut workflow = workflow.clone();
            workflow.database = Some(database.clone());
            return self.registry.save(scope, &workflow).await;
        }
        self.registry.save(scope, workflow).await
    }
}

pub(crate) fn form_view_mode() -> ViewMode {
    ViewMode::Chart
}

#[cfg(test)]
fn entries_without_writer_lock(path: &Path) -> usize {
    std::fs::read_dir(path)
        .unwrap()
        .map(Result::unwrap)
        .filter(|e| e.file_name() != ".datazen-dashboard-writer-v1.lock")
        .count()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod native_first_board_tests;

#[cfg(test)]
mod native_dashboard_board_create_tests;

#[cfg(test)]
mod native_dashboard_board_rename_tests;

#[cfg(test)]
mod native_dashboard_catalog_tests;

#[cfg(test)]
mod native_dashboard_binding_tests;

#[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
pub(crate) use workflow_observation::{observe_integer_table, IntegerTableObservation};
#[cfg(all(
    target_os = "linux",
    feature = "native-workflow-widget-run",
    feature = "native-legacy-dashboard-report"
))]
pub(crate) fn stock_scalar_plan(
    sql: &str,
) -> Option<datazen_driver_api::retained_report::IntegerReportProjection> {
    workflow_observation::parse_integer_table(sql)
}
