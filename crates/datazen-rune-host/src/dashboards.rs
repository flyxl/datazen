//! The host's workflows and dashboards (N13): two JSON files under the data
//! directory, written atomically. The workflow definitions go through the
//! registry use case (`datazen::workflow::application::registry`), the
//! dashboard rows through the dashboard domain rules
//! (`datazen::dashboard::domain::repository`) — the stores only move rows;
//! every rule that decides what a saved workflow or a dashboard contains
//! stays in the use cases, never here.
//!
//! The native host is single-tenant: one organization (`desktop`), one pair
//! of files. The repository contracts carry an [`OrganizationScope`] for
//! multi-tenant hosts; this store ignores it — the adapter only ever passes
//! the one scope.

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

/// The sole dashboard identity surfaced by the native host.
/// Old report callers retain their implicit creation compatibility.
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

/// The one organization a desktop process recognizes.
pub(crate) fn host_scope() -> OrganizationScope {
    OrganizationScope::from_context(crate::host_request_context())
}

/// The UI's widget ids (N13): the first 16 hex characters of the widget's
/// UUID — a stable `u64` for the same widget across restarts, the shape the
/// UI's port speaks.
pub(crate) fn widget_ui_id(id: &str) -> u64 {
    id.replace('-', "")
        .get(..16)
        .and_then(|hex| u64::from_str_radix(hex, 16).ok())
        .unwrap_or(0)
}

/// A workflow id the registry accepts (alphanumeric, dash, underscore): the
/// name's slug, or a hash when the name has no slug characters. A slug
/// another workflow already owns gets the hash suffix — ids stay unique,
/// names decide identity.
pub(crate) fn workflow_id_for(name: &str, taken: &[String]) -> String {
    let slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let base = slug.trim_matches('-').to_owned();
    let mut id = if base.is_empty() {
        format!("wf-{:x}", fnv1a(name))
    } else {
        base
    };
    if taken.iter().any(|taken| taken == &id) {
        id = format!("{id}-{:x}", fnv1a(name));
    }
    id
}

/// FNV-1a: a stable hash with no dependency.
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// One step as the UI's workflow editor shows it (N13): a query step is its
/// SQL; every other kind names itself.
pub(crate) fn step_text(step: &WorkflowStep) -> String {
    match step {
        WorkflowStep::Query { sql, .. } => sql.clone(),
        WorkflowStep::Command { command, .. } => format!("[command] {command}"),
        WorkflowStep::Ai { .. } => "[ai step]".into(),
        WorkflowStep::Condition { .. } => "[condition]".into(),
        WorkflowStep::ForEach { .. } => "[foreach]".into(),
        WorkflowStep::Merge { .. } => "[merge]".into(),
        WorkflowStep::Transform { .. } => "[transform]".into(),
    }
}

/// The workflow store: a JSON array of definition records, written
/// atomically. The registry use case reads and writes through the
/// repository contract; this side only moves rows.
#[derive(Clone)]
pub struct FileWorkflowStore {
    path: PathBuf,
    /// Same directory chosen by host assembly for this store, resolved once.
    edit_root: Option<PathBuf>,
    state: Arc<Mutex<Vec<WorkflowDefinitionRecord>>>,
    strict_stock_append: bool,
}

impl FileWorkflowStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let records = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => Vec::new(),
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))?,
        };
        Ok(Self {
            path: path.to_owned(),
            edit_root: path
                .parent()
                .and_then(|parent| std::fs::canonicalize(parent).ok()),
            state: Arc::new(Mutex::new(records)),
            strict_stock_append: false,
        })
    }

    /// A stock Add shares the same cache and lock, but checks duplicate JSON keys.
    pub(crate) fn stock_add_registry(&self) -> WorkflowRegistry {
        let mut store = self.clone();
        store.strict_stock_append = true;
        WorkflowRegistry::new(Arc::new(store), Vec::new())
    }

    fn persist(&self, records: &[WorkflowDefinitionRecord]) -> Result<(), String> {
        let text = serde_json::to_string_pretty(records)
            .map_err(|error| format!("serialize the workflows: {error}"))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, &self.path).map_err(|error| error.to_string())
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
impl FileWorkflowStore {
    pub(crate) fn verified_captured_query_recipe(
        &self,
        anchor: &crate::startup_diagnostics_consent::ProfileAnchor,
        data: &Path,
        id: &str,
    ) -> Option<(WorkflowDefinition, [u8; 32])> {
        let cached = self.get_workflow(&host_scope(), id).ok()??;
        let saved =
            workflow_observation::observe_hidden_dashboard_workflow(anchor, data, &cached).ok()?;
        let definition =
            datazen::workflow::domain::repository::decode_definition(&saved.record.definition_yaml)
                .ok()?;
        (definition.id == id && definition.visibility == WorkflowVisibility::DashboardHidden)
            .then_some((definition, saved.content_revision))
    }
}

impl WorkflowDefinitionRepository for FileWorkflowStore {
    fn get_workflow(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<Option<WorkflowDefinitionRecord>, String> {
        let records = self.state.lock().expect("the workflow store lock");
        Ok(records.iter().find(|record| record.id == id).cloned())
    }

    fn list_workflows(
        &self,
        _scope: &OrganizationScope,
        visibility: WorkflowVisibility,
    ) -> Result<Vec<WorkflowDefinitionRecord>, String> {
        let records = self.state.lock().expect("the workflow store lock");
        Ok(records
            .iter()
            .filter(|record| record.visibility == visibility)
            .cloned()
            .collect())
    }

    fn upsert_workflow(
        &self,
        _scope: &OrganizationScope,
        record: &WorkflowDefinitionRecord,
    ) -> Result<(), String> {
        let mut records = self
            .state
            .lock()
            .map_err(|_| "The workflow store is unavailable.")?;
        // A Dashboard SQL Save creates one fresh hidden recipe. Do not rewrite
        // the entire cached workflows.json (or use its legacy fixed .tmp path)
        // just to append this one row. Existing workflow updates are unchanged.
        if record.visibility == WorkflowVisibility::DashboardHidden
            && !records.iter().any(|existing| existing.id == record.id)
        {
            return self
                .append_new_record(&mut records, record.clone(), self.strict_stock_append)
                .map_err(|_| "The workflow store changed or is unavailable.".to_owned());
        }
        let mut candidate = records.clone();
        match candidate
            .iter_mut()
            .find(|existing| existing.id == record.id)
        {
            Some(existing) => *existing = record.clone(),
            None => candidate.push(record.clone()),
        }
        self.persist(&candidate)?;
        *records = candidate;
        Ok(())
    }

    fn delete_workflow(&self, _scope: &OrganizationScope, id: &str) -> Result<(), String> {
        let mut records = self.state.lock().expect("the workflow store lock");
        if !records.iter().any(|record| record.id == id) {
            return Ok(());
        }
        let updated = records
            .iter()
            .filter(|record| record.id != id)
            .cloned()
            .collect::<Vec<_>>();
        self.persist(&updated)?;
        *records = updated;
        Ok(())
    }
}

/// Exact original Workflow history provenance; no duplicated output or SQL.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DashboardWorkflowCapture {
    board_id: String,
    widget_id: String,
    workflow_id: String,
    run_id: String,
}

/// The dashboard document: the dashboard rows and the widget rows, one JSON
/// file, written atomically.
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

/// The dashboard store: one JSON file of dashboard and widget rows. The
/// domain rules (what a dashboard contains, when a widget is removed) live
/// in `datazen::dashboard`; this side only persists rows.
pub struct FileDashboardStore {
    path: PathBuf,
    state: Mutex<DashboardDocument>,
    known_board_shape: bool,
}

