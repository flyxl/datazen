//! Workflow list, panel identity and conversions used by the page and the workspace state.
use std::sync::Arc;

use crate::sql_editor::SqlEditor;
use crate::views::workflow::step_result_utils::WorkflowExecutionResult;
use crate::views::workflow::workflow_form::{
    connection_allows_multi_db, SavedWorkflowRules, WorkflowConnectionOption, WorkflowDraft,
    WorkflowStepDraft, WorkflowStepKind,
};
use rune::TextEdit;

/// A workflow variable paired with a local input when a run tab opens.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowVariableItem {
    pub name: String,
    /// `'string' | 'number' | 'connection'`.
    pub var_type: String,
    pub description: Option<String>,
    pub required: bool,
    /// The contract's `default` — the value the select flow seeds the input
    /// with (React's `v.default != null ? String(v.default) : ''`).
    pub default: Option<String>,
}

/// Mirror of the contract's `WorkflowListItem` (`id`, `name`, `description`,
/// `variables`, `scheduled?`). Built by [`WorkflowListItem::from_workflow`]:
/// the host registry's lite `Workflow { name, steps }` has no id, description,
/// variables or schedule, so the projection reads them as the lite shape says
/// — the id **is** the name (the registry is name-keyed), and React's own
/// `key={w.id}` therefore keys the row `workflow-{name}`, the keys the
/// workspace-tabs tests already pin. The typed list use case replaces this
/// projection when the host formalises it.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowListItem {
    pub id: String,
    /// Authoritative saved ID; the legacy row key above is only presentational.
    pub saved_id: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub variables: Vec<WorkflowVariableItem>,
    pub scheduled: bool,
}

impl WorkflowListItem {
    pub(crate) fn from_native(flow: datazen_ui_api::WorkflowListItem) -> Self {
        Self {
            // Every native action and active-panel lookup follows the persisted ID.
            id: flow.id.clone(),
            saved_id: Some(flow.id),
            name: flow.name,
            description: (!flow.description.is_empty()).then_some(flow.description),
            variables: flow
                .variables
                .into_iter()
                .map(|variable| WorkflowVariableItem {
                    name: variable.name,
                    var_type: variable.r#type,
                    description: (!variable.description.is_empty()).then_some(variable.description),
                    required: variable.required.unwrap_or(false),
                    default: variable
                        .default
                        .filter(|value| !value.is_null())
                        .map(|value| {
                            value
                                .as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| value.to_string())
                        }),
                })
                .collect(),
            scheduled: flow.scheduled.unwrap_or(false),
        }
    }

    /// The honest projection of the host's lite workflow shape.
    pub fn from_workflow(flow: &datazen_ui_api::Workflow) -> Self {
        Self {
            id: flow.name.clone(),
            saved_id: None,
            name: flow.name.clone(),
            description: None,
            variables: Vec::new(),
            scheduled: false,
        }
    }
}

/// The run panel (React `WorkflowRunPanel`).
#[derive(Clone, Debug)]
pub struct WorkflowRunPanel {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    /// `new Date().toISOString()` at open time — the tab label's clock read.
    pub started_at: String,
    pub result: Option<Arc<WorkflowExecutionResult>>,
    pub variables: Vec<(WorkflowVariableItem, TextEdit)>,
    pub(crate) saved_id: Option<String>,
    // From this panel's successful, generation-gated saved-ID run, never
    // inferred from the newest history entry or a possibly duplicate name.
    pub(crate) history_run_id: Option<String>,
}

impl WorkflowRunPanel {
    /// An unbound panel; only the page can select a saved run target.
    pub fn new(
        id: String,
        workflow_id: String,
        workflow_name: String,
        started_at: String,
        result: Option<Arc<WorkflowExecutionResult>>,
        variables: Vec<(WorkflowVariableItem, TextEdit)>,
    ) -> Self {
        Self {
            id,
            workflow_id,
            workflow_name,
            started_at,
            result,
            variables,
            saved_id: None,
            history_run_id: None,
        }
    }
}

