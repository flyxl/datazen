//! Workflow drafts, connection choices and command schema conversion.
use crate::i18n::t;
use rune::TextEdit;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The step kinds the form's type select offers (React's `WorkflowStepType`
/// has seven; the form creates and edits these three — the rest round-trip
/// through the YAML editor, T202).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowStepKind {
    Query,
    Command,
    Ai,
}

impl WorkflowStepKind {
    /// React's select value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowStepKind::Query => "query",
            WorkflowStepKind::Command => "command",
            WorkflowStepKind::Ai => "ai",
        }
    }
    /// React's select label.
    pub fn label(self) -> &'static str {
        match self {
            WorkflowStepKind::Query => t("hub.queryLegacy"),
            WorkflowStepKind::Command => t("hub.command"),
            WorkflowStepKind::Ai => "AI",
        }
    }
}

/// React's variable row `{ name, varType, description, required }`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowVariableDraft {
    pub name: TextEdit,
    /// `'string' | 'number' | 'connection'`.
    pub var_type: String,
    pub description: TextEdit,
    pub required: bool,
}

impl WorkflowVariableDraft {
    /// React's add-variable row.
    pub fn empty() -> Self {
        Self {
            name: TextEdit::new(String::new()),
            var_type: "string".to_owned(),
            description: TextEdit::new(String::new()),
            required: false,
        }
    }
}

/// In-process identity for a workflow edit or step. Deliberately ignored
/// by draft value equality; dispatch uses same_opening, never PartialEq.
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct WorkflowEditLease(std::rc::Rc<()>);

impl PartialEq for WorkflowEditLease {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl WorkflowEditLease {
    pub(crate) fn same_opening(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

/// React's `WorkflowStepDraft`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowStepDraft {
    #[doc(hidden)]
    pub edit_lease: WorkflowEditLease,
    pub kind: WorkflowStepKind,
    pub id: TextEdit,
    /// The query step's SQL document — the data path the SQL engine (T243)
    /// binds its editor to.
    pub sql: TextEdit,
    /// The AI step's prompt (React's textarea).
    pub prompt: TextEdit,
    pub connection: Option<String>,
    pub database: Option<String>,
    pub(crate) create_database_text: TextEdit,
    /// The command step's chosen command id.
    pub command: Option<String>,
    /// The command step's input object (React's `Record<string, unknown>`).
    pub input: Map<String, Value>,
}

impl WorkflowStepDraft {
    /// React's `emptyDraft` seeds `{ type: 'query', id: 'step1', sql: '' }`.
    pub fn query(id: &str) -> Self {
        Self {
            edit_lease: WorkflowEditLease::default(),
            kind: WorkflowStepKind::Query,
            id: TextEdit::new(id.to_owned()),
            sql: TextEdit::new(String::new()),
            prompt: TextEdit::new(String::new()),
            connection: None,
            database: None,
            create_database_text: TextEdit::new(String::new()),
            command: None,
            input: Map::new(),
        }
    }
    /// React's add-step button pushes `{ type: 'command', id, command: '', input: {} }`.
    pub fn command(id: &str) -> Self {
        Self {
            kind: WorkflowStepKind::Command,
            ..Self::query(id)
        }
    }
}

/// React's `WorkflowDraft`. The text fields are `TextEdit`s (the immediate
/// mode editing model, the same idiom as `AppState::widget_title`); the
/// interval keeps its typed text and [`WorkflowDraft::interval_secs`]
/// applies React's `Number(value) || 3600`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowDraft {
    pub(crate) visual_mount: WorkflowEditLease,
    pub id: TextEdit,
    pub name: TextEdit,
    pub description: TextEdit,
    pub connection: Option<String>,
    /// The default database multi-db data steps inherit.
    pub database: Option<String>,
    pub(crate) create_database_text: TextEdit,
    pub variables: Vec<WorkflowVariableDraft>,
    pub steps: Vec<WorkflowStepDraft>,
    pub schedule_enabled: bool,
    /// React's `scheduleIntervalSecs ?? 3600`, held as the field's text.
    pub schedule_interval: TextEdit,
}

impl WorkflowDraft {
    /// React's `emptyDraft()`.
    pub fn empty() -> Self {
        Self {
            visual_mount: WorkflowEditLease::default(),
            id: TextEdit::new(String::new()),
            name: TextEdit::new(String::new()),
            description: TextEdit::new(String::new()),
            connection: None,
            database: None,
            create_database_text: TextEdit::new(String::new()),
            variables: Vec::new(),
            steps: vec![WorkflowStepDraft::query("step1")],
            schedule_enabled: false,
            schedule_interval: TextEdit::new("3600".to_owned()),
        }
    }