impl FileDashboardStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let (document, known_board_shape) = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (DashboardDocument::default(), true)
            }
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => (DashboardDocument::default(), true),
            Ok(text) => (
                serde_json::from_str(&text)
                    .map_err(|error| format!("parse {}: {error}", path.display()))?,
                known_dashboard_document(&text, false),
            ),
        };
        Ok(Self {
            path: path.to_owned(),
            state: Mutex::new(document),
            known_board_shape,
        })
    }

    /// Cache-only read for the native route. An unknown or inconsistent
    /// document must not be surfaced as a newly empty workspace.
    pub(crate) fn native_board(
        &self,
    ) -> Result<Option<datazen_ui_api::NativeDashboardBoard>, String> {
        if !self.known_board_shape {
            return Err(UNSUPPORTED_BOARDS.into());
        }
        let current = self
            .state
            .lock()
            .map_err(|_| DASHBOARD_UNAVAILABLE.to_owned())?;
        Self::native_board_in(&current)
    }

    fn native_board_in(
        document: &DashboardDocument,
    ) -> Result<Option<datazen_ui_api::NativeDashboardBoard>, String> {
        match document.dashboards.as_slice() {
            [] if document.widgets.is_empty() => Ok(None),
            [row]
                if row.id == DEFAULT_DASHBOARD_ID
                    && !row.name.trim().is_empty()
                    && document
                        .widgets
                        .iter()
                        .all(|widget| widget.dashboard_id == row.id) =>
            {
                Ok(Some(datazen_ui_api::NativeDashboardBoard {
                    id: row.id.clone(),
                    name: row.name.clone(),
                }))
            }
            _ => Err(UNSUPPORTED_BOARDS.into()),
        }
    }

    /// A separate, read-only projection of the dashboard repository records.
    /// Validate one snapshot under its lock: using the widget creation host's
    /// dashboard resolver here would create a board on a miss.
    pub(crate) fn list_native_dashboard_boards(
        &self,
    ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError> {
        if !self.known_board_shape {
            return Err(NativeDashboardCatalogError::InvalidCatalog);
        }
        let current = self
            .state
            .lock()
            .map_err(|_| NativeDashboardCatalogError::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(NativeDashboardCatalogError::InvalidCatalog);
        }
        Ok(current
            .dashboards
            .iter()
            .map(|row| NativeDashboardBoard {
                id: row.id.clone(),
                name: row.name.clone(),
            })
            .collect())
    }

    pub(crate) fn resolve_native_dashboard_board(
        &self,
        id: &str,
    ) -> Result<Option<NativeDashboardBoard>, NativeDashboardCatalogError> {
        Ok(self
            .list_native_dashboard_boards()?
            .into_iter()
            .find(|board| board.id == id))
    }

    pub(crate) fn read_native_dashboard(
        &self,
        registry: &dyn WorkflowDefinitionRepository,
        id: &str,
    ) -> Result<Option<NativeDashboardReadback>, NativeDashboardCatalogError> {
        use NativeDashboardCatalogError as Error;
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        // Only persisted board and widget rows belong to one registry
        // snapshot. Release its lock before touching the workflow registry.
        let (board, mut widgets, captures, query_widgets, pending_widgets) = {
            let current = self.state.lock().map_err(|_| Error::Unavailable)?;
            if !Self::catalog_is_valid(&current) {
                return Err(Error::InvalidCatalog);
            }
            let Some(board) = current.dashboards.iter().find(|row| row.id == id) else {
                return Ok(None);
            };
            let widgets = current
                .widgets
                .iter()
                .filter(|row| row.dashboard_id == id)
                .cloned()
                .collect::<Vec<_>>();
            let captures = current
                .workflow_captures
                .iter()
                .filter(|capture| capture.board_id == id)
                .map(|capture| (capture.widget_id.clone(), capture.run_id.clone()))
                .collect::<std::collections::HashMap<_, _>>();
            let query_widgets = current
                .query_captures
                .iter()
                .filter(|capture| capture.board_id == id)
                .map(|capture| capture.widget_id.clone())
                .collect::<HashSet<_>>();
            let pending_widgets = current
                .pending_query_reports
                .iter()
                .filter(|recipe| recipe.board_id == id)
                .map(|recipe| recipe.widget_id.clone())
                .collect::<HashSet<_>>();
            (
                NativeDashboardBoard {
                    id: board.id.clone(),
                    name: board.name.clone(),
                },
                widgets,
                captures,
                query_widgets,
                pending_widgets,
            )
        };
        widgets.sort_by_key(|row| row.sort_order);
        let mut native_ids = std::collections::HashMap::new();
        for row in &widgets {
            *native_ids.entry(widget_ui_id(&row.id)).or_insert(0) += 1;
        }
        let widgets = widgets
            .into_iter()
            .map(|row| {
                if pending_widgets.contains(&row.id) {
                    return Ok(NativeDashboardWidgetIdentity {
                        id: row.id,
                        title: row.title,
                        workflow_id: row.workflow_id,
                        source: NativeDashboardWidgetSource::PendingQueryReport,
                        captured_run_id: None,
                        layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                            x: row.layout_x,
                            y: row.layout_y,
                            w: row.layout_w,
                            h: row.layout_h,
                        },
                    });
                }
                let record = registry
                    .get_workflow(&host_scope(), &row.workflow_id)
                    .map_err(|_| Error::Unavailable)?;
                #[cfg(all(
                    target_os = "linux",
                    feature = "native-workflow-widget-run",
                    feature = "native-legacy-dashboard-report"
                ))]
                let scalar_chart = record
                    .as_ref()
                    .filter(|r| {
                        r.id == row.workflow_id
                            && id == DEFAULT_DASHBOARD_ID
                            && !captures.contains_key(&row.id)
                            && !query_widgets.contains(&row.id)
                    })
                    .and_then(|r| workflow_observation::scalar_chart_source(&row, r));
                let source = match record {
                    None => NativeDashboardWidgetSource::MissingWorkflow,
                    Some(record) if record.id != row.workflow_id => {
                        return Err(Error::InvalidCatalog);
                    }
                    Some(record)
                        if record.visibility == WorkflowVisibility::User
                            && row.view_mode == "table" =>
                    {
                        NativeDashboardWidgetSource::SavedWorkflowTable
                    }
                    Some(record)
                        if record.visibility == WorkflowVisibility::DashboardHidden
                            && query_widgets.contains(&row.id) =>
                    {
                        NativeDashboardWidgetSource::RetainedQueryChart
                    }
                    Some(record)
                        if row.view_mode == "table"
                            && row.enabled
                            && row.refresh_mode == "manual"
                            && row.refresh_sec.is_none()
                            && !captures.contains_key(&row.id)
                            && stock_sql_add::is_generated_sql_recipe(&row, &record) =>
                    {
                        NativeDashboardWidgetSource::IdleSqlTable
                    }
                    #[cfg(all(
                        target_os = "linux",
                        feature = "native-workflow-widget-run",
                        feature = "native-legacy-dashboard-report"
                    ))]
                    Some(_) if scalar_chart.is_some() => scalar_chart.unwrap(),
                    Some(record)
                        if record.visibility == WorkflowVisibility::DashboardHidden
                            && row.view_mode == "chart"
                            && (id == DEFAULT_DASHBOARD_ID
                                || stock_sql_add::is_generated_sql_recipe(&row, &record))
                            && uuid::Uuid::parse_str(&row.id).is_ok()
                            && native_ids.get(&widget_ui_id(&row.id)) == Some(&1) =>
                    {
                        NativeDashboardWidgetSource::LegacyDefaultChart {
                            native_id: widget_ui_id(&row.id),
                        }
                    }
                    Some(_) => NativeDashboardWidgetSource::UnsupportedWidget,
                };
                let captured_run_id = captures.get(&row.id).cloned();
                Ok(NativeDashboardWidgetIdentity {
                    id: row.id,
                    title: row.title,
                    workflow_id: row.workflow_id,
                    source,
                    captured_run_id,
                    layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                        x: row.layout_x,
                        y: row.layout_y,
                        w: row.layout_w,
                        h: row.layout_h,
                    },
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(NativeDashboardReadback { board, widgets }))
    }

    pub(crate) fn set_native_dashboard_layout(
        &self,
        request: datazen_ui_api::native_dashboard_layout::Request,
    ) -> Result<(), datazen_ui_api::native_dashboard_layout::Error> {
        use datazen_ui_api::native_dashboard_layout::{validate, Error, Placement};

        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let board = current
            .dashboards
            .iter()
            .find(|board| board.id == request.board_id)
            .ok_or(Error::BoardNotFound)?;
        let columns = board.layout_cols;
        if !validate(&request.placements, columns) {
            return Err(Error::InvalidLayout);
        }

        let mut rows = current
            .widgets
            .iter()
            .filter(|widget| widget.dashboard_id == request.board_id)
            .map(|widget| Placement {
                widget_id: widget.id.clone(),
                layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                    x: widget.layout_x,
                    y: widget.layout_y,
                    w: widget.layout_w,
                    h: widget.layout_h,
                },
            })
            .collect::<Vec<_>>();
        rows.sort_by(|left, right| left.widget_id.cmp(&right.widget_id));

        let mut expected = request.expected.clone();
        expected.sort_by(|left, right| left.widget_id.cmp(&right.widget_id));
        let mut placements = request.placements.clone();
        placements.sort_by(|left, right| left.widget_id.cmp(&right.widget_id));
        if rows != expected
            || rows.len() != placements.len()
            || rows
                .iter()
                .zip(&placements)
                .any(|(before, after)| before.widget_id != after.widget_id)
        {
            return Err(Error::Stale);
        }

        let mut document = current.clone();
        for placement in &placements {
            let widget = document
                .widgets
                .iter_mut()
                .find(|widget| {
                    widget.dashboard_id == request.board_id && widget.id == placement.widget_id
                })
                .ok_or(Error::Stale)?;
            widget.layout_x = placement.layout.x;
            widget.layout_y = placement.layout.y;
            widget.layout_w = placement.layout.w;
            widget.layout_h = placement.layout.h;
            widget.updated_at = chrono::Utc::now().to_rfc3339();
        }

        let mut order = placements;
        order.sort_by(|left, right| {
            (left.layout.y, left.layout.x, &left.widget_id).cmp(&(
                right.layout.y,
                right.layout.x,
                &right.widget_id,
            ))
        });
        for (index, placement) in order.into_iter().enumerate() {
            let widget = document
                .widgets
                .iter_mut()
                .find(|widget| {
                    widget.dashboard_id == request.board_id && widget.id == placement.widget_id
                })
                .ok_or(Error::Stale)?;
            widget.sort_order = i32::try_from(index).map_err(|_| Error::InvalidLayout)?;
        }

        self.persist(&current, &document)
            .map_err(|_| Error::PersistFailed)?;
        *current = document;
        Ok(())
    }

    pub(crate) fn supports_native_board_rename(&self) -> bool {
        self.known_board_shape
            && self.state.lock().is_ok_and(|document| {
                !document.dashboards.is_empty() && Self::catalog_is_valid(&document)
            })
    }

    pub(crate) fn rename_native_board(
        &self,
        request: datazen_ui_api::native_dashboard_board_rename::Request,
    ) -> Result<
        datazen_ui_api::native_dashboard_board_rename::Outcome,
        datazen_ui_api::native_dashboard_board_rename::Error,
    > {
        use datazen_ui_api::native_dashboard_board_rename::{Error, Outcome, MAX_NAME_BYTES};

        let name = request.name.trim();
        if request.name.len() > MAX_NAME_BYTES
            || name.is_empty()
            || request.name.chars().any(char::is_control)
        {
            return Err(Error::InvalidName);
        }
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let Some(index) = current
            .dashboards
            .iter()
            .position(|row| row.id == request.expected.id && row.name == request.expected.name)
        else {
            return Err(Error::CatalogChanged);
        };
        let changed = name != request.expected.name;
        let (original, raw, metadata) = self.rename_disk_snapshot(changed)?;
        let mut disk = Self::verified_rename_document(&raw, &current)?;
        if !changed {
            return Ok(Outcome::Unchanged(request.expected));
        }

        let mut candidate = current.clone();
        let row = &mut candidate.dashboards[index];
        row.name = name.to_owned();
        row.updated_at = chrono::Utc::now().to_rfc3339();
        let identity = NativeDashboardBoard {
            id: row.id.clone(),
            name: row.name.clone(),
        };
        let raw_row = disk
            .get_mut("dashboards")
            .and_then(serde_json::Value::as_array_mut)
            .and_then(|rows| rows.get_mut(index))
            .and_then(serde_json::Value::as_object_mut)
            .ok_or(Error::InvalidCatalog)?;
        if raw_row.get("id").and_then(serde_json::Value::as_str)
            != Some(request.expected.id.as_str())
            || raw_row.get("name").and_then(serde_json::Value::as_str)
                != Some(request.expected.name.as_str())
        {
            return Err(Error::CatalogChanged);
        }
        raw_row.insert("name".into(), row.name.clone().into());
        raw_row.insert("updatedAt".into(), row.updated_at.clone().into());
        self.publish_renamed_document(&original, &raw, &metadata, &disk)?;
        *current = candidate;
        Ok(Outcome::Renamed(identity))
    }

    fn verified_rename_document(
        raw: &[u8],
        expected: &DashboardDocument,
    ) -> Result<serde_json::Value, datazen_ui_api::native_dashboard_board_rename::Error> {
        use datazen_ui_api::native_dashboard_board_rename::Error;

        let native_widget_edit::UniqueJson(original) =
            serde_json::from_slice(raw).map_err(|_| Error::InvalidCatalog)?;
        let mut comparison = original.as_object().cloned().ok_or(Error::InvalidCatalog)?;
        let expected = serde_json::to_value(expected).map_err(|_| Error::InvalidCatalog)?;
        // These two known arrays are omitted by the canonical serializer when
        // empty. Normalize their encoding ONLY for comparison; everything else,
        // including unknown nested fields, must still match the live snapshot.
        for key in [
            "workflow_captures",
            "query_captures",
            "pending_query_reports",
        ] {
            if comparison
                .get(key)
                .and_then(serde_json::Value::as_array)
                .is_some_and(Vec::is_empty)
            {
                comparison.remove(key);
            }
        }
        if serde_json::Value::Object(comparison) != expected {
            return Err(Error::CatalogChanged);
        }
        Ok(original)
    }

    fn rename_disk_snapshot(
        &self,
        writable: bool,
    ) -> Result<
        (std::fs::File, Vec<u8>, std::fs::Metadata),
        datazen_ui_api::native_dashboard_board_rename::Error,
    > {
        use datazen_ui_api::native_dashboard_board_rename::Error;
        use std::io::Read;

        let named = std::fs::symlink_metadata(&self.path).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::CatalogChanged
            } else {
                Error::PersistFailed
            }
        })?;
        if !named.is_file() {
            return Err(Error::InvalidCatalog);
        }
        #[cfg(unix)]
        let mut file = {
            use rustix::fs::{open, Mode, OFlags};
            let access = if writable {
                OFlags::RDWR
            } else {
                OFlags::RDONLY
            };
            let fd = open(
                &self.path,
                access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| match error {
                rustix::io::Errno::NOENT => Error::CatalogChanged,
                rustix::io::Errno::LOOP => Error::InvalidCatalog,
                _ => Error::PersistFailed,
            })?;
            std::fs::File::from(fd)
        };
        #[cfg(not(unix))]
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(writable)
            .open(&self.path)
            .map_err(|_| Error::PersistFailed)?;
        let opened = file.metadata().map_err(|_| Error::PersistFailed)?;
        if !opened.is_file() {
            return Err(Error::InvalidCatalog);
        }
        if writable && opened.permissions().readonly() {
            return Err(Error::PersistFailed);
        }
        let mut raw = Vec::new();
        file.read_to_end(&mut raw)
            .map_err(|_| Error::PersistFailed)?;
        let current = std::fs::symlink_metadata(&self.path).map_err(|_| Error::CatalogChanged)?;
        if !current.is_file() {
            return Err(Error::InvalidCatalog);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if opened.nlink() != 1 || current.nlink() != 1 {
                return Err(Error::InvalidCatalog);
            }
            if (named.dev(), named.ino()) != (opened.dev(), opened.ino())
                || (current.dev(), current.ino()) != (opened.dev(), opened.ino())
            {
                return Err(Error::CatalogChanged);
            }
        }
        Ok((file, raw, opened))
    }

    fn publish_renamed_document(
        &self,
        original: &std::fs::File,
        raw: &[u8],
        metadata: &std::fs::Metadata,
        document: &impl serde::Serialize,
    ) -> Result<(), datazen_ui_api::native_dashboard_board_rename::Error> {
        self.publish_checked_document(original, raw, metadata, document, || true)
    }

    fn publish_checked_document(
        &self,
        original: &std::fs::File,
        raw: &[u8],
        metadata: &std::fs::Metadata,
        document: &impl serde::Serialize,
        eligible: impl FnOnce() -> bool,
    ) -> Result<(), datazen_ui_api::native_dashboard_board_rename::Error> {
        use datazen_ui_api::native_dashboard_board_rename::Error;
        let writer = writer_gate::Gate::acquire(&self.path).map_err(|_| Error::PersistFailed)?;
        self.publish_checked_document_under_gate(
            original, raw, metadata, document, eligible, &writer,
        )
    }

    fn publish_checked_document_under_gate(
        &self,
        original: &std::fs::File,
        raw: &[u8],
        metadata: &std::fs::Metadata,
        document: &impl serde::Serialize,
        eligible: impl FnOnce() -> bool,
        writer: &writer_gate::Gate,
    ) -> Result<(), datazen_ui_api::native_dashboard_board_rename::Error> {
        use datazen_ui_api::native_dashboard_board_rename::Error;

        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut stage = tempfile::Builder::new()
            .prefix(".dashboard-rename-")
            .tempfile_in(parent)
            .map_err(|_| Error::PersistFailed)?;
        serde_json::to_writer_pretty(stage.as_file_mut(), document)
            .map_err(|_| Error::PersistFailed)?;
        stage
            .as_file()
            .set_permissions(metadata.permissions())
            .map_err(|_| Error::PersistFailed)?;
        stage
            .as_file_mut()
            .sync_all()
            .map_err(|_| Error::PersistFailed)?;

        // The exact original bytes (not the comparison projection) are the
        // revision; retain the original fd through the final rename and reject
        // a different inode even when it has identical bytes. Like the other
        // publisher, this is not compare-and-swap across processes.
        let (_latest_file, latest_raw, latest_metadata) = self.rename_disk_snapshot(true)?;
        let held = original.metadata().map_err(|_| Error::PersistFailed)?;
        if latest_raw != raw
            || latest_metadata.permissions() != metadata.permissions()
            || held.permissions() != metadata.permissions()
        {
            return Err(Error::CatalogChanged);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (held.dev(), held.ino()) != (latest_metadata.dev(), latest_metadata.ino())
                || held.nlink() != 1
            {
                return Err(Error::CatalogChanged);
            }
        }
        if !eligible() {
            return Err(Error::CatalogChanged);
        }
        writer
            .verify(&self.path)
            .map_err(|_| Error::PersistFailed)?;
        stage
            .persist(&self.path)
            .map(|_| ())
            .map_err(|_| Error::PersistFailed)
    }

    pub(crate) fn has_exact_capture(
        &self,
        board_id: &str,
        widget_id: &str,
        workflow_id: &str,
        run_id: &str,
    ) -> Result<bool, NativeDashboardCatalogError> {
        let current = self
            .state
            .lock()
            .map_err(|_| NativeDashboardCatalogError::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(NativeDashboardCatalogError::InvalidCatalog);
        }
        Ok(current.workflow_captures.iter().any(|capture| {
            capture.board_id == board_id
                && capture.widget_id == widget_id
                && capture.workflow_id == workflow_id
                && capture.run_id == run_id
        }))
    }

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

    pub(crate) fn bind_visible_workflow(
        &self,
        registry: &dyn WorkflowDefinitionRepository,
        target: NativeWorkflowDashboardTarget,
        workflow_id: &str,
        run_id: Option<&str>,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::PersistFailed)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let workflow = registry
            .get_workflow(&host_scope(), workflow_id)
            .map_err(|_| Error::WorkflowStoreUnavailable)?
            .filter(|record| record.id == workflow_id)
            .ok_or(Error::WorkflowNotFound)?;
        if workflow.visibility != WorkflowVisibility::User {
            return Err(Error::WorkflowNotVisible);
        }
        let mut candidate = current.clone();
        let board = match target {
            NativeWorkflowDashboardTarget::Existing { id } => {
                let record = candidate
                    .dashboards
                    .iter()
                    .find(|row| row.id == id)
                    .ok_or(Error::BoardNotFound)?;
                let mut rows: Vec<_> = candidate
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
                dashboard_rules::dashboard_from_record(record, widgets)
            }
            NativeWorkflowDashboardTarget::New { name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::InvalidBoardName);
                }
                let id = uuid::Uuid::new_v4().to_string();
                if candidate.dashboards.iter().any(|row| row.id == id) {
                    return Err(Error::CatalogChanged);
                }
                let board = empty_dashboard(&id, name);
                candidate
                    .dashboards
                    .push(dashboard_rules::dashboard_to_record(&board));
                board
            }
        };
        if board
            .widgets
            .iter()
            .any(|widget| widget.layout.y.checked_add(widget.layout.h).is_none())
        {
            return Err(Error::InvalidCatalog);
        }
        let widget =
            visible_workflow_widget(&board, workflow_id, workflow.name, ViewMode::Table, None);
        if candidate.widgets.iter().any(|row| row.id == widget.id) {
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
        let row = candidate
            .dashboards
            .iter_mut()
            .find(|row| row.id == board.id)
            .ok_or(Error::CatalogChanged)?;
        row.updated_at = chrono::Utc::now().to_rfc3339();
        candidate
            .widgets
            .push(dashboard_rules::widget_to_record(&widget, &board.id, order));
        if let Some(run_id) = run_id {
            candidate.workflow_captures.push(DashboardWorkflowCapture {
                board_id: board.id.clone(),
                widget_id: widget.id.clone(),
                workflow_id: workflow_id.to_owned(),
                run_id: run_id.to_owned(),
            });
        }
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::InvalidCatalog);
        }
        self.publish_workflow_binding(&current, &candidate)?;
        *current = candidate;
        Ok(NativeWorkflowDashboardBinding {
            board: NativeDashboardBoard {
                id: board.id,
                name: board.name,
            },
            widget_id: widget.id,
        })
    }

    /// Publish both rows (including a newly created board) at once. Refuse a
    /// changed or unrecognized document instead of overwriting it from cache.
    /// The state lock serializes this process; this is not an OS file lock.
    fn publish_workflow_binding(
        &self,
        before: &DashboardDocument,
        after: &DashboardDocument,
    ) -> Result<(), NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;
        let writer = writer_gate::Gate::acquire(&self.path).map_err(|_| Error::PersistFailed)?;
        let checked = |path: &Path| -> Result<Option<(Vec<u8>, std::fs::Permissions)>, Error> {
            match std::fs::symlink_metadata(path) {
                Ok(meta) if meta.is_file() => {
                    let permissions = meta.permissions();
                    if permissions.readonly()
                        || std::fs::OpenOptions::new().write(true).open(path).is_err()
                    {
                        return Err(Error::PersistFailed);
                    }
                    Ok(Some((
                        std::fs::read(path).map_err(|_| Error::PersistFailed)?,
                        permissions,
                    )))
                }
                Ok(_) => Err(Error::InvalidCatalog),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(Error::PersistFailed),
            }
        };
        let original = checked(&self.path)?;
        let was_empty = before.dashboards.is_empty() && before.widgets.is_empty();
        match &original {
            None if was_empty => {}
            Some((raw, _))
                if was_empty
                    && std::str::from_utf8(raw)
                        .is_ok_and(|text| known_dashboard_document(text, true)) => {}
            Some((raw, _)) => {
                let snapshot = serde_json::to_value(before).map_err(|_| Error::InvalidCatalog)?;
                let native_widget_edit::UniqueJson(disk) =
                    serde_json::from_slice(raw).map_err(|_| Error::InvalidCatalog)?;
                if disk != snapshot {
                    return Err(Error::CatalogChanged);
                }
            }
            None => return Err(Error::CatalogChanged),
        }
        if !Self::catalog_is_valid(after) {
            return Err(Error::InvalidCatalog);
        }
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut stage = tempfile::Builder::new()
            .prefix(".dashboard-bind-")
            .tempfile_in(parent)
            .map_err(|_| Error::PersistFailed)?;
        let data = serde_json::to_vec_pretty(after).map_err(|_| Error::PersistFailed)?;
        stage.write_all(&data).map_err(|_| Error::PersistFailed)?;
        if let Some((_, permissions)) = &original {
            stage
                .as_file()
                .set_permissions(permissions.clone())
                .map_err(|_| Error::PersistFailed)?;
        }
        stage
            .as_file_mut()
            .sync_all()
            .map_err(|_| Error::PersistFailed)?;
        if checked(&self.path)?.as_ref().map(|(bytes, _)| bytes)
            != original.as_ref().map(|(bytes, _)| bytes)
        {
            return Err(Error::CatalogChanged);
        }
        writer
            .verify(&self.path)
            .map_err(|_| Error::PersistFailed)?;
        let result = if original.is_some() {
            stage.persist(&self.path)
        } else {
            stage.persist_noclobber(&self.path)
        };
        result.map(|_| ()).map_err(|_| Error::PersistFailed)
    }

    pub(crate) fn supports_native_board_creation(&self) -> bool {
        self.known_board_shape
            && self.state.lock().is_ok_and(|current| {
                !current.dashboards.is_empty() && Self::catalog_is_valid(&current)
            })
    }

    pub(crate) fn create_native_board(
        &self,
        request: datazen_ui_api::native_dashboard_board_create::Request,
    ) -> Result<NativeDashboardBoard, datazen_ui_api::native_dashboard_board_create::Error> {
        self.create_native_board_using(request, || uuid::Uuid::new_v4().to_string())
    }

    fn create_native_board_using(
        &self,
        request: datazen_ui_api::native_dashboard_board_create::Request,
        new_id: impl FnOnce() -> String,
    ) -> Result<NativeDashboardBoard, datazen_ui_api::native_dashboard_board_create::Error> {
        use datazen_ui_api::native_dashboard_board_create::{Error, MAX_NAME_BYTES};

        let name = request.name.trim();
        if request.name.len() > MAX_NAME_BYTES
            || name.is_empty()
            || request.name.chars().any(char::is_control)
        {
            return Err(Error::InvalidName);
        }
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        // The selected persisted board is the authority for creating another
        // empty panel. The first board still uses its separate explicit flow.
        if current.dashboards.is_empty() {
            return Err(Error::Unavailable);
        }
        if !current
            .dashboards
            .iter()
            .any(|row| row.id == request.expected.id && row.name == request.expected.name)
        {
            return Err(Error::CatalogChanged);
        }

        let id = new_id();
        if id == DEFAULT_DASHBOARD_ID
            || uuid::Uuid::parse_str(&id).is_err()
            || current.dashboards.iter().any(|row| row.id == id)
        {
            return Err(Error::CatalogChanged);
        }
        let board = dashboard_rules::dashboard_to_record(&empty_dashboard(&id, name));
        let identity = NativeDashboardBoard {
            id,
            name: board.name.clone(),
        };
        let mut candidate = current.clone();
        candidate.dashboards.push(board);
        // Same guarded document publisher as real workflow binding; operating
        // under this store mutex is not a cross-process compare-and-swap.
        self.publish_workflow_binding(&current, &candidate)
            .map_err(|error| match error {
                NativeWorkflowDashboardBindError::CatalogChanged => Error::CatalogChanged,
                NativeWorkflowDashboardBindError::InvalidCatalog => Error::InvalidCatalog,
                _ => Error::PersistFailed,
            })?;
        *current = candidate;
        Ok(identity)
    }

    pub(crate) fn legacy_native_report_board(
        &self,
        registry: &dyn WorkflowDefinitionRepository,
    ) -> Result<Option<NativeDashboardBoard>, datazen_ui_api::native_dashboard_board_create::Error>
    {
        use datazen_ui_api::native_dashboard_board_create::Error;
        let readback = self
            .read_native_dashboard(registry, DEFAULT_DASHBOARD_ID)
            .map_err(|error| match error {
                NativeDashboardCatalogError::InvalidCatalog => Error::InvalidCatalog,
                _ => Error::Unavailable,
            })?;
        Ok(readback.and_then(|readback| {
            readback
                .widgets
                .iter()
                .all(|widget| {
                    matches!(
                        widget.source,
                        NativeDashboardWidgetSource::LegacyDefaultChart { .. }
                    )
                })
                .then_some(readback.board)
        }))
    }

    pub(crate) fn create_first_board(
        &self,
        name: &str,
    ) -> Result<datazen_ui_api::NativeDashboardBoard, String> {
        self.create_first_board_using(name, Self::publish_first_board)
    }

    fn create_first_board_using(
        &self,
        name: &str,
        publish: impl FnOnce(&Self, &DashboardDocument) -> io::Result<()>,
    ) -> Result<datazen_ui_api::NativeDashboardBoard, String> {
        if !self.known_board_shape {
            return Err(UNSUPPORTED_BOARDS.into());
        }
        let mut current = self
            .state
            .lock()
            .map_err(|_| DASHBOARD_UNAVAILABLE.to_owned())?;
        if let Some(existing) = Self::native_board_in(&current)? {
            return Ok(existing); // stable identity/label; do not rewrite file or widgets
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(DASHBOARD_UNAVAILABLE.into());
        }
        let row =
            dashboard_rules::dashboard_to_record(&empty_dashboard(DEFAULT_DASHBOARD_ID, name));
        let board = datazen_ui_api::NativeDashboardBoard {
            id: row.id.clone(),
            name: row.name.clone(),
        };
        let mut candidate = current.clone();
        candidate.dashboards.push(row);
        publish(self, &candidate).map_err(|_| DASHBOARD_UNAVAILABLE.to_owned())?;
        *current = candidate;
        Ok(board)
    }

    fn publish_first_board(&self, document: &DashboardDocument) -> io::Result<()> {
        let writer = writer_gate::Gate::acquire(&self.path)?;
        let (mut stage, replace) = self.stage_first_board(document)?;
        stage.as_file_mut().sync_all()?;
        writer.verify(&self.path)?;
        let result = if replace {
            stage.persist(&self.path)
        } else {
            stage.persist_noclobber(&self.path)
        };
        result.map(|_| ()).map_err(|error| error.error)
    }

    fn stage_first_board(
        &self,
        document: &DashboardDocument,
    ) -> io::Result<(tempfile::NamedTempFile, bool)> {
        // Re-read before replacing a previously empty file. A new/modified
        // store, unknown keys/rows, links and malformed data are not consent
        // to discard an existing document. This check is process-local, not
        // a cross-process merge guarantee.
        let permissions = match std::fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.is_file() => {
                let bytes = std::fs::read_to_string(&self.path)?;
                if !known_dashboard_document(&bytes, true) {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "dashboard store is no longer empty",
                    ));
                }
                Some(
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(&self.path)?
                        .metadata()?
                        .permissions(),
                )
            }
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "dashboard store is not a regular file",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut stage = tempfile::Builder::new()
            .prefix(".dashboard-first-")
            .tempfile_in(parent)?;
        stage.write_all(&serde_json::to_vec_pretty(document).map_err(io::Error::other)?)?;
        let replace = permissions.is_some();
        if let Some(permissions) = permissions {
            stage.as_file().set_permissions(permissions)?;
        }
        Ok((stage, replace))
    }

    fn persist(
        &self,
        before: &DashboardDocument,
        after: &DashboardDocument,
    ) -> Result<(), DashboardRepositoryError> {
        self.publish_workflow_binding(before, after).map_err(|_| {
            DashboardRepositoryError::Db(
                "dashboard document changed or could not be written".into(),
            )
        })
    }
}

