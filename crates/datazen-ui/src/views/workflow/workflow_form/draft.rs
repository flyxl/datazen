use crate::i18n::t;
use rune::TextEdit;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum WorkflowStepKind {
        Query => "query",
        Command => "command",
        Ai => "ai",
    }
    pub fn as_str;
}

impl WorkflowStepKind {
    pub fn label(self) -> &'static str {
        match self {
            WorkflowStepKind::Query => t("hub.queryLegacy"),
            WorkflowStepKind::Command => t("hub.command"),
            WorkflowStepKind::Ai => "AI",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowVariableDraft {
    pub name: TextEdit,
    pub var_type: String,
    pub description: TextEdit,
    pub required: bool,
}

impl WorkflowVariableDraft {
    pub fn empty() -> Self {
        Self {
            name: TextEdit::new(String::new()),
            var_type: "string".to_owned(),
            description: TextEdit::new(String::new()),
            required: false,
        }
    }
}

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

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowStepDraft {
    #[doc(hidden)]
    pub edit_lease: WorkflowEditLease,
    pub kind: WorkflowStepKind,
    pub id: TextEdit,
    pub sql: TextEdit,
    pub prompt: TextEdit,
    pub connection: Option<String>,
    pub database: Option<String>,
    pub(crate) create_database_text: TextEdit,
    pub command: Option<String>,
    pub input: Map<String, Value>,
}

impl WorkflowStepDraft {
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
    pub fn command(id: &str) -> Self {
        Self {
            kind: WorkflowStepKind::Command,
            ..Self::query(id)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowDraft {
    pub(crate) visual_mount: WorkflowEditLease,
    pub id: TextEdit,
    pub name: TextEdit,
    pub description: TextEdit,
    pub connection: Option<String>,
    pub database: Option<String>,
    pub(crate) create_database_text: TextEdit,
    pub variables: Vec<WorkflowVariableDraft>,
    pub steps: Vec<WorkflowStepDraft>,
    pub schedule_enabled: bool,
    pub schedule_interval: TextEdit,
}

impl WorkflowDraft {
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

    pub fn interval_secs(&self) -> u64 {
        self.schedule_interval
            .text
            .trim()
            .parse::<u64>()
            .unwrap_or(3600)
    }

    pub fn id_trimmed(&self) -> &str {
        self.id.text.trim()
    }

    pub fn name_trimmed(&self) -> &str {
        self.name.text.trim()
    }
}

pub fn compact_save_disabled(draft: &WorkflowDraft) -> bool {
    draft.id_trimmed().is_empty() || draft.name_trimmed().is_empty() || draft.steps.is_empty()
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowConnectionOption {
    pub id: String,
    pub name: String,
    pub database_type: String,
    pub database: Option<String>,
}

pub use datazen_ui_api::{
    DriverCommandDefinition as WorkflowCommandDefinition,
    DriverCommandMetadata as WorkflowCommandMetadata,
};


pub use crate::database_types::db_registry_meta;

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

pub fn effective_connection<'a>(draft: &'a WorkflowDraft, step: &'a WorkflowStepDraft) -> &'a str {
    step.connection
        .as_deref()
        .or(draft.connection.as_deref())
        .unwrap_or_default()
}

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
            push(effective_connection(draft, step));
        }
    }
    out
}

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

pub fn command_option_label(def: &WorkflowCommandDefinition) -> String {
    let category = def.metadata.category.as_str();
    let deprecated = if def.metadata.deprecated {
        " (deprecated)"
    } else {
        ""
    };
    format!("{} · {category}{deprecated}", def.name)
}

pub(super) struct CommandSchemaField<'a> {
    pub(super) name: &'a str,
    pub(super) schema: &'a Value,
    pub(super) required: bool,
}

fn properties(schema: &Value) -> Option<&Map<String, Value>> {
    schema.get("properties").and_then(Value::as_object)
}

pub(super) fn schema_properties(
    def: &WorkflowCommandDefinition,
) -> impl Iterator<Item = CommandSchemaField<'_>> {
    let schema = &def.input_schema;
    let required: BTreeSet<_> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    properties(schema)
        .into_iter()
        .flatten()
        .map(move |(name, schema)| CommandSchemaField {
            name,
            schema,
            required: required.contains(name.as_str()),
        })
}

pub fn default_input(def: Option<&WorkflowCommandDefinition>) -> Map<String, Value> {
    def.and_then(|def| properties(&def.input_schema))
        .into_iter()
        .flatten()
        .map(|(name, schema)| {
            let value = match schema.get("type").and_then(Value::as_str) {
                Some("boolean") => Value::Bool(false),
                Some("array") => Value::Array(Vec::new()),
                Some("object") => Value::Object(Map::new()),
                _ => Value::String(String::new()),
            };
            (name.clone(), value)
        })
        .collect()
}

pub fn workflow_definitions<'a>(
    defs: &'a [WorkflowCommandDefinition],
    chosen: Option<&'a str>,
) -> impl Iterator<Item = &'a WorkflowCommandDefinition> + Clone {
    defs.iter().filter(move |d| {
        d.metadata.workflow && (!d.metadata.deprecated || Some(d.id.as_str()) == chosen)
    })
}

pub fn seed_json_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) => serde_json::to_string_pretty(other).unwrap_or_default(),
        None => String::new(),
    }
}
