//! Validate and serialize a new Workflow document without writing it.

use super::document_schema::{
    optional, require_fields, set, string, validate_create_variables, CREATE_FIELDS,
    CREATE_VARIABLE_FIELDS,
};
use super::draft_document::{projection, validate};
use super::{step_edit, valid_id, yaml, CreateInput, Document, Error, Value, MAX_STEPS};
use datazen_ui_api::native_workflow_edit::Draft;

fn validate_create(id: &str, draft: &Draft) -> Result<(), Error> {
    if !valid_id(id) {
        return Err(Error::Invalid);
    }
    if draft.schedule_enabled || draft.schedule_interval_secs.is_some() {
        return Err(Error::Unsupported);
    }
    let blank = |scope: &Option<String>| scope.as_ref().is_some_and(|v| v.trim().is_empty());
    if blank(&draft.connection)
        || blank(&draft.database)
        || draft
            .steps
            .iter()
            .any(|step| blank(&step.connection) || blank(&step.database))
    {
        return Err(Error::Invalid);
    }
    validate(draft)?;
    validate_create_variables(draft)
}

pub(super) fn serialize_create_draft(id: &str, draft: &Draft) -> Result<String, Error> {
    let mut document = Value::Mapping(serde_yaml::Mapping::new());
    set(&mut document, "version", string("1"))?;
    set(&mut document, "id", string(id))?;
    set(&mut document, "name", string(&draft.name))?;
    set(&mut document, "description", string(&draft.description))?;
    optional(
        &mut document,
        "connection",
        None,
        draft.connection.as_deref(),
    )?;
    optional(&mut document, "database", None, draft.database.as_deref())?;
    if !draft.variables.is_empty() {
        let mut variables = Vec::with_capacity(draft.variables.len());
        for variable in &draft.variables {
            let mut row = Value::Mapping(serde_yaml::Mapping::new());
            set(&mut row, "name", string(&variable.name))?;
            set(&mut row, "type", string(&variable.kind))?;
            set(&mut row, "description", string(&variable.description))?;
            set(&mut row, "required", Value::Bool(variable.required))?;
            variables.push(row);
        }
        set(&mut document, "variables", Value::Sequence(variables))?;
    }
    set(
        &mut document,
        "steps",
        step_edit::serialize_create(&draft.steps)?,
    )?;
    serde_yaml::to_string(&document).map_err(|_| Error::Invalid)
}

pub(super) fn create_document(input: CreateInput) -> Result<Document, Error> {
    let (id, draft, source) = match input {
        CreateInput::Visual { id, draft } => {
            validate_create(&id, &draft)?;
            let source = serialize_create_draft(&id, &draft)?;
            (id, draft, source)
        }
        CreateInput::Yaml(source) => {
            let document = yaml(&source)?;
            require_fields(&document, CREATE_FIELDS)?;
            if let Some(variables) = document.get("variables") {
                let variables = variables.as_sequence().ok_or(Error::Invalid)?;
                if variables.len() > MAX_STEPS {
                    return Err(Error::Unsupported);
                }
                for variable in variables {
                    require_fields(variable, CREATE_VARIABLE_FIELDS)?;
                    if variable
                        .get("required")
                        .is_some_and(|value| value.as_bool().is_none())
                    {
                        return Err(Error::Invalid);
                    }
                }
            }
            let id = document
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| valid_id(id))
                .ok_or(Error::Invalid)?
                .to_owned();
            let rows = document
                .get("steps")
                .and_then(Value::as_sequence)
                .ok_or(Error::Invalid)?;
            if rows.is_empty() || rows.len() > MAX_STEPS {
                return Err(Error::Invalid);
            }
            for row in rows {
                step_edit::validate_yaml_step(row)?;
            }
            let draft = projection(&source, &id)?;
            validate_create(&id, &draft)?;
            (id, draft, source)
        }
    };
    if projection(&source, &id)? != draft {
        return Err(Error::Invalid);
    }
    Ok(Document {
        id,
        title: draft.name.clone(),
        revision: String::new(),
        editable_variable_metadata: false,
        renamable_variable_rows: vec![],
        removable_variable_rows: vec![],
        can_append_variable: false,
        draft: Some(draft),
        yaml: source,
    })
}