fn known_dashboard_document(text: &str, require_empty: bool) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let Ok(native_widget_edit::UniqueJson(serde_json::Value::Object(document))) =
        serde_json::from_str(text)
    else {
        return false;
    };
    document.iter().all(|(key, value)| {
        matches!(
            key.as_str(),
            "dashboards"
                | "widgets"
                | "workflow_captures"
                | "query_captures"
                | "pending_query_reports"
        ) && value
            .as_array()
            .is_some_and(|rows| !require_empty || rows.is_empty())
    })
}

impl DashboardRepository for FileDashboardStore {
    fn list_dashboard_rows(
        &self,
        _scope: &OrganizationScope,
    ) -> Result<Vec<DashboardRecord>, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        Ok(document.dashboards.clone())
    }

    fn dashboard_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<DashboardRecord, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        document
            .dashboards
            .iter()
            .find(|record| record.id == id)
            .cloned()
            .ok_or_else(|| DashboardRepositoryError::NotFound(id.to_owned()))
    }

    fn upsert_dashboard_row(
        &self,
        _scope: &OrganizationScope,
        row: &DashboardRecord,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        match document
            .dashboards
            .iter_mut()
            .find(|existing| existing.id == row.id)
        {
            Some(existing) => *existing = row.clone(),
            None => document.dashboards.push(row.clone()),
        }
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn delete_dashboard_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        document.remove_board(id);
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn set_dashboard_refresh_paused(
        &self,
        _scope: &OrganizationScope,
        id: &str,
        paused: bool,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        let record = document
            .dashboards
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| DashboardRepositoryError::NotFound(id.to_owned()))?;
        record.refresh_paused = paused;
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn list_widget_rows(
        &self,
        _scope: &OrganizationScope,
        dashboard_id: &str,
    ) -> Result<Vec<WidgetRecord>, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        let mut widgets: Vec<WidgetRecord> = document
            .widgets
            .iter()
            .filter(|widget| widget.dashboard_id == dashboard_id)
            .cloned()
            .collect();
        // The stored order is the display order (the domain's save writes
        // `sort_order` as the widget's position).
        widgets.sort_by_key(|widget| widget.sort_order);
        Ok(widgets)
    }

    fn widget_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<WidgetRecord, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        document
            .widgets
            .iter()
            .find(|widget| widget.id == id)
            .cloned()
            .ok_or_else(|| DashboardRepositoryError::NotFound(id.to_owned()))
    }

    fn upsert_widget_row(
        &self,
        _scope: &OrganizationScope,
        row: &WidgetRecord,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        match document
            .widgets
            .iter_mut()
            .find(|existing| existing.id == row.id)
        {
            Some(existing) => *existing = row.clone(),
            None => document.widgets.push(row.clone()),
        }
        document.workflow_captures.retain(|link| {
            link.widget_id != row.id
                || (link.board_id == row.dashboard_id
                    && link.workflow_id == row.workflow_id
                    && row.view_mode == "table")
        });
        document.query_captures.retain(|link| {
            link.widget_id != row.id
                || (link.board_id == row.dashboard_id
                    && link.workflow_id == row.workflow_id
                    && row.view_mode == "chart")
        });
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn delete_widget_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        document.remove_widget(id);
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn find_workflow_refs(
        &self,
        _scope: &OrganizationScope,
        workflow_id: &str,
    ) -> Result<Vec<DashboardWorkflowRef>, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        let refs = document
            .widgets
            .iter()
            .filter(|widget| widget.workflow_id == workflow_id)
            .filter_map(|widget| {
                let dashboard_name = document
                    .dashboards
                    .iter()
                    .find(|dashboard| dashboard.id == widget.dashboard_id)
                    .map(|dashboard| dashboard.name.clone())?;
                Some(DashboardWorkflowRef {
                    workflow_id: widget.workflow_id.clone(),
                    dashboard_id: widget.dashboard_id.clone(),
                    widget_id: widget.id.clone(),
                    dashboard_name,
                    widget_title: widget.title.clone(),
                })
            })
            .collect();
        Ok(refs)
    }
}

