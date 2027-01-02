//! Shared document vocabulary and conservative template binding validation.

use super::{bounded_text, Error, Value, MAX_STEPS};
use datazen::sql_template::{render_sql_template_with_resolver, SqlTemplateDialect};
use datazen::workflow::application::context::WorkflowContext;
use datazen_ui_api::native_workflow_edit::{Draft, StepKind};
use std::collections::HashSet;

pub(super) fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}
pub(super) fn set(value: &mut Value, key: &str, next: Value) -> Result<(), Error> {
    value
        .as_mapping_mut()
        .ok_or(Error::Invalid)?
        .insert(string(key), next);
    Ok(())
}
pub(super) fn optional(
    value: &mut Value,
    key: &str,
    old: Option<&str>,
    new: Option<&str>,
) -> Result<(), Error> {
    if old != new {
        set(value, key, new.map(string).unwrap_or(Value::Null))?;
    }
    Ok(())
}

// Unrepresented fields are carried from the original, never from a newly
// serialized projected DTO. If the list/SQL changes, opaque dependants with
// their own template grammar cannot be proven and fail closed.
pub(super) fn has_opaque_reference(value: &Value, skip: &[&str]) -> bool {
    value.as_mapping().is_none_or(|fields| {
        fields.iter().any(|(k, v)| {
            !k.as_str().is_some_and(|key| skip.contains(&key)) && contains_template(v)
        })
    })
}
fn contains_template(value: &Value) -> bool {
    match value {
        Value::String(s) => s.contains("{{"),
        Value::Sequence(seq) => seq.iter().any(contains_template),
        Value::Mapping(map) => map
            .iter()
            .any(|(k, v)| contains_template(k) || contains_template(v)),
        Value::Tagged(_) => true,
        _ => false,
    }
}

pub(super) const CREATE_FIELDS: &[&str] = &[
    "id",
    "name",
    "description",
    "version",
    "connection",
    "database",
    "steps",
    "variables",
];
pub(super) const CREATE_VARIABLE_FIELDS: &[&str] = &["name", "type", "description", "required"];
const CREATE_RESERVED_VARIABLES: &[&str] = &[
    "steps",
    "current_month",
    "current_date",
    "current_year",
    "current_time",
];
pub(super) fn require_fields(value: &Value, allowed: &[&str]) -> Result<(), Error> {
    let fields = value.as_mapping().ok_or(Error::Invalid)?;
    if !fields
        .keys()
        .all(|key| key.as_str().is_some_and(|key| allowed.contains(&key)))
    {
        return Err(Error::Unsupported);
    }
    Ok(())
}

pub(super) fn valid_create_variable_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 128
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !CREATE_RESERVED_VARIABLES
            .iter()
            .any(|reserved| name.eq_ignore_ascii_case(reserved))
}

pub(super) fn validate_create_variables(draft: &Draft) -> Result<(), Error> {
    if draft.variables.is_empty() {
        return Ok(());
    }
    validate_variable_bindings(draft, |_| {})
}

pub(super) fn validate_variable_bindings(draft: &Draft, mut binding: impl FnMut(&str)) -> Result<(), Error> {
    if draft.variables.len() > MAX_STEPS {
        return Err(Error::Unsupported);
    }
    let mut names = HashSet::new();
    let mut probe = WorkflowContext::new(&serde_json::Value::Null);
    for variable in &draft.variables {
        if !valid_create_variable_name(&variable.name)
            || !names.insert(variable.name.as_str())
            || !bounded_text(&variable.description, 4096)
        {
            return Err(Error::Invalid);
        }
        let sample = match variable.kind.as_str() {
            "string" => serde_json::Value::String("workflow validation".into()),
            "number" => serde_json::Value::from(1),
            _ => return Err(Error::Unsupported),
        };
        probe.set_variable(&variable.name, sample);
    }

    // The profile is not resolved at save time. Require templated SQL to pass
    // both quote modes of the same pure renderer used by Workflow execution.
    // Probe values and step results are never stored, logged, or sent to a driver.
    // A step's actual result type is only known at run time.
    for step in &draft.steps {
        if step.kind == StepKind::Query && step.sql.contains("{{") {
            for dialect in [
                SqlTemplateDialect::Standard,
                SqlTemplateDialect::BackslashEscapes,
            ] {
                render_sql_template_with_resolver(&step.sql, dialect, |expr| {
                    binding(expr);
                    probe.resolve_expression_value(expr)
                })
                .map_err(|_| Error::Invalid)?;
            }
        }
        probe.set_step_result(&step.id, serde_json::Value::Null);
    }
    Ok(())
}
