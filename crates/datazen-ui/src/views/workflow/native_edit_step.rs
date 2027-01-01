//! Bridges the shared workflow form to the exact-ID native editor contract.
//! The form is the same control tree used by the React parity path; this keeps
//! Native saves on the same Query, Command and AI draft representation.

use super::workflow_form::{WorkflowStepDraft, WorkflowStepKind};
use datazen_ui_api::native_workflow_edit::{Step, StepKind};
use rune::TextEdit;

pub(crate) fn from_saved(saved: Step) -> WorkflowStepDraft {
    WorkflowStepDraft {
        edit_lease: Default::default(),
        kind: match saved.kind {
            StepKind::Query => WorkflowStepKind::Query,
            StepKind::Command => WorkflowStepKind::Command,
            StepKind::Ai => WorkflowStepKind::Ai,
        },
        id: TextEdit::new(saved.id),
        sql: TextEdit::new(saved.sql),
        prompt: TextEdit::new(saved.prompt),
        connection: saved.connection,
        create_database_text: TextEdit::new(saved.database.as_deref().unwrap_or_default()),
        database: saved.database,
        command: saved.command,
        input: saved.input.into_iter().collect(),
    }
}

pub(crate) fn into_saved(draft: &WorkflowStepDraft) -> Step {
    match draft.kind {
        WorkflowStepKind::Query => Step {
            kind: StepKind::Query,
            id: draft.id.text.clone(),
            sql: draft.sql.text.clone(),
            connection: draft.connection.clone(),
            database: draft.database.clone(),
            command: None,
            input: Default::default(),
            prompt: String::new(),
        },
        WorkflowStepKind::Command => {
            let mut input: std::collections::BTreeMap<String, serde_json::Value> =
                draft.input.clone().into_iter().collect();
            if input.get("database").is_none_or(serde_json::Value::is_null) {
                if let Some(database) = draft.database.as_deref().filter(|value| !value.is_empty())
                {
                    input.insert(
                        "database".into(),
                        serde_json::Value::String(database.to_owned()),
                    );
                }
            }
            let database = input
                .get("database")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            Step {
                kind: StepKind::Command,
                id: draft.id.text.clone(),
                sql: String::new(),
                connection: draft.connection.clone(),
                database,
                command: draft.command.clone(),
                input,
                prompt: String::new(),
            }
        }
        WorkflowStepKind::Ai => Step {
            kind: StepKind::Ai,
            id: draft.id.text.clone(),
            sql: String::new(),
            connection: None,
            database: None,
            command: None,
            input: Default::default(),
            prompt: draft.prompt.text.clone(),
        },
    }
}