/// The dashboard use case's view of the host (N13): dashboards through the
/// domain rules over the file store, workflows through the registry use
/// case. `create_widget_from_sql` decides everything; this object only
/// answers for the rows.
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
                // A native install starts with one dashboard; its row comes
                // into existence the first time a widget needs it.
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
        // The registry's own store answers: a widget's workflow is a saved
        // workflow like any other, read through the same handle.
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

/// The widget the UI's save form builds (N13): the view mode the port's bar
/// chart reads. The UI's form has no view-mode input, so a saved widget is
/// a chart.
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
mod tests {
    use super::*;
    use datazen::dashboard::application::create::create_widget_from_sql;
    use datazen::workflow::domain::repository::encode_definition;

    fn temp_path(tag: &str, file: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "datazen-rune-dashboards-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(file)
    }

    #[test]
    fn fresh_hidden_workflow_append_preserves_unknown_rows_and_rejects_stale_disk() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflows.json");
        let raw = r#"{"id":"keep","name":"keep","description":"","visibility":"user","definitionYaml":"existing","createdAt":"t","updatedAt":"t","unknown":{"v":1.00}}"#;
        std::fs::write(&path, format!("[{raw}]")).unwrap();
        let store = FileWorkflowStore::open(&path).unwrap();
        let record = WorkflowDefinitionRecord {
            id: "dash-wf-one".into(),
            name: "one".into(),
            description: String::new(),
            definition_yaml: "synthetic".into(),
            visibility: WorkflowVisibility::DashboardHidden,
            created_at: "t".into(),
            updated_at: "t".into(),
        };
        store.upsert_workflow(&host_scope(), &record).unwrap();
        let new = std::fs::read_to_string(&path).unwrap();
        assert!(new.contains(raw));
        let updated = new.replace(r#""name":"keep""#, r#""name":"external edit""#);
        assert_ne!(new, updated);
        std::fs::write(&path, &updated).unwrap();
        let mut next = record;
        next.id = "dash-wf-two".into();
        assert!(store.upsert_workflow(&host_scope(), &next).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), updated);
        assert!(store
            .get_workflow(&host_scope(), &next.id)
            .unwrap()
            .is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_dashboard_writers_refuse_contention_and_stale_cached_documents() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let older = FileDashboardStore::open(&path).unwrap();
        let newer = FileDashboardStore::open(&path).unwrap();
        let gate = writer_gate::Gate::acquire(&path).unwrap();
        assert!(newer.create_first_board("blocked").is_err());
        assert!(!path.exists());
        drop(gate);
        let winner = newer.create_first_board("winner").unwrap();
        let disk = std::fs::read(&path).unwrap();
        let stale = dashboard_rules::dashboard_to_record(&empty_dashboard("stale", "loser"));
        assert!(older.upsert_dashboard_row(&host_scope(), &stale).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), disk);
        assert!(older.list_dashboard_rows(&host_scope()).unwrap().is_empty());
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(reopened.native_board().unwrap(), Some(winner));
    }

    #[test]
    fn dashboard_publishers_refuse_duplicate_keys_even_if_last_value_matches_cache() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let store = FileDashboardStore::open(&path).unwrap();
        let board = store.create_first_board("winner").unwrap();
        let canonical = std::fs::read_to_string(&path).unwrap();
        let duplicate = canonical.replacen(
            r#""name": "winner""#,
            r#""name": "different", "name": "winner""#,
            1,
        );
        assert_ne!(duplicate, canonical);
        std::fs::write(&path, &duplicate).unwrap();
        let row = dashboard_rules::dashboard_to_record(&empty_dashboard("new", "not added"));
        assert!(store.upsert_dashboard_row(&host_scope(), &row).is_err());
        use datazen_ui_api::native_dashboard_board_rename::{Error, Request};
        assert_eq!(
            store.rename_native_board(Request {
                expected: board,
                name: "not renamed".into()
            }),
            Err(Error::InvalidCatalog)
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), duplicate);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_dashboard_writer_refuses_substituted_lock() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let lock = root.path().join(".datazen-dashboard-writer-v1.lock");
        let first = writer_gate::Gate::acquire(&path).unwrap();
        std::fs::rename(&lock, root.path().join("parked-lock")).unwrap();
        let second = writer_gate::Gate::acquire(&path).unwrap();
        assert!(first.verify(&path).is_err());
        assert!(second.verify(&path).is_ok());
    }

    fn definition(name: &str, sql: &str) -> WorkflowDefinition {
        WorkflowDefinition {
            database: None,
            id: name.to_owned(),
            name: name.to_owned(),
            description: "test".into(),
            version: None,
            author: None,
            variables: Vec::new(),
            connection: None,
            steps: vec![WorkflowStep::Query {
                id: "q1".into(),
                sql: sql.to_owned(),
                connection: None,
                database: None,
                timeout_secs: None,
                on_error: None,
            }],
            blocks: Vec::new(),
            output: None,
            timeout_secs: None,
            error_handling: None,
            schedule: None,
            visibility: WorkflowVisibility::User,
        }
    }

    #[test]
    fn a_workflow_round_trips_through_the_registry_over_the_file() {
        let path = temp_path("workflows", "workflows.json");
        let registry = WorkflowRegistry::new(
            Arc::new(FileWorkflowStore::open(&path).unwrap()),
            Vec::new(),
        );
        let scope = host_scope();
        futures_executor::block_on(registry.save(&scope, &definition("etl", "SELECT 1")))
            .expect("the save lands");

        // A fresh registry over the same file reads it back: persistence,
        // not a session cache.
        let registry = WorkflowRegistry::new(
            Arc::new(FileWorkflowStore::open(&path).unwrap()),
            Vec::new(),
        );
        let listed = futures_executor::block_on(registry.list_definitions(&scope));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "etl");
        assert_eq!(
            listed[0].steps,
            vec![WorkflowStep::Query {
                id: "q1".into(),
                sql: "SELECT 1".into(),
                connection: None,
                database: None,
                timeout_secs: None,
                on_error: None,
            }],
            "the stored YAML round-trips as the same definition"
        );
    }

    #[test]
    fn a_widget_created_through_the_use_case_survives_a_reopen() {
        let workflows = temp_path("widget", "workflows.json");
        let dashboards = temp_path("widget", "dashboards.json");
        let registry = WorkflowRegistry::new(
            Arc::new(FileWorkflowStore::open(&workflows).unwrap()),
            Vec::new(),
        );
        let store = Arc::new(FileDashboardStore::open(&dashboards).unwrap());
        let host = HostWidgets::new(Arc::new(registry), Arc::clone(&store));
        let scope = host_scope();

        let result = futures_executor::block_on(create_widget_from_sql(
            &scope,
            &host,
            DEFAULT_DASHBOARD_ID,
            "live",
            "SELECT label, n FROM facts",
            Some("Facts".into()),
            form_view_mode(),
            None,
        ))
        .expect("the widget is created through the use case");
        assert_eq!(result.widget.title, "Facts");

        // A fresh store over the same files (a restarted process) still
        // lists the widget and its hidden workflow.
        let reopened = FileDashboardStore::open(&dashboards).unwrap();
        let widgets = reopened
            .list_widget_rows(&scope, DEFAULT_DASHBOARD_ID)
            .expect("the dashboard row is there");
        assert_eq!(widgets.len(), 1, "the widget survived the reopen");
        assert_eq!(widgets[0].title, "Facts");
        assert_eq!(widgets[0].workflow_id, result.widget.workflow_id);

        let reopened_registry = WorkflowRegistry::new(
            Arc::new(FileWorkflowStore::open(&workflows).unwrap()),
            Vec::new(),
        );
        let hidden =
            futures_executor::block_on(reopened_registry.get(&scope, &result.widget.workflow_id))
                .expect("the hidden workflow survived");
        assert_eq!(hidden.visibility, WorkflowVisibility::DashboardHidden);
        assert!(encode_definition(&hidden)
            .expect("the definition encodes")
            .contains("SELECT label, n FROM facts"));
    }

    #[test]
    fn native_dashboard_layout_reorders_resizes_and_rejects_stale_write() {
        use datazen_ui_api::native_dashboard_layout::{Placement, Request, WidgetLayout};

        let root = tempfile::tempdir().unwrap();
        let workflows = root.path().join("workflows.json");
        let dashboards = root.path().join("dashboards.json");
        let registry = Arc::new(WorkflowRegistry::new(
            Arc::new(FileWorkflowStore::open(&workflows).unwrap()),
            Vec::new(),
        ));
        let store = Arc::new(FileDashboardStore::open(&dashboards).unwrap());
        let host = HostWidgets::new(Arc::clone(&registry), Arc::clone(&store));
        let scope = host_scope();

        let mut ids = Vec::new();
        for title in ["First report", "Second report"] {
            let result = futures_executor::block_on(create_widget_from_sql(
                &scope,
                &host,
                DEFAULT_DASHBOARD_ID,
                "isolated",
                "SELECT 1 AS value",
                Some(title.into()),
                form_view_mode(),
                None,
            ))
            .expect("the isolated widget is created without running its query");
            ids.push(result.widget.id);
        }

        let before = store
            .list_widget_rows(&scope, DEFAULT_DASHBOARD_ID)
            .expect("the two saved widgets are readable");
        assert_eq!(before.len(), 2);
        let expected = before
            .iter()
            .map(|widget| Placement {
                widget_id: widget.id.clone(),
                layout: WidgetLayout {
                    x: widget.layout_x,
                    y: widget.layout_y,
                    w: widget.layout_w,
                    h: widget.layout_h,
                },
            })
            .collect::<Vec<_>>();
        let reordered = datazen_ui_api::native_dashboard_layout::repack(
            vec![expected[1].clone(), expected[0].clone()],
            12,
        )
        .expect("the requested layout packs within the board");
        store
            .set_native_dashboard_layout(Request {
                board_id: DEFAULT_DASHBOARD_ID.into(),
                expected: expected.clone(),
                placements: reordered.clone(),
            })
            .expect("the layout write commits");

        let reopened = FileDashboardStore::open(&dashboards).unwrap();
        let after = reopened
            .list_widget_rows(&scope, DEFAULT_DASHBOARD_ID)
            .expect("a fresh store reads the committed layout");
        assert_eq!(
            after
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec![ids[1].as_str(), ids[0].as_str()]
        );
        for (widget, placement) in after.iter().zip(&reordered) {
            assert_eq!(widget.id, placement.widget_id);
            assert_eq!(
                (
                    widget.layout_x,
                    widget.layout_y,
                    widget.layout_w,
                    widget.layout_h
                ),
                (
                    placement.layout.x,
                    placement.layout.y,
                    placement.layout.w,
                    placement.layout.h,
                )
            );
        }

        let bytes = std::fs::read(&dashboards).unwrap();
        assert_eq!(
            reopened.set_native_dashboard_layout(Request {
                board_id: DEFAULT_DASHBOARD_ID.into(),
                expected,
                placements: reordered,
            }),
            Err(datazen_ui_api::native_dashboard_layout::Error::Stale)
        );
        assert_eq!(std::fs::read(&dashboards).unwrap(), bytes);
    }

    #[test]
    fn widget_ui_ids_are_stable_and_workflow_ids_slug_cleanly() {
        assert_eq!(
            widget_ui_id("6f2c1b4a-9d3e-4f5a-8b7c-1d2e3f4a5b6c"),
            0x6f2c1b4a9d3e4f5a
        );
        assert_eq!(
            widget_ui_id("short"),
            0,
            "an id without 16 hex characters reads 0"
        );
        assert_eq!(workflow_id_for("Nightly Backup", &[]), "nightly-backup");
        // A name with no slug characters falls back to the hash spelling.
        let hashed = workflow_id_for("  数据同步  ", &[]);
        assert!(
            hashed.starts_with("wf-"),
            "the hashed id spells wf-…, got {hashed}"
        );
        // A slug another workflow owns gets the hash suffix.
        let taken = vec!["nightly-backup".to_owned()];
        assert_ne!(workflow_id_for("nightly backup", &taken), "nightly-backup");
    }
}