/// One editable document. Its contents belong to the edit tab, not the rail.
pub(crate) struct WorkflowEditorDocument {
    pub(crate) draft: WorkflowDraft,
    pub(crate) yaml: SqlEditor,
    pub(crate) mode: WorkflowEditorMode,
}

pub(crate) struct SavedWorkflowEdit {
    pub(crate) id: String,
    pub(crate) revision: String,
    /// A display-only document has no editable rules.
    pub(crate) rules: Option<SavedWorkflowRules>,
}

pub(crate) enum WorkflowEditTarget {
    Legacy(Option<String>),
    Create,
    Saved(SavedWorkflowEdit),
}

/// The write target and this tab's only live document.
pub struct WorkflowEditPanel {
    pub id: String,
    pub(crate) target: WorkflowEditTarget,
    pub(crate) document: Box<WorkflowEditorDocument>,
}

impl std::fmt::Debug for WorkflowEditPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkflowEditPanel")
            .field("mode", &self.document.mode)
            .finish_non_exhaustive()
    }
}

impl WorkflowEditPanel {
    pub(crate) fn editing_id(&self) -> Option<&str> {
        match &self.target {
            WorkflowEditTarget::Legacy(id) => id.as_deref(),
            WorkflowEditTarget::Saved(origin) => Some(&origin.id),
            WorkflowEditTarget::Create => None,
        }
    }

    pub(crate) fn saved(&self) -> Option<&SavedWorkflowEdit> {
        match &self.target {
            WorkflowEditTarget::Saved(origin) => Some(origin),
            _ => None,
        }
    }

    pub(crate) fn is_native_create(&self) -> bool {
        matches!(self.target, WorkflowEditTarget::Create)
    }
}

/// The history detail panel (React `HistoryDetailPanel`).
#[derive(Clone, Debug)]
pub struct WorkflowHistoryPanel {
    pub id: String,
    pub history_id: String,
    pub workflow_name: String,
    pub created_at: String,
    pub result: Arc<WorkflowExecutionResult>,
}

/// One open panel (React `WorkflowPanel`'s tagged union).
#[derive(Debug)]
pub enum WorkflowPanel {
    Run(WorkflowRunPanel),
    Edit(WorkflowEditPanel),
    History(WorkflowHistoryPanel),
    AiCreate { id: String },
}

impl WorkflowPanel {
    /// The panel's tab id (React's `panel.id`, `wf-{n}` / `edit-{n}` /
    /// `hist-{n}` / `ai-{n}`).
    pub fn id(&self) -> &str {
        match self {
            Self::Run(panel) => &panel.id,
            Self::Edit(panel) => &panel.id,
            Self::History(panel) => &panel.id,
            Self::AiCreate { id } => id,
        }
    }

    pub fn execution_result(&self) -> Option<&WorkflowExecutionResult> {
        self.execution_report().map(Arc::as_ref)
    }

    pub(crate) fn execution_report(&self) -> Option<&Arc<WorkflowExecutionResult>> {
        match self {
            Self::Run(run) => run.result.as_ref(),
            Self::History(history) => Some(&history.result),
            Self::Edit(_) | Self::AiCreate { .. } => None,
        }
    }
}

/// React's `sideTab: 'workflows' | 'history'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowSideTab {
    Workflows,
    History,
}

/// React's `editorMode: 'visual' | 'yaml'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowEditorMode {
    Visual,
    Yaml,
}

/// The workflow view and the Settings port use the same checked preference.
pub use datazen_ui_api::types::WorkflowStepResultOrder as WorkflowStepOrder;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistorySurface {
    Standalone,
    AiCompact { connection: String },
}

