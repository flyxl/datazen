//! Projection and exact-field writes for the Visual workflow step editor.
//! Saved YAML remains authoritative; this module only edits the fields the
//! shared form exposes and carries opaque fields from the original document.

use std::collections::HashSet;

use datazen::workflow::domain::model::WorkflowStep as DomainStep;
use datazen_ui_api::native_workflow_edit::{Draft, Error, Step, StepKind, Variable};
use serde_json::Value as JsonValue;
use serde_yaml::Value;

pub(super) fn project(steps: Vec<DomainStep>) -> Result<Vec<Step>, Error> {
    steps
        .into_iter()
        .map(|step| match step {
            DomainStep::Query {
                id,
                sql,
                connection,
                database,
                ..
            } => Ok(Step {
                kind: StepKind::Query,
                id,
                sql,
                connection,
                database,
                command: None,
                input: Default::default(),
                prompt: String::new(),
            }),
            DomainStep::Command {
                id,
                command,
                connection,
                input,
                ..
            } => {
                let input: std::collections::BTreeMap<String, JsonValue> = match input {
                    JsonValue::Null => Default::default(),
                    JsonValue::Object(input) => input.into_iter().collect(),
                    _ => return Err(Error::Unsupported),
                };
                let database = input
                    .get("database")
                    .and_then(JsonValue::as_str)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned);
                Ok(Step {
                    kind: StepKind::Command,
                    id,
                    sql: String::new(),
                    connection,
                    database,
                    command: Some(command),
                    input,
                    prompt: String::new(),
                })
            }
            DomainStep::Ai { id, prompt, .. } => Ok(Step {
                kind: StepKind::Ai,
                id,
                sql: String::new(),
                connection: None,
                database: None,
                command: None,
                input: Default::default(),
                prompt,
            }),
            _ => Err(Error::Unsupported),
        })
        .collect()
}