#[cfg(test)]
mod native_first_board_tests {
    use super::*;

    #[test]
    fn creates_one_real_default_board_and_never_rewrites_it_on_repeat() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("dashboards.json");
        let store = FileDashboardStore::open(&file).unwrap();
        assert!(store.native_board().unwrap().is_none() && !file.exists());
        let created = store.create_first_board("New Dashboard").unwrap();
        assert_eq!(
            (created.id.as_str(), created.name.as_str()),
            ("default", "New Dashboard")
        );
        let bytes = std::fs::read(&file).unwrap();
        let raw: DashboardDocument = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(raw.dashboards.len(), 1);
        assert!(raw.widgets.is_empty());
        assert!(raw.dashboards[0].enabled);
        assert!(!root.path().join("workflows.json").exists());
        assert_eq!(
            store.create_first_board("Must not rename").unwrap(),
            created
        );
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        let reopened = FileDashboardStore::open(&file).unwrap();
        assert_eq!(reopened.native_board().unwrap(), Some(created));
    }

    #[test]
    fn staged_creation_failure_preserves_original_empty_file_and_cache() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("dashboards.json");
        let prior = b"{\n  \"dashboards\": [], \"widgets\": []\n}";
        std::fs::write(&file, prior).unwrap();
        let store = FileDashboardStore::open(&file).unwrap();
        let result = store.create_first_board_using("Not committed", |store, candidate| {
            let (stage, replace) = store.stage_first_board(candidate)?;
            assert!(replace);
            assert!(stage.as_file().metadata()?.len() > 0); // real written bytes
            Err(io::Error::other("injected failure after staging"))
        });
        assert_eq!(result, Err(DASHBOARD_UNAVAILABLE.into()));
        assert_eq!(std::fs::read(&file).unwrap(), prior);
        assert!(store.native_board().unwrap().is_none());
        assert!(FileDashboardStore::open(&file)
            .unwrap()
            .native_board()
            .unwrap()
            .is_none());
        assert_eq!(entries_without_writer_lock(root.path()), 1);
    }

    #[test]
    fn foreign_rows_unknown_shapes_and_late_writes_are_not_empty() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("dashboards.json");
        let unrecognized = br#"{"dashboards":[],"widgets":[],"otherBoards":["retain"]}"#;
        std::fs::write(&file, unrecognized).unwrap();
        let unknown = FileDashboardStore::open(&file).unwrap();
        assert_eq!(unknown.native_board(), Err(UNSUPPORTED_BOARDS.into()));
        assert_eq!(
            unknown.create_first_board("No overwrite"),
            Err(UNSUPPORTED_BOARDS.into())
        );
        assert_eq!(std::fs::read(&file).unwrap(), unrecognized);

        std::fs::remove_file(&file).unwrap();
        let stale = FileDashboardStore::open(&file).unwrap();
        let foreign = DashboardDocument {
            dashboards: vec![dashboard_rules::dashboard_to_record(&empty_dashboard(
                "outside",
                "Foreign board",
            ))],
            widgets: Vec::new(),
            workflow_captures: Vec::new(),
            query_captures: Vec::new(),
            pending_query_reports: Vec::new(),
        };
        let bytes = serde_json::to_vec(&foreign).unwrap();
        std::fs::write(&file, &bytes).unwrap();
        let current = FileDashboardStore::open(&file).unwrap();
        assert_eq!(current.native_board(), Err(UNSUPPORTED_BOARDS.into()));
        assert_eq!(
            current.create_first_board("Must refuse"),
            Err(UNSUPPORTED_BOARDS.into())
        );
        assert_eq!(
            stale.create_first_board("Stale local snapshot"),
            Err(DASHBOARD_UNAVAILABLE.into())
        );
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
}