/// The confirm dialog's ask kinds — the two `useConfirmDialog` asks the page
/// makes (delete a workflow, clear the history).
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowConfirmKind {
    DeleteWorkflow(String),
    DeleteSavedWorkflow {
        row_key: String,
        saved_id: String,
    },
    DeleteCompactWorkflow {
        connection: String,
        saved_id: String,
        name: String,
    },
    ClearHistory(HistorySurface),
}

/// The pending ask — React's options object at ask time (title, message, the
/// warning kind), resolved by `answer_workflow_confirm`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowConfirmRequest {
    pub kind: WorkflowConfirmKind,
    pub title: String,
    pub message: String,
}

/// A secondary press ties the menu to the exact saved ID furnished by
/// the host, never to an ambiguous display name.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowContextMenuRequest {
    pub workflow_id: String,
    pub saved_id: Option<String>,
    pub point: (f32, f32),
    /// Unique to this opening, including reopening the same saved row.
    pub(crate) lease: std::rc::Rc<()>,
}

#[derive(Clone, Copy)]
pub(crate) enum WorkflowRowMenuAction {
    Open,
    Delete,
    CopyName,
}

// ── pure helpers (React's module scope) ─────────────────────────────────────

/// React's `firstShownIndex`: the step the result tab opens on — the last for
/// `desc`, the first for `asc`.
pub fn first_shown_index(count: usize, order: WorkflowStepOrder) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match order {
        WorkflowStepOrder::Desc => Some(count - 1),
        WorkflowStepOrder::Asc => Some(0),
    }
}

/// React's `stepNeedsDatabase` — true when any query/command step's effective
/// database (its own, or the inherited workflow default) is still missing for
/// a multi-db connection. Drives the shared Save button's disabled rule.
pub fn step_needs_database(
    draft: &WorkflowDraft,
    connections: &[WorkflowConnectionOption],
) -> bool {
    draft.steps.iter().any(|step| {
        if !matches!(
            step.kind,
            WorkflowStepKind::Query | WorkflowStepKind::Command
        ) {
            return false;
        }
        let connection = step
            .connection
            .as_ref()
            .or(draft.connection.as_ref())
            .and_then(|id| connections.iter().find(|candidate| candidate.id == *id));
        connection_allows_multi_db(connection)
            && step.database.is_none()
            && draft.database.is_none()
    })
}

/// The lightweight workflow port carries one SQL string per step.
pub fn workflow_definition_to_draft(flow: &datazen_ui_api::Workflow) -> WorkflowDraft {
    let mut draft = WorkflowDraft::empty();
    draft.id = TextEdit::new(flow.name.clone());
    draft.name = TextEdit::new(flow.name.clone());
    draft.steps = flow
        .steps
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let mut step = WorkflowStepDraft::query(&format!("step{}", index + 1));
            step.sql = TextEdit::new(text.clone());
            step
        })
        .collect();
    draft
}

/// Preserve an empty step by saving its ID.
pub fn workflow_draft_to_steps(draft: &WorkflowDraft) -> Vec<String> {
    draft
        .steps
        .iter()
        .map(|step| {
            if step.sql.text.trim().is_empty() {
                step.id.text.clone()
            } else {
                step.sql.text.clone()
            }
        })
        .collect()
}

/// The lean parse of exactly the shape the lite writer (`views::workflow_yaml`)
/// serializes — `name: X` then a `steps:` list. The full
/// `parseWorkflowYaml`/`yamlObjectToDraft` pair is T646's; this reads what
/// this build can write. `None` (no name, or no steps) is the invalid shape.
pub fn parse_lite_workflow_yaml(document: &str) -> Option<(String, Vec<String>)> {
    let mut name: Option<String> = None;
    let mut steps = Vec::new();
    for line in document.lines() {
        if let Some(rest) = line.strip_prefix("name:") {
            name = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("  - ") {
            steps.push(rest.trim_end().to_owned());
        }
    }
    let name = name?;
    if name.is_empty() || steps.is_empty() {
        return None;
    }
    Some((name, steps))
}