    pub(crate) fn retire_visual_mount(&mut self) {
        self.visual_mount = WorkflowEditLease::default();
    }

    /// React's `Number(e.target.value) || 3600` on the interval field.
    pub fn interval_secs(&self) -> u64 {
        self.schedule_interval
            .text
            .trim()
            .parse::<u64>()
            .unwrap_or(3600)
    }

    /// `draft.id.trim()` — the compact Save's disabled rule reads it trimmed.
    pub fn id_trimmed(&self) -> &str {
        self.id.text.trim()
    }

    /// `draft.name.trim()`.
    pub fn name_trimmed(&self) -> &str {
        self.name.text.trim()
    }
}

/// React's compact footer's `disabled` prop.
pub fn compact_save_disabled(draft: &WorkflowDraft) -> bool {
    draft.id_trimmed().is_empty() || draft.name_trimmed().is_empty() || draft.steps.is_empty()
}

// ── the form's inputs ─────────────────────────────────────────────────────

/// One row of the `connections` prop: React's
/// `{ id, name, databaseType, database? }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowConnectionOption {
    pub id: String,
    pub name: String,
    pub database_type: String,
    pub database: Option<String>,
}

/// The slice of `DriverCommandMetadata` the form reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowCommandMetadata {
    pub category: Option<String>,
    /// `'read' | 'write' | 'highRisk'` when present.
    pub risk: Option<String>,
    /// React filters `d.metadata?.workflow !== false`.
    pub workflow: bool,
    pub deprecated: bool,
}

/// The slice of `DriverCommandDefinition` the form consumes. The full
/// contract lives in `packages/backend-client` (its Rust twin lands with the
/// commands domain); the form only labels, describes and schema-edits.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowCommandDefinition {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The JSON-schema `inputSchema` object.
    pub input_schema: Value,
    pub metadata: WorkflowCommandMetadata,
}

// ── pure helpers (React's exported/derived rules) ──────────────────────────

pub use crate::database_types::db_registry_meta;

/// React's exported `connectionAllowsMultiDb`: a connection offers a
/// database picker when its driver has multi-db capability and is not locked
/// to a single real database — a configured `database` is only that lock
/// for non-domain drivers (domain-type drivers store an instance domain
/// separately and always stay multi-db).
pub fn connection_allows_multi_db(conn: Option<&WorkflowConnectionOption>) -> bool {
    let Some(conn) = conn else { return false };
    let Some((multi, domain)) = db_registry_meta(&conn.database_type) else {
        return false;
    };
    if !multi {
        return false;
    }
    conn.database.is_none() || domain
}

/// `step.connection || draft.connection || ''` — the connection a step acts
/// through (React's `effectiveConnection`).
pub fn effective_connection(draft: &WorkflowDraft, step: &WorkflowStepDraft) -> String {
    step.connection
        .clone()
        .or_else(|| draft.connection.clone())
        .unwrap_or_default()
}

/// React's `multiDbConnections` memo: the distinct multi-db connections used
/// at workflow level or by query/command steps (the ones whose database list
/// the form asks for).
pub fn multi_db_connections(
    draft: &WorkflowDraft,
    connections: &[WorkflowConnectionOption],
) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut push = |id: &str| {
        let conn = connections.iter().find(|c| c.id == id);
        if connection_allows_multi_db(conn) && seen.insert(id.to_owned()) {
            out.push(id.to_owned());
        }
    };
    if let Some(conn) = &draft.connection {
        push(conn);
    }
    for step in &draft.steps {
        if matches!(
            step.kind,
            WorkflowStepKind::Query | WorkflowStepKind::Command
        ) {
            push(&effective_connection(draft, step));
        }
    }
    out
}