#[cfg(test)]
mod native_dashboard_board_create_tests {
    use super::*;
    use datazen_ui_api::native_dashboard_board_create::{Error, Request, MAX_NAME_BYTES};

    fn request(expected: &NativeDashboardBoard, name: impl Into<String>) -> Request {
        Request {
            expected: expected.clone(),
            name: name.into(),
        }
    }

    fn with_second_board(path: &Path) -> (FileDashboardStore, NativeDashboardBoard) {
        let first = FileDashboardStore::open(path)
            .unwrap()
            .create_first_board("Same name")
            .unwrap();
        let mut document: DashboardDocument =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        document
            .dashboards
            .push(dashboard_rules::dashboard_to_record(&empty_dashboard(
                "fixture-second",
                "Earlier board",
            )));
        std::fs::write(path, serde_json::to_vec(&document).unwrap()).unwrap();
        (FileDashboardStore::open(path).unwrap(), first)
    }

    #[test]
    fn empty_catalog_lacks_capability_but_singleton_can_append_an_empty_board() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let store = FileDashboardStore::open(&path).unwrap();
        let nonexistent = NativeDashboardBoard {
            id: "default".into(),
            name: "First".into(),
        };
        assert!(!store.supports_native_board_creation());
        assert_eq!(
            store.create_native_board_using(request(&nonexistent, "Panel"), || panic!(
                "empty catalog allocated an ID"
            )),
            Err(Error::Unavailable)
        );
        assert!(!path.exists());

        let first = store.create_first_board("First").unwrap();
        assert!(store.supports_native_board_creation());
        let id = "b70263ea-b23c-4700-8e7d-047d1e2271d2".to_owned();
        let added = store
            .create_native_board_using(request(&first, "Panel"), || id.clone())
            .unwrap();
        assert_eq!(
            added,
            NativeDashboardBoard {
                id,
                name: "Panel".into()
            }
        );
        assert_ne!(added.id, first.id);
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            reopened.list_native_dashboard_boards().unwrap(),
            vec![first.clone(), added.clone()]
        );
        let document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(document["dashboards"][0]["id"], first.id);
        assert_eq!(document["dashboards"][0]["name"], first.name);
        assert_eq!(document["dashboards"][1]["id"], added.id);
        assert_eq!(document["widgets"], serde_json::json!([]));
        assert!(document
            .get("workflow_captures")
            .and_then(serde_json::Value::as_array)
            .is_none_or(Vec::is_empty));
    }

    #[test]
    fn append_empty_board_preserves_default_and_supports_duplicate_label() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let (store, first) = with_second_board(&path);
        assert!(store.supports_native_board_creation());
        let before = store.list_native_dashboard_boards().unwrap();
        let prior: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();

        let id = "310422ca-853a-4ca5-906b-4192c9d18c88".to_owned();
        let added = store
            .create_native_board_using(request(&first, " Same name "), || id.clone())
            .unwrap();
        assert_eq!(
            added,
            NativeDashboardBoard {
                id,
                name: first.name.clone()
            }
        );
        assert_ne!(first.id, added.id);
        let next: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut without_new = next.clone();
        let boards = without_new["dashboards"].as_array_mut().unwrap();
        assert_eq!(boards.len(), 3);
        boards.pop();
        assert_eq!(without_new, prior);

        let registry = FileWorkflowStore::open(&dir.path().join("workflows.json")).unwrap();
        assert_eq!(
            store.legacy_native_report_board(&registry).unwrap(),
            Some(first.clone())
        );
        let mut expected = before;
        expected.push(added.clone());
        assert_eq!(
            FileDashboardStore::open(&path)
                .unwrap()
                .list_native_dashboard_boards()
                .unwrap(),
            expected
        );
        assert!(store
            .read_native_dashboard(&registry, &added.id)
            .unwrap()
            .unwrap()
            .widgets
            .is_empty());
        let unchanged = std::fs::read(&path).unwrap();
        assert_eq!(
            store.create_native_board_using(request(&first, "Collision"), || added.id.clone()),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), unchanged);
    }

    #[test]
    fn invalid_names_unrecognized_and_stale_catalog_never_publish() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let (store, first) = with_second_board(&path);
        let before = store.list_native_dashboard_boards().unwrap();
        let original = std::fs::read(&path).unwrap();
        for bad in [
            "  ".to_owned(),
            "New\nPanel".to_owned(),
            "é".repeat(MAX_NAME_BYTES),
        ] {
            assert_eq!(
                store.create_native_board_using(request(&first, bad), || panic!(
                    "invalid name reached ID allocation"
                )),
                Err(Error::InvalidName)
            );
        }
        let forged = NativeDashboardBoard {
            id: first.id.clone(),
            name: "Stale name".into(),
        };
        assert_eq!(
            store.create_native_board_using(request(&forged, "Panel"), || panic!(
                "stale owner reached ID allocation"
            )),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);

        let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
        changed["dashboards"][0]["name"] = "External rename".into();
        let changed = serde_json::to_vec(&changed).unwrap();
        std::fs::write(&path, &changed).unwrap();
        assert_eq!(
            store.create_native_board(request(&first, "Panel")),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), changed);
        assert_eq!(store.list_native_dashboard_boards().unwrap(), before);

        let mut unknown: serde_json::Value = serde_json::from_slice(&original).unwrap();
        unknown["futureAuthority"] = serde_json::json!(["keep"]);
        let unknown = serde_json::to_vec(&unknown).unwrap();
        std::fs::write(&path, &unknown).unwrap();
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            reopened.create_native_board(request(&first, "Panel")),
            Err(Error::InvalidCatalog)
        );
        assert_eq!(std::fs::read(&path).unwrap(), unknown);
    }
}

