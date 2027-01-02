//! Project existing YAML and apply edits without replacing unrepresented fields.

use super::document_schema::{
    has_opaque_reference, optional, require_fields, set, string, valid_create_variable_name,
    validate_create_variables, validate_variable_bindings, CREATE_FIELDS,
};
use super::{bounded_text, step_edit, valid_id, yaml, Error, Input, Value, WorkflowDefinitionRecord,
    WorkflowVisibility, MAX_STEPS, YAML_MAX};
use datazen::workflow::domain::repository::decode_definition;
use datazen_ui_api::native_workflow_edit::{Draft, Variable};
use std::collections::HashSet;

pub(super) fn projection(source: &str, id: &str) -> Result<Draft, Error> {
    if source.len() > YAML_MAX {
        return Err(Error::Unsupported);
    }
    let d = decode_definition(source).map_err(|_| Error::Invalid)?;
    if d.id != id
        || d.visibility != WorkflowVisibility::User
        || !valid_id(&d.id)
        || d.version.as_deref().is_some_and(|v| v != "1")
        || !d.blocks.is_empty()
        || d.variables.len() > MAX_STEPS
        || d.steps.len() > MAX_STEPS
        || d.steps.is_empty()
    {
        return Err(Error::Unsupported);
    }
    let steps = step_edit::project(d.steps)?;
    Ok(Draft {
        name: d.name,
        description: d.description,
        connection: d.connection,
        database: d.database,
        steps,
        variables: d
            .variables
            .into_iter()
            .map(|v| Variable {
                name: v.name,
                kind: v.var_type,
                description: v.description,
                required: v.required.unwrap_or(false),
            })
            .collect(),
        schedule_enabled: d.schedule.as_ref().is_some_and(|s| s.enabled),
        schedule_interval_secs: d.schedule.and_then(|s| s.interval_secs),
    })
}

// Resolve explicit references in order. Name fragments in comments may be
// conservatively treated as references, never rewritten. A definition with a
// non-step template cannot be verified by this first Query-only editor.
pub(super) fn validate(draft: &Draft) -> Result<(), Error> {
    fn target(field: &Option<String>) -> bool {
        field
            .as_ref()
            .is_none_or(|t| bounded_text(t, 512) && !t.contains("{{"))
    }
    if draft.name.trim().is_empty()
        || !bounded_text(&draft.name, 256)
        || !bounded_text(&draft.description, 4096)
        || !target(&draft.connection)
        || !target(&draft.database)
        || draft.steps.is_empty()
        || draft.steps.len() > MAX_STEPS
    {
        return Err(Error::Invalid);
    }
    step_edit::validate(&draft.steps, &draft.variables)?;
    Ok(())
}

pub(super) fn can_edit_variable_metadata(draft: &Draft) -> bool {
    !draft.schedule_enabled
        && !draft.variables.is_empty()
        && validate_create_variables(draft).is_ok()
}

// A name is also a template binding, not just display metadata. Only offer
// rename for the small, fully understood v1 document. Future execution fields
// may refer to a variable without using SQL template syntax.
fn known_binding_document(source: &Value, draft: &Draft) -> bool {
    if source.get("version").and_then(Value::as_str) != Some("1")
        || require_fields(source, CREATE_FIELDS).is_err()
        || validate(draft).is_err()
        || !source
            .get("steps")
            .and_then(Value::as_sequence)
            .is_some_and(|rows| {
                rows.iter()
                    .all(|row| step_edit::validate_yaml_step(row).is_ok())
            })
        || !source.get("variables").is_none_or(|value| {
            value.as_sequence().is_some_and(|rows| {
                rows.len() == draft.variables.len()
                    && rows.iter().zip(&draft.variables).all(|(r, v)| {
                        require_fields(r, &["name", "type", "description", "required", "default"])
                            .is_ok()
                            && r.get("default").is_none_or(|x| match v.kind.as_str() {
                                "string" => x.as_str().is_some_and(|s| !s.contains("{{")),
                                "number" => x.is_number(),
                                _ => false,
                            })
                    })
            })
        })
    {
        return false;
    }
    true
}

