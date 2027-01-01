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