/// React's auto-fill effect (the rule half): when a multi-db connection
/// offers exactly one database, that database fills the workflow default and
/// every query/command step's `database` unless the step overrides its own.
/// Returns whether anything changed. The *caller* is the host's database
/// loader resolution (the async half, T467-seam).
pub fn auto_fill_single_databases(
    draft: &mut WorkflowDraft,
    databases: &BTreeMap<String, Vec<String>>,
) -> bool {
    let mut changed = false;
    if draft.connection.is_some() && draft.database.is_none() {
        if let Some(conn) = &draft.connection {
            if let Some(dbs) = databases.get(conn) {
                if dbs.len() == 1 && draft.database.as_deref() != Some(dbs[0].as_str()) {
                    draft.database = Some(dbs[0].clone());
                    changed = true;
                }
            }
        }
    }
    for step in &mut draft.steps {
        if !matches!(
            step.kind,
            WorkflowStepKind::Query | WorkflowStepKind::Command
        ) {
            continue;
        }
        let conn = step.connection.clone().or_else(|| draft.connection.clone());
        let Some(conn) = conn else { continue };
        if let Some(dbs) = databases.get(&conn) {
            if dbs.len() == 1 && step.database.as_deref() != Some(dbs[0].as_str()) {
                step.database = Some(dbs[0].clone());
                changed = true;
            }
        }
    }
    changed
}

/// React's `commandOptionLabel`: `name` + ` · category` + ` (deprecated)`.
pub fn command_option_label(def: &WorkflowCommandDefinition) -> String {
    let category = def
        .metadata
        .category
        .as_deref()
        .map(|c| format!(" · {c}"))
        .unwrap_or_default();
    let deprecated = if def.metadata.deprecated {
        " (deprecated)"
    } else {
        ""
    };
    format!("{}{category}{deprecated}", def.name)
}

/// One property of the command's input schema (React's `schemaProperties`).
pub struct CommandSchemaField {
    pub name: String,
    pub schema: Value,
    pub required: bool,
}

/// React's `schemaProperties`: the input schema's `properties` entries with
/// their required flags. `serde_json`'s map iterates sorted; React keeps the
/// JSON's insertion order — a documented ordering seam.
pub fn schema_properties(def: Option<&WorkflowCommandDefinition>) -> Vec<CommandSchemaField> {
    let Some(def) = def else { return Vec::new() };
    let Some(schema) = def.input_schema.as_object() else {
        return Vec::new();
    };
    let properties: Vec<(String, Value)> = schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|props| props.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .collect::<BTreeSet<_>>()
        })
        .unwrap_or_default();
    properties
        .into_iter()
        .map(|(name, raw)| CommandSchemaField {
            required: required.contains(name.as_str()),
            name,
            schema: raw,
        })
        .collect()
}

/// React's `defaultInput`: `false` / `[]` / `{}` / `''` per schema type.
pub fn default_input(def: Option<&WorkflowCommandDefinition>) -> Map<String, Value> {
    let mut input = Map::new();
    for field in schema_properties(def) {
        let value = match field.schema.get("type").and_then(Value::as_str) {
            Some("boolean") => Value::Bool(false),
            Some("array") => Value::Array(Vec::new()),
            Some("object") => Value::Object(Map::new()),
            _ => Value::String(String::new()),
        };
        input.insert(field.name, value);
    }
    input
}

/// React's `getDefinitions` filter: workflow-capable, and a deprecated
/// command stays only while it is the chosen one.
pub fn workflow_definitions<'a>(
    defs: &'a [WorkflowCommandDefinition],
    chosen: Option<&str>,
) -> Vec<&'a WorkflowCommandDefinition> {
    defs.iter()
        .filter(|d| {
            d.metadata.workflow && (!d.metadata.deprecated || Some(d.id.as_str()) == chosen)
        })
        .collect()
}

/// The command-input value a JSON text area seeds from: a string passes
/// through, anything else pretty-prints at two spaces (React's
/// `JSON.stringify(value, null, 2)`).
pub fn seed_json_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) => serde_json::to_string_pretty(other).unwrap_or_default(),
        None => String::new(),
    }
}