#[cfg(test)]
mod native_dashboard_board_rename_tests {
    use super::*;
    use datazen_ui_api::native_dashboard_board_rename::{Error, Outcome, Request, MAX_NAME_BYTES};

    fn expected(id: &str, name: &str) -> NativeDashboardBoard {
        NativeDashboardBoard {
            id: id.into(),
            name: name.into(),
        }
    }

    fn rename(
        store: &FileDashboardStore,
        expected: &NativeDashboardBoard,
        new: &str,
    ) -> Result<Outcome, Error> {
        store.rename_native_board(Request {
            expected: expected.clone(),
            name: new.into(),
        })
    }

    #[test]
    fn updates_only_exact_name_and_timestamp_preserving_widgets_captures_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let mut a = empty_dashboard(DEFAULT_DASHBOARD_ID, "Prior");
        a.created_at = "2000-01-01T00:00:00Z".into();
        a.updated_at = "2001-01-01T00:00:00Z".into();
        a.refresh_paused = true;
        a.enabled = false;
        let b = empty_dashboard("other", "Same");
        let widget =
            visible_workflow_widget(&a, "fixture-flow", "Report".into(), ViewMode::Table, None);
        let before = DashboardDocument {
            dashboards: vec![
                dashboard_rules::dashboard_to_record(&a),
                dashboard_rules::dashboard_to_record(&b),
            ],
            widgets: vec![dashboard_rules::widget_to_record(&widget, &a.id, 0)],
            workflow_captures: vec![DashboardWorkflowCapture {
                board_id: a.id.clone(),
                widget_id: widget.id,
                workflow_id: "fixture-flow".into(),
                run_id: "fixture-run".into(),
            }],
            query_captures: Vec::new(),
            pending_query_reports: Vec::new(),
        };
        let prior = serde_json::to_value(&before).unwrap();
        std::fs::write(&path, serde_json::to_vec(&prior).unwrap()).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        assert!(store.supports_native_board_rename());
        assert_eq!(
            rename(&store, &expected(&a.id, "Prior"), " Same "),
            Ok(Outcome::Renamed(expected(&a.id, "Same")))
        );
        let mut written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["dashboards"][0]["name"], "Same");
        assert_ne!(
            written["dashboards"][0]["updatedAt"],
            prior["dashboards"][0]["updatedAt"]
        );
        written["dashboards"][0]["name"] = prior["dashboards"][0]["name"].clone();
        written["dashboards"][0]["updatedAt"] = prior["dashboards"][0]["updatedAt"].clone();
        assert_eq!(written, prior);
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            reopened.list_native_dashboard_boards().unwrap(),
            vec![expected(&a.id, "Same"), expected(&b.id, "Same")]
        );
    }

    #[test]
    fn recognized_explicit_empty_optional_arrays_survive_noop_and_real_singleton_rename() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let mut default_board = empty_dashboard(DEFAULT_DASHBOARD_ID, "QA Empty Board Comparison");
        default_board.created_at = "2026-01-04T12:00:00Z".into();
        default_board.updated_at = default_board.created_at.clone();
        default_board.layout.row_height = 80;
        let original = serde_json::json!({
            "dashboards": [dashboard_rules::dashboard_to_record(&default_board)],
            "widgets": [],
            "workflow_captures": [],
        });
        let bytes = serde_json::to_vec_pretty(&original).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        let board = expected(DEFAULT_DASHBOARD_ID, "QA Empty Board Comparison");
        assert_eq!(
            rename(&store, &board, "QA Empty Board Comparison"),
            Ok(Outcome::Unchanged(board.clone()))
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let target = expected(DEFAULT_DASHBOARD_ID, "QA Renamed Default Board");
        assert_eq!(
            rename(&store, &board, &target.name),
            Ok(Outcome::Renamed(target.clone()))
        );
        let mut after: serde_json::Value =
            serde_json::from_reader(std::fs::File::open(&path).unwrap()).unwrap();
        assert_eq!(after["workflow_captures"], serde_json::json!([]));
        assert!(after.get("query_captures").is_none());
        assert_eq!(after["dashboards"][0]["name"], target.name);
        assert_ne!(
            after["dashboards"][0]["updatedAt"],
            original["dashboards"][0]["updatedAt"]
        );
        after["dashboards"][0]["name"] = original["dashboards"][0]["name"].clone();
        after["dashboards"][0]["updatedAt"] = original["dashboards"][0]["updatedAt"].clone();
        assert_eq!(after, original);
        assert_eq!(
            FileDashboardStore::open(&path)
                .unwrap()
                .native_board()
                .unwrap(),
            Some(target)
        );
    }

    #[test]
    fn optional_encoding_is_the_only_comparison_exception_and_second_read_is_exact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let store = FileDashboardStore::open(&path).unwrap();
        let board = store.create_first_board("Original").unwrap();
        let (held, raw, metadata) = store.rename_disk_snapshot(true).unwrap();
        let mut candidate: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        candidate["dashboards"][0]["name"] = "Replacement".into();
        let mut representation_only: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        representation_only["query_captures"] = serde_json::json!([]);
        let rep = serde_json::to_vec(&representation_only).unwrap();
        std::fs::write(&path, &rep).unwrap();
        assert_eq!(
            store.publish_renamed_document(&held, &raw, &metadata, &candidate),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), rep);
        assert_eq!(
            rename(&store, &board, &board.name),
            Ok(Outcome::Unchanged(board.clone()))
        );

        let mut nested = representation_only;
        nested["dashboards"][0]["futureFlag"] = serde_json::json!({"keep": true});
        let unknown = serde_json::to_vec(&nested).unwrap();
        std::fs::write(&path, &unknown).unwrap();
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            rename(&reopened, &board, "Replacement"),
            Err(Error::CatalogChanged)
        );
        assert_eq!(
            rename(&reopened, &board, &board.name),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), unknown);
    }

    #[test]
    fn singleton_same_name_rechecks_disk_but_never_writes_and_bad_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let store = FileDashboardStore::open(&path).unwrap();
        assert!(!store.supports_native_board_rename());
        let board = store.create_first_board("Original").unwrap();
        assert!(store.supports_native_board_rename());
        let prior = std::fs::read(&path).unwrap();
        assert_eq!(
            rename(&store, &board, "  Original  "),
            Ok(Outcome::Unchanged(board.clone()))
        );
        for invalid in [
            "  ".to_owned(),
            "name\n".to_owned(),
            "é".repeat(MAX_NAME_BYTES),
        ] {
            assert_eq!(rename(&store, &board, &invalid), Err(Error::InvalidName));
        }
        assert_eq!(
            rename(&store, &expected("missing", "Original"), "Replacement"),
            Err(Error::CatalogChanged)
        );
        assert_eq!(
            rename(&store, &expected(&board.id, "Old"), "Replacement"),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), prior);
        assert_eq!(store.native_board().unwrap(), Some(board.clone()));

        let mut drift: serde_json::Value = serde_json::from_slice(&prior).unwrap();
        drift["dashboards"][0]["enabled"] = serde_json::json!(false);
        let drift = serde_json::to_vec(&drift).unwrap();
        std::fs::write(&path, &drift).unwrap();
        assert_eq!(
            rename(&store, &board, "Original"),
            Err(Error::CatalogChanged)
        );
        assert_eq!(
            rename(&store, &board, "Replacement"),
            Err(Error::CatalogChanged)
        );
        assert_eq!(std::fs::read(&path).unwrap(), drift);

        let mut unknown: serde_json::Value = serde_json::from_slice(&prior).unwrap();
        unknown["futureAuthority"] = serde_json::json!(["keep"]);
        let unknown = serde_json::to_vec(&unknown).unwrap();
        std::fs::write(&path, &unknown).unwrap();
        let other = FileDashboardStore::open(&path).unwrap();
        assert!(!other.supports_native_board_rename());
        assert_eq!(
            rename(&other, &board, "Replacement"),
            Err(Error::InvalidCatalog)
        );
        assert_eq!(std::fs::read(&path).unwrap(), unknown);

        let mut duplicate: serde_json::Value = serde_json::from_slice(&prior).unwrap();
        let rows = duplicate["dashboards"].as_array_mut().unwrap();
        rows.push(rows[0].clone());
        let duplicate = serde_json::to_vec(&duplicate).unwrap();
        std::fs::write(&path, &duplicate).unwrap();
        let other = FileDashboardStore::open(&path).unwrap();
        assert!(!other.supports_native_board_rename());
        assert_eq!(
            rename(&other, &board, "Replacement"),
            Err(Error::InvalidCatalog)
        );
        assert_eq!(std::fs::read(&path).unwrap(), duplicate);
    }
}

#[cfg(test)]
mod native_dashboard_catalog_tests {
    use super::*;

