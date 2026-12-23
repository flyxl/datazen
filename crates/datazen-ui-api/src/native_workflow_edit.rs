//! Exact-ID native workflow editor. Legacy/name-keyed Save is not an authority
//! for an already selected native record.
use std::collections::BTreeMap;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Query,
    Command,
    Ai,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub kind: StepKind,
    pub id: String,
    pub sql: String,
    pub connection: Option<String>,
    pub database: Option<String>,
    pub command: Option<String>,
    pub input: BTreeMap<String, Value>,
    pub prompt: String,
}

impl Step {
    pub fn query(id: impl Into<String>, sql: impl Into<String>) -> Self {
        Self {
            kind: StepKind::Query,
            id: id.into(),
            sql: sql.into(),
            connection: None,
            database: None,
            command: None,
            input: BTreeMap::new(),
            prompt: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub kind: String,
    pub description: String,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub name: String,
    pub description: String,
    pub connection: Option<String>,
    pub database: Option<String>,
    pub steps: Vec<Step>,
    pub variables: Vec<Variable>,
    pub schedule_enabled: bool,
    pub schedule_interval_secs: Option<u64>,
}

#[derive(Clone)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub revision: String,
    /// Absent when only the selected saved definition can safely be shown.
    pub draft: Option<Draft>,
    /// Existing exact-ID static declarations: edit descriptions/required flags only.
    pub editable_variable_metadata: bool,
    /// Stable variable positions eligible for an isolated rename at this revision.
    pub renamable_variable_rows: Vec<usize>,
    /// Original unused rows without a default eligible for Visual staged removal.
    pub removable_variable_rows: Vec<usize>,
    /// An isolated append is permitted in Visual Save for this saved revision.
    pub can_append_variable: bool,
    pub yaml: String,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output
            .debug_struct("SavedWorkflowEdit")
            .finish_non_exhaustive()
    }
}

pub enum Input {
    Visual(Draft),
    Yaml(String),
}

/// A new user-visible v1 Query workflow; no existing record is the target.
pub enum CreateInput {
    Visual { id: String, draft: Draft },
    Yaml(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Missing,
    Changed,
    Invalid,
    Dependency,
    Unavailable,
    DuplicateId,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unsupported => {
                "This saved workflow cannot be edited without losing unsupported fields."
            }
            Self::Missing => "The selected saved workflow is no longer available.",
            Self::Changed => "The saved workflow changed. Reopen it before saving.",
            Self::Invalid => "Check the workflow ID, distinct step IDs, and query fields.",
            Self::Dependency => "Keep each referenced step before the query that uses it.",
            Self::DuplicateId => "A workflow already uses this ID.",
            Self::Unavailable => "The saved workflow editor is unavailable.",
        }
    }
}