pub(super) fn validate(steps: &[Step], variables: &[Variable]) -> Result<(), Error> {
    let target = |field: &Option<String>| {
        field
            .as_ref()
            .is_none_or(|value| super::bounded_text(value, 512) && !value.contains("{{"))
    };
    let mut prior = HashSet::new();
    for step in steps {
        if !super::valid_id(&step.id) || !prior.insert(step.id.as_str()) {
            return Err(Error::Invalid);
        }
        if !target(&step.connection) || !target(&step.database) {
            return Err(Error::Invalid);
        }
        match step.kind {
            StepKind::Query => {
                if step.sql.trim().is_empty()
                    || !super::bounded_text(&step.sql, 64 * 1024)
                    || step.command.is_some()
                    || !step.input.is_empty()
                    || !step.prompt.is_empty()
                {
                    return Err(Error::Invalid);
                }
                let mut rest = step.sql.as_str();
                while let Some((_, tail)) = rest.split_once("{{") {
                    let (expr, next) = tail.split_once("}}").ok_or(Error::Dependency)?;
                    if let Some((id, path)) =
                        expr.strip_prefix("steps.").and_then(|s| s.split_once('.'))
                    {
                        if !prior.contains(id)
                            || id == step.id
                            || path.is_empty()
                            || expr.contains("{{")
                        {
                            return Err(Error::Dependency);
                        }
                    } else if !variables.iter().any(|variable| variable.name == expr) {
                        return Err(Error::Unsupported);
                    }
                    rest = next;
                }
            }
            StepKind::Command => {
                let command = step.command.as_deref().ok_or(Error::Invalid)?;
                if command.trim().is_empty()
                    || !super::bounded_text(command, 512)
                    || !step.sql.is_empty()
                    || !step.prompt.is_empty()
                    || !serde_json::to_vec(&step.input)
                        .is_ok_and(|encoded| encoded.len() <= 64 * 1024)
                {
                    return Err(Error::Invalid);
                }
            }
            StepKind::Ai => {
                if !super::bounded_text(&step.prompt, 64 * 1024)
                    || !step.sql.is_empty()
                    || step.command.is_some()
                    || !step.input.is_empty()
                    || step.connection.is_some()
                    || step.database.is_some()
                {
                    return Err(Error::Invalid);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn overlay(
    original: &Value,
    old: &Draft,
    draft: &Draft,
    from_yaml: bool,
) -> Result<Value, Error> {
    let old_nodes = original
        .get("steps")
        .and_then(Value::as_sequence)
        .ok_or(Error::Invalid)?;
    if old_nodes.len() != old.steps.len() {
        return Err(Error::Invalid);
    }
    let identity_changed = old
        .steps
        .iter()
        .map(|step| &step.id)
        .ne(draft.steps.iter().map(|step| &step.id));
    if identity_changed
        && (super::has_opaque_reference(original, &["steps"])
            || old_nodes
                .iter()
                .any(|node| super::has_opaque_reference(node, &["sql"])))
    {
        return Err(Error::Unsupported);
    }
    let added = draft
        .steps
        .iter()
        .any(|after| !old.steps.iter().any(|before| before.id == after.id));
    let removed_metadata = old.steps.iter().zip(old_nodes).any(|(before, node)| {
        !draft.steps.iter().any(|after| after.id == before.id)
            && node.as_mapping().is_none_or(|fields| {
                fields.iter().any(|(key, value)| {
                    !value.is_null()
                        && !key.as_str().is_some_and(|key| {
                            ["id", "type", "sql", "connection", "database"].contains(&key)
                        })
                })
            })
    });
    if removed_metadata && (from_yaml || added) {
        return Err(Error::Unsupported);
    }

    let mut rows = Vec::with_capacity(draft.steps.len());
    for step in &draft.steps {
        let Some(index) = old.steps.iter().position(|before| before.id == step.id) else {
            rows.push(to_yaml(step)?);
            continue;
        };
        let before = &old.steps[index];
        let original_row = &old_nodes[index];
        if before.kind != step.kind {
            if !safe_type_change(original_row) {
                return Err(Error::Unsupported);
            }
            if referenced_elsewhere(original, original_row, &step.id) {
                return Err(Error::Dependency);
            }
            let mut row = to_yaml(step)?;
            for field in ["timeout_secs", "on_error"] {
                if let Some(value) = original_row.get(field) {
                    super::set(&mut row, field, value.clone())?;
                }
            }
            rows.push(row);
            continue;
        }

        let mut row = original_row.clone();
        if before.sql != step.sql {
            set_optional(&mut row, "sql", nonempty(&step.sql))?;
        }
        if before.command != step.command {
            set_optional(&mut row, "command", step.command.as_deref())?;
        }
        if step.kind == StepKind::Command
            && (before.input != normalized_input(step) || before.database != step.database)
        {
            set_optional_value(
                &mut row,
                "input",
                (!normalized_input(step).is_empty())
                    .then(|| serde_yaml::to_value(normalized_input(step)).ok())
                    .flatten(),
            )?;
        }
        if before.prompt != step.prompt {
            super::set(&mut row, "prompt", super::string(&step.prompt))?;
        }
        super::optional(
            &mut row,
            "connection",
            before.connection.as_deref(),
            step.connection.as_deref(),
        )?;
        if step.kind == StepKind::Query {
            super::optional(
                &mut row,
                "database",
                before.database.as_deref(),
                step.database.as_deref(),
            )?;
        }
        rows.push(row);
    }
    Ok(Value::Sequence(rows))
}

pub(super) fn serialize_create(steps: &[Step]) -> Result<Value, Error> {
    steps
        .iter()
        .map(to_yaml)
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Sequence)
}

pub(super) fn validate_yaml_step(row: &Value) -> Result<(), Error> {
    let kind = row
        .get("type")
        .and_then(Value::as_str)
        .ok_or(Error::Invalid)?;
    let fields = match kind {
        "query" => &[
            "type",
            "id",
            "sql",
            "connection",
            "database",
            "timeout_secs",
            "on_error",
        ][..],
        "command" => &[
            "type",
            "id",
            "command",
            "input",
            "connection",
            "timeout_secs",
            "on_error",
        ][..],
        "ai" => &["type", "id", "prompt", "timeout_secs", "on_error"][..],
        _ => return Err(Error::Unsupported),
    };
    super::require_fields(row, fields)?;
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .ok_or(Error::Invalid)?;
    if !super::valid_id(id) {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn to_yaml(step: &Step) -> Result<Value, Error> {
    let kind = match step.kind {
        StepKind::Query => "query",
        StepKind::Command => "command",
        StepKind::Ai => "ai",
    };
    let mut row = Value::Mapping(serde_yaml::Mapping::new());
    super::set(&mut row, "id", super::string(&step.id))?;
    super::set(&mut row, "type", super::string(kind))?;
    match step.kind {
        StepKind::Query => {
            super::set(&mut row, "sql", super::string(&step.sql))?;
            super::optional(&mut row, "connection", None, step.connection.as_deref())?;
            super::optional(&mut row, "database", None, step.database.as_deref())?;
        }
        StepKind::Command => {
            let command = step.command.as_deref().ok_or(Error::Invalid)?;
            super::set(&mut row, "command", super::string(command))?;
            let input = normalized_input(step);
            if !input.is_empty() {
                let value = serde_yaml::to_value(input).map_err(|_| Error::Invalid)?;
                super::set(&mut row, "input", value)?;
            }
            super::optional(&mut row, "connection", None, step.connection.as_deref())?;
        }
        StepKind::Ai => {
            super::set(&mut row, "prompt", super::string(&step.prompt))?;
        }
    }
    Ok(row)
}

fn set_optional(row: &mut Value, key: &str, value: Option<&str>) -> Result<(), Error> {
    super::set(row, key, value.map(super::string).unwrap_or(Value::Null))
}

fn nonempty(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

fn set_optional_value(row: &mut Value, key: &str, value: Option<Value>) -> Result<(), Error> {
    super::set(row, key, value.unwrap_or(Value::Null))
}

fn normalized_input(step: &Step) -> std::collections::BTreeMap<String, JsonValue> {
    let mut input = step.input.clone();
    if input.get("database").is_none_or(JsonValue::is_null) {
        if let Some(database) = step.database.as_deref().filter(|value| !value.is_empty()) {
            input.insert("database".into(), JsonValue::String(database.to_owned()));
        }
    }
    input
}

fn safe_type_change(row: &Value) -> bool {
    row.as_mapping().is_some_and(|fields| {
        fields.keys().all(|key| {
            key.as_str().is_some_and(|key| {
                [
                    "type",
                    "id",
                    "sql",
                    "connection",
                    "database",
                    "command",
                    "input",
                    "prompt",
                    "timeout_secs",
                    "on_error",
                ]
                .contains(&key)
            })
        })
    })
}

fn referenced_elsewhere(root: &Value, current: &Value, id: &str) -> bool {
    let needle = format!("steps.{id}.");
    if root.as_mapping().is_some_and(|mapping| {
        mapping.iter().any(|(key, value)| {
            !key.as_str().is_some_and(|key| key == "steps") && contains_reference(value, &needle)
        })
    }) {
        return true;
    }
    root.get("steps")
        .and_then(Value::as_sequence)
        .is_some_and(|steps| {
            steps.iter().any(|step| {
                step.get("id").and_then(Value::as_str) != current.get("id").and_then(Value::as_str)
                    && contains_reference(step, &needle)
            })
        })
}

fn contains_reference(value: &Value, needle: &str) -> bool {
    match value {
        Value::String(text) => text.contains(needle),
        Value::Sequence(rows) => rows.iter().any(|row| contains_reference(row, needle)),
        Value::Mapping(fields) => fields.iter().any(|(key, value)| {
            contains_reference(key, needle) || contains_reference(value, needle)
        }),
        Value::Tagged(tagged) => contains_reference(&tagged.value, needle),
        _ => false,
    }
}