pub(super) fn can_append_variable(source: &Value, draft: &Draft) -> bool {
    draft.variables.len() < MAX_STEPS
        && known_binding_document(source, draft)
        && validate_variable_bindings(draft, |_| {}).is_ok()
}

pub(super) fn unused_rename_slots(source: &Value, draft: &Draft) -> Vec<usize> {
    if !known_binding_document(source, draft) {
        return vec![];
    }
    let mut used = HashSet::new();
    if validate_variable_bindings(draft, |expr| {
        if !expr.starts_with("steps.") {
            used.insert(expr.to_owned());
        }
    })
    .is_err()
    {
        return vec![];
    }
    draft
        .variables
        .iter()
        .enumerate()
        .filter_map(|(i, v)| (!used.contains(&v.name)).then_some(i))
        .collect()
}

pub(super) fn removable_variable_rows(source: &Value, draft: &Draft) -> Vec<usize> {
    let Some(rows) = source.get("variables").and_then(Value::as_sequence) else {
        return vec![];
    };
    unused_rename_slots(source, draft)
        .into_iter()
        .filter(|&i| rows.get(i).is_some_and(|row| row.get("default").is_none()))
        .collect()
}

fn apply_variable_metadata(
    out: &mut Value,
    old: &Draft,
    draft: &Draft,
    from_yaml: bool,
) -> Result<(), Error> {
    if old.variables == draft.variables {
        return Ok(());
    }
    if draft.variables.len() == old.variables.len() + 1 {
        if from_yaml || !can_append_variable(out, old) {
            return Err(Error::Unsupported);
        }
        let (new, survivors) = draft.variables.split_last().ok_or(Error::Invalid)?;
        let mut expected = old.clone();
        expected.variables.push(new.clone());
        if expected != *draft
            || survivors != old.variables.as_slice()
            || old
                .variables
                .iter()
                .any(|v| v.name.eq_ignore_ascii_case(&new.name))
        {
            return Err(Error::Unsupported);
        }
        validate_variable_bindings(draft, |_| {})?;
        let mut row = Value::Mapping(serde_yaml::Mapping::new());
        set(&mut row, "name", string(&new.name))?;
        set(&mut row, "type", string(&new.kind))?;
        set(&mut row, "description", string(&new.description))?;
        set(&mut row, "required", Value::Bool(new.required))?;
        if let Some(rows) = out.get_mut("variables").and_then(Value::as_sequence_mut) {
            rows.push(row);
        } else {
            set(out, "variables", Value::Sequence(vec![row]))?;
        }
        return Ok(());
    }
    if old.variables.len() == draft.variables.len() + 1 {
        if from_yaml {
            return Err(Error::Unsupported);
        }
        let Some(index) = removable_variable_rows(out, old).into_iter().find(|&i| {
            let mut expected = old.clone();
            expected.variables.remove(i);
            expected == *draft
        }) else {
            return Err(Error::Unsupported);
        };
        out.get_mut("variables")
            .and_then(Value::as_sequence_mut)
            .ok_or(Error::Unsupported)?
            .remove(index);
        return validate_create_variables(draft);
    }
    if old.variables.len() != draft.variables.len() || !can_edit_variable_metadata(old) {
        return Err(Error::Unsupported);
    }
    let changed_types: Vec<_> = old
        .variables
        .iter()
        .zip(&draft.variables)
        .enumerate()
        .filter_map(|(i, (a, b))| (a.kind != b.kind).then_some(i))
        .collect();
    if !changed_types.is_empty() {
        let [i] = changed_types.as_slice() else {
            return Err(Error::Unsupported);
        };
        let mut expected = old.clone();
        let kind = &draft.variables[*i].kind;
        if from_yaml
            || !matches!(kind.as_str(), "string" | "number")
            || !removable_variable_rows(out, old).contains(i)
        {
            return Err(Error::Unsupported);
        }
        expected.variables[*i].kind = kind.clone();
        if expected != *draft {
            return Err(Error::Unsupported);
        }
        let node = out
            .get_mut("variables")
            .and_then(Value::as_sequence_mut)
            .and_then(|rows| rows.get_mut(*i))
            .ok_or(Error::Unsupported)?;
        set(node, "type", string(kind))?;
        return validate_create_variables(draft);
    }
    let renames: Vec<_> = old
        .variables
        .iter()
        .zip(&draft.variables)
        .enumerate()
        .filter_map(|(i, (a, b))| (a.name != b.name).then_some(i))
        .collect();
    if !renames.is_empty() {
        // One isolated rename, never a reorder/swap or an implicit SQL rewrite.
        let [i] = renames.as_slice() else {
            return Err(Error::Unsupported);
        };
        let mut expected = old.clone();
        let name = &draft.variables[*i].name;
        if !valid_create_variable_name(name)
            || old
                .variables
                .iter()
                .any(|v| v.name.eq_ignore_ascii_case(name))
            || !unused_rename_slots(out, old).contains(i)
        {
            return Err(Error::Unsupported);
        }
        expected.variables[*i].name = name.clone();
        if expected != *draft {
            return Err(Error::Unsupported);
        }
    }
    let nodes = out
        .get_mut("variables")
        .and_then(Value::as_sequence_mut)
        .ok_or(Error::Unsupported)?;
    if nodes.len() != old.variables.len() {
        return Err(Error::Unsupported);
    }
    for ((before, after), node) in old.variables.iter().zip(&draft.variables).zip(nodes) {
        if before.kind != after.kind
            || node.get("name").and_then(Value::as_str) != Some(before.name.as_str())
            || node.get("type").and_then(Value::as_str) != Some(before.kind.as_str())
        {
            return Err(Error::Unsupported);
        }
        if before.name != after.name {
            set(node, "name", string(&after.name))?;
        }
        if before.description != after.description {
            if !bounded_text(&after.description, 4096) {
                return Err(Error::Invalid);
            }
            set(node, "description", string(&after.description))?;
        }
        if before.required != after.required {
            set(node, "required", Value::Bool(after.required))?;
        }
    }
    validate_create_variables(draft)
}