    #[test]
    fn reads_two_boards_with_duplicate_names_and_resolves_only_exact_ids() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let document = DashboardDocument {
            dashboards: vec![
                dashboard_rules::dashboard_to_record(&empty_dashboard("default", "Shared name")),
                dashboard_rules::dashboard_to_record(&empty_dashboard("ops", "Shared name")),
            ],
            widgets: Vec::new(),
            workflow_captures: Vec::new(),
            query_captures: Vec::new(),
            pending_query_reports: Vec::new(),
        };
        let bytes = serde_json::to_vec(&document).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        let rows = store.list_native_dashboard_boards().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "default");
        assert_eq!(rows[1].id, "ops");
        assert_eq!(rows[0].name, rows[1].name);
        assert_eq!(
            store
                .resolve_native_dashboard_board("ops")
                .unwrap()
                .as_ref(),
            Some(&rows[1])
        );
        assert_eq!(
            store
                .resolve_native_dashboard_board("default")
                .unwrap()
                .as_ref(),
            Some(&rows[0])
        );
        for missing in ["not-found", "Shared name", "OPS", " ops ", ""] {
            assert_eq!(store.resolve_native_dashboard_board(missing).unwrap(), None);
        }
        // This projection doesn't change the singleton compatibility path.
        assert_eq!(store.native_board(), Err(UNSUPPORTED_BOARDS.into()));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(entries_without_writer_lock(root.path()), 1);
    }

    #[test]
    fn empty_and_invalid_catalogs_do_not_create_or_replace_any_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let store = FileDashboardStore::open(&path).unwrap();
        assert!(store.list_native_dashboard_boards().unwrap().is_empty());
        assert_eq!(
            store.resolve_native_dashboard_board("default").unwrap(),
            None
        );
        assert!(!path.exists());

        let document = DashboardDocument {
            dashboards: vec![
                dashboard_rules::dashboard_to_record(&empty_dashboard("duplicate", "First")),
                dashboard_rules::dashboard_to_record(&empty_dashboard("duplicate", "Second")),
            ],
            widgets: Vec::new(),
            workflow_captures: Vec::new(),
            query_captures: Vec::new(),
            pending_query_reports: Vec::new(),
        };
        let data = serde_json::to_vec(&document).unwrap();
        let unknown = br#"{"dashboards":[],"widgets":[],"unknown":["retain"]}"#;
        for invalid in [data.as_slice(), unknown.as_slice()] {
            std::fs::write(&path, invalid).unwrap();
            let store = FileDashboardStore::open(&path).unwrap();
            assert_eq!(
                store.list_native_dashboard_boards(),
                Err(NativeDashboardCatalogError::InvalidCatalog),
            );
            assert_eq!(
                store.resolve_native_dashboard_board("duplicate"),
                Err(NativeDashboardCatalogError::InvalidCatalog),
            );
            assert_eq!(std::fs::read(&path).unwrap(), invalid);
        }
    }
}

#[cfg(test)]
mod native_dashboard_binding_tests {
    use super::*;
    use NativeWorkflowDashboardBindError as Error;

    fn record(id: &str, visibility: WorkflowVisibility) -> WorkflowDefinitionRecord {
        WorkflowDefinitionRecord {
            id: id.into(),
            name: "Existing Workflow".into(),
            description: String::new(),
            visibility,
            definition_yaml: "exact retained definition".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    fn two_boards() -> DashboardDocument {
        DashboardDocument {
            dashboards: vec![
                dashboard_rules::dashboard_to_record(&empty_dashboard("default", "Same")),
                dashboard_rules::dashboard_to_record(&empty_dashboard("ops", "Same")),
            ],
            widgets: Vec::new(),
            workflow_captures: Vec::new(),
            query_captures: Vec::new(),
            pending_query_reports: Vec::new(),
        }
    }

    fn existing(id: &str) -> NativeWorkflowDashboardTarget {
        NativeWorkflowDashboardTarget::Existing { id: id.into() }
    }

    #[test]
    fn workflow_run_scope_reads_current_incarnation_and_never_adopts_replacement() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let workflows = root.path().join("workflows.json");
        let visible = record("saved-id", WorkflowVisibility::User);
        std::fs::write(&workflows, serde_json::to_vec(&[visible]).unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec(&two_boards()).unwrap()).unwrap();
        let registry = FileWorkflowStore::open(&workflows).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        let a = store
            .bind_visible_workflow(&registry, existing("ops"), "saved-id", None)
            .unwrap();
        let b = store
            .bind_visible_workflow(&registry, existing("ops"), "saved-id", None)
            .unwrap();
        let original = store
            .workflow_table_lifetime("ops", &a.widget_id, "saved-id")
            .unwrap();
        assert_ne!(
            store.workflow_table_lifetime("ops", &b.widget_id, "saved-id"),
            Some(original.clone())
        );
        assert!(store
            .workflow_table_lifetime("default", &a.widget_id, "saved-id")
            .is_none());
        assert!(store
            .workflow_table_lifetime("ops", &a.widget_id, "other")
            .is_none());
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            reopened.workflow_table_lifetime("ops", &a.widget_id, "saved-id"),
            Some(original.clone())
        );
        let mut document: DashboardDocument =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let row = document
            .widgets
            .iter_mut()
            .find(|w| w.id == a.widget_id)
            .unwrap();
        row.created_at = "2020-01-01T00:00:00Z".into();
        let changed = serde_json::to_vec(&document).unwrap();
        std::fs::write(&path, &changed).unwrap();
        assert!(reopened
            .workflow_table_lifetime("ops", &a.widget_id, "saved-id")
            .is_none());
        let replaced = FileDashboardStore::open(&path).unwrap();
        assert_ne!(
            replaced.workflow_table_lifetime("ops", &a.widget_id, "saved-id"),
            Some(original)
        );
        assert!(replaced
            .workflow_table_lifetime("ops", &a.widget_id, "saved-id")
            .is_some());
        assert_eq!(std::fs::read(&path).unwrap(), changed);
    }

    #[test]
    fn binds_the_exact_existing_board_and_creates_a_distinct_new_board() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let workflows = root.path().join("workflows.json");
        let visible = record("saved-id", WorkflowVisibility::User);
        let workflow_bytes = serde_json::to_vec(&[visible]).unwrap();
        std::fs::write(&workflows, &workflow_bytes).unwrap();
        std::fs::write(&path, serde_json::to_vec(&two_boards()).unwrap()).unwrap();
        let registry = FileWorkflowStore::open(&workflows).unwrap();
        let dashboards = FileDashboardStore::open(&path).unwrap();

        let a = dashboards
            .bind_visible_workflow(&registry, existing("ops"), "saved-id", Some("run-a"))
            .unwrap();
        let b = dashboards
            .bind_visible_workflow(
                &registry,
                NativeWorkflowDashboardTarget::New {
                    name: " Same ".into(),
                },
                "saved-id",
                Some("run-b"),
            )
            .unwrap();
        assert_eq!(a.board.id, "ops");
        assert_ne!(b.board.id, "default");
        assert_ne!(b.board.id, "ops");
        assert_eq!(b.board.name, "Same");
        assert_ne!(a.widget_id, b.widget_id);

        let reopened = FileDashboardStore::open(&path).unwrap();
        let scope = host_scope();
        assert!(dashboard_rules::get_dashboard(&scope, &reopened, "default")
            .unwrap()
            .widgets
            .is_empty());
        assert_eq!(reopened.list_native_dashboard_boards().unwrap().len(), 3);
        assert!(reopened
            .read_native_dashboard(&registry, "not-found")
            .unwrap()
            .is_none());
        assert!(reopened
            .read_native_dashboard(&registry, "default")
            .unwrap()
            .unwrap()
            .widgets
            .is_empty());
        for (binding, run_id) in [(a, "run-a"), (b, "run-b")] {
            let readback = reopened
                .read_native_dashboard(&registry, &binding.board.id)
                .unwrap()
                .unwrap();
            assert_eq!(readback.board, binding.board);
            assert_eq!(readback.widgets.len(), 1);
            assert_eq!(readback.widgets[0].id, binding.widget_id);
            assert_eq!(
                readback.widgets[0].source,
                NativeDashboardWidgetSource::SavedWorkflowTable
            );
            assert_eq!(readback.widgets[0].workflow_id, "saved-id");
            assert_eq!(readback.widgets[0].captured_run_id.as_deref(), Some(run_id));
            assert!(reopened
                .has_exact_capture(&binding.board.id, &binding.widget_id, "saved-id", run_id)
                .unwrap());
            assert!(!reopened
                .has_exact_capture("default", &binding.widget_id, "saved-id", run_id)
                .unwrap());
            assert!(!reopened
                .has_exact_capture(&binding.board.id, &binding.widget_id, "different", run_id)
                .unwrap());
            assert!(!reopened
                .has_exact_capture(
                    &binding.board.id,
                    &binding.widget_id,
                    "saved-id",
                    "other-run"
                )
                .unwrap());
            let board =
                dashboard_rules::get_dashboard(&scope, &reopened, &binding.board.id).unwrap();
            assert_eq!(board.widgets.len(), 1);
            let widget = &board.widgets[0];
            assert_eq!(widget.id, binding.widget_id);
            assert_eq!(widget.workflow_id, "saved-id");
            assert_eq!(widget.title, "Existing Workflow");
            assert_eq!(widget.view_mode, ViewMode::Table);
            assert_eq!(
                widget.refresh.mode,
                datazen::dashboard::domain::types::RefreshMode::Manual
            );
        }
        assert_eq!(std::fs::read(&workflows).unwrap(), workflow_bytes);
        assert!(!root.path().join("workflow-history.json").exists());
        assert_eq!(entries_without_writer_lock(root.path()), 2);
    }

    #[test]
    fn refuses_wrong_targets_hidden_workflows_and_stale_files_without_writes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let workflows = root.path().join("workflows.json");
        let records = [
            record("saved-id", WorkflowVisibility::User),
            record("hidden-id", WorkflowVisibility::DashboardHidden),
        ];
        let workflow_bytes = serde_json::to_vec(&records).unwrap();
        let dashboard_bytes = serde_json::to_vec(&two_boards()).unwrap();
        std::fs::write(&workflows, &workflow_bytes).unwrap();
        std::fs::write(&path, &dashboard_bytes).unwrap();
        let registry = FileWorkflowStore::open(&workflows).unwrap();
        let dashboards = FileDashboardStore::open(&path).unwrap();
        for (target, id, error) in [
            (existing("Same"), "saved-id", Error::BoardNotFound),
            (existing("OPS"), "saved-id", Error::BoardNotFound),
            (existing("ops"), "missing", Error::WorkflowNotFound),
            (existing("ops"), "hidden-id", Error::WorkflowNotVisible),
            (
                NativeWorkflowDashboardTarget::New { name: " ".into() },
                "saved-id",
                Error::InvalidBoardName,
            ),
        ] {
            assert_eq!(
                dashboards.bind_visible_workflow(&registry, target, id, None),
                Err(error)
            );
            assert_eq!(std::fs::read(&path).unwrap(), dashboard_bytes);
        }

        let mut diverged = two_boards();
        diverged.dashboards[1].name = "Changed by another process".into();
        let external = serde_json::to_vec(&diverged).unwrap();
        std::fs::write(&path, &external).unwrap();
        assert_eq!(
            dashboards.bind_visible_workflow(
                &registry,
                NativeWorkflowDashboardTarget::New {
                    name: "Do not create".into()
                },
                "saved-id",
                None
            ),
            Err(Error::CatalogChanged),
        );
        assert_eq!(dashboards.list_native_dashboard_boards().unwrap().len(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), external);
        assert_eq!(std::fs::read(&workflows).unwrap(), workflow_bytes);
        assert_eq!(entries_without_writer_lock(root.path()), 2);
    }
}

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