fn overlay(original: &Value, old: &Draft, draft: &Draft, from_yaml: bool) -> Result<Value, Error> {
    validate(draft)?;
    if draft.schedule_enabled != old.schedule_enabled
        || draft.schedule_interval_secs != old.schedule_interval_secs
    {
        return Err(Error::Unsupported);
    }
    let mut out = original.clone();
    apply_variable_metadata(&mut out, old, draft, from_yaml)?;
    if old.name != draft.name {
        set(&mut out, "name", string(&draft.name))?;
    }
    if old.description != draft.description {
        set(&mut out, "description", string(&draft.description))?;
    }
    optional(
        &mut out,
        "connection",
        old.connection.as_deref(),
        draft.connection.as_deref(),
    )?;
    optional(
        &mut out,
        "database",
        old.database.as_deref(),
        draft.database.as_deref(),
    )?;
    set(
        &mut out,
        "steps",
        step_edit::overlay(original, old, draft, from_yaml)?,
    )?;
    Ok(out)
}

pub(super) fn replacement(record: &WorkflowDefinitionRecord, input: Input) -> Result<(Draft, String), Error> {
    let original = yaml(&record.definition_yaml)?;
    let old = projection(&record.definition_yaml, &record.id)?;
    let (draft, exact_yaml) = match input {
        Input::Visual(draft) => (draft, None),
        Input::Yaml(source) => (
            projection(&source, &record.id)?,
            Some((yaml(&source)?, source)),
        ),
    };
    let candidate = overlay(&original, &old, &draft, exact_yaml.is_some())?;
    let written = match exact_yaml {
        Some((supplied, source)) if supplied == candidate => source,
        Some(_) => return Err(Error::Unsupported),
        None if candidate == original => record.definition_yaml.clone(),
        None => serde_yaml::to_string(&candidate).map_err(|_| Error::Invalid)?,
    };
    if written.len() > YAML_MAX || projection(&written, &record.id)? != draft {
        return Err(Error::Invalid);
    }
    Ok((draft, written))
}
