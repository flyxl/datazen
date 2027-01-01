//! Exact-ID mutation of a known existing native Workflow document. The store's
//! mutex coordinates current-process callers only. The fresh store-path and revision checks
//! detect observed external changes; they are not a cross-process CAS.
use super::{FileWorkflowStore, WorkflowDefinitionRecord, WorkflowStep, WorkflowVisibility};
use datazen::sql_template::{render_sql_template_with_resolver, SqlTemplateDialect};
use datazen::workflow::application::context::WorkflowContext;
use datazen::workflow::domain::repository::decode_definition;
#[path = "workflow_edit/step_edit.rs"]
mod step_edit;
use datazen_ui_api::native_workflow_edit::{
    CreateInput, Document, Draft, Error, Input, Step, StepKind, Variable,
};
use serde_json::value::RawValue;
use serde_yaml::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const LEAF: &str = "workflows.json";
const FILE_MAX: usize = 4 * 1024 * 1024;
const YAML_MAX: usize = 256 * 1024;
const MAX_STEPS: usize = 128;

#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64),
}

#[derive(PartialEq, Eq)]
struct Blob {
    stamp: Stamp,
    raw: Vec<u8>,
}

fn stamp(st: &Metadata) -> Stamp {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Stamp {
        len: st.len(),
        modified: st.modified().ok(),
        created: st.created().ok(),
        #[cfg(unix)]
        unix: (st.dev(), st.ino(), st.ctime(), st.ctime_nsec()),
    }
}

fn ordinary(path: &Path) -> Result<Metadata, Error> {
    let st = fs::symlink_metadata(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            Error::Missing
        } else {
            Error::Unavailable
        }
    })?;
    if !st.is_file() || st.permissions().readonly() {
        return Err(Error::Unavailable);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if st.nlink() != 1 || st.mode() & 0o7022 != 0 {
            return Err(Error::Unavailable);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT: don't follow a replacement.
        if st.file_attributes() & 0x400 != 0 {
            return Err(Error::Unavailable);
        }
    }
    Ok(st)
}

fn read(path: &Path) -> Result<Blob, Error> {
    let before = stamp(&ordinary(path)?);
    if before.len > FILE_MAX as u64 {
        return Err(Error::Unsupported);
    }
    let mut file = File::open(path).map_err(|_| Error::Unavailable)?;
    if stamp(&file.metadata().map_err(|_| Error::Unavailable)?) != before {
        return Err(Error::Changed);
    }
    let mut raw = Vec::new();
    (&mut file)
        .take(FILE_MAX as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Error::Unavailable)?;
    if raw.len() as u64 != before.len
        || stamp(&file.metadata().map_err(|_| Error::Changed)?) != before
        || stamp(&ordinary(path).map_err(|_| Error::Changed)?) != before
    {
        return Err(Error::Changed);
    }
    Ok(Blob { stamp: before, raw })
}

fn revision(blob: &Blob, id: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"datazen-native-workflow-edit-v2");
    digest.update((id.len() as u64).to_be_bytes());
    digest.update(id.as_bytes());
    digest.update(format!("{:?}", blob.stamp).as_bytes());
    digest.update(&blob.raw);
    format!("{:x}", digest.finalize())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn bounded_text(value: &str, max: usize) -> bool {
    value.len() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
}

fn yaml(source: &str) -> Result<Value, Error> {
    if source.len() > YAML_MAX {
        return Err(Error::Unsupported);
    }
    let value: Value = serde_yaml::from_str(source).map_err(|_| Error::Invalid)?;
    if !value.is_mapping() {
        return Err(Error::Invalid);
    }
    Ok(value)
}

fn projection(source: &str, id: &str) -> Result<Draft, Error> {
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
fn validate(draft: &Draft) -> Result<(), Error> {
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

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}
fn set(value: &mut Value, key: &str, next: Value) -> Result<(), Error> {
    value
        .as_mapping_mut()
        .ok_or(Error::Invalid)?
        .insert(string(key), next);
    Ok(())
}
fn optional(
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
fn has_opaque_reference(value: &Value, skip: &[&str]) -> bool {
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

fn can_edit_variable_metadata(draft: &Draft) -> bool {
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

fn can_append_variable(source: &Value, draft: &Draft) -> bool {
    draft.variables.len() < MAX_STEPS
        && known_binding_document(source, draft)
        && validate_variable_bindings(draft, |_| {}).is_ok()
}

fn unused_rename_slots(source: &Value, draft: &Draft) -> Vec<usize> {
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

fn removable_variable_rows(source: &Value, draft: &Draft) -> Vec<usize> {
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

fn replacement(record: &WorkflowDefinitionRecord, input: Input) -> Result<(Draft, String), Error> {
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

const CREATE_FIELDS: &[&str] = &[
    "id",
    "name",
    "description",
    "version",
    "connection",
    "database",
    "steps",
    "variables",
];
const CREATE_VARIABLE_FIELDS: &[&str] = &["name", "type", "description", "required"];
const CREATE_RESERVED_VARIABLES: &[&str] = &[
    "steps",
    "current_month",
    "current_date",
    "current_year",
    "current_time",
];
fn require_fields(value: &Value, allowed: &[&str]) -> Result<(), Error> {
    let fields = value.as_mapping().ok_or(Error::Invalid)?;
    if !fields
        .keys()
        .all(|key| key.as_str().is_some_and(|key| allowed.contains(&key)))
    {
        return Err(Error::Unsupported);
    }
    Ok(())
}

fn valid_create_variable_name(name: &str) -> bool {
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

fn validate_create_variables(draft: &Draft) -> Result<(), Error> {
    if draft.variables.is_empty() {
        return Ok(());
    }
    validate_variable_bindings(draft, |_| {})
}

fn validate_variable_bindings(draft: &Draft, mut binding: impl FnMut(&str)) -> Result<(), Error> {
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

fn serialize_create_draft(id: &str, draft: &Draft) -> Result<String, Error> {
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

fn create_document(input: CreateInput) -> Result<Document, Error> {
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

fn inspect(
    blob: &Blob,
    id: &str,
    cache: &[WorkflowDefinitionRecord],
) -> Result<(Vec<Box<RawValue>>, usize), Error> {
    if !valid_id(id) {
        return Err(Error::Invalid);
    }
    let raw: Vec<Box<RawValue>> = serde_json::from_slice(&blob.raw).map_err(|_| Error::Invalid)?;
    let records: Vec<WorkflowDefinitionRecord> = raw
        .iter()
        .map(|r| serde_json::from_str(r.get()).map_err(|_| Error::Invalid))
        .collect::<Result<_, _>>()?;
    if records.as_slice() != cache {
        return Err(Error::Changed);
    }
    let mut same = records.iter().enumerate().filter(|(_, r)| r.id == id);
    let (index, selected) = same.next().ok_or(Error::Missing)?;
    if same.next().is_some() || selected.visibility != WorkflowVisibility::User {
        return Err(Error::Missing);
    }
    Ok((raw, index))
}

impl FileWorkflowStore {
    fn edit_path(&self) -> Result<PathBuf, Error> {
        let root = self.edit_root.as_ref().ok_or(Error::Unavailable)?;
        let parent = self.path.parent().ok_or(Error::Unavailable)?;
        if self.path.file_name().and_then(|p| p.to_str()) != Some(LEAF)
            || fs::canonicalize(parent).map_err(|_| Error::Unavailable)? != *root
        {
            return Err(Error::Changed);
        }
        Ok(root.join(LEAF))
    }

    pub(crate) fn workflow_for_monitor(&self, id: &str) -> Option<WorkflowDefinitionRecord> {
        let records = self.state.lock().ok()?;
        let disk = read(&self.edit_path().ok()?).ok()?;
        let _: super::native_widget_edit::UniqueJson = serde_json::from_slice(&disk.raw).ok()?;
        let rows: Vec<WorkflowDefinitionRecord> = serde_json::from_slice(&disk.raw).ok()?;
        if rows.as_slice() != records.as_slice() {
            return None;
        }
        rows.into_iter().find(|record| record.id == id)
    }

    pub(crate) fn native_create_preview(input: CreateInput) -> Result<Document, Error> {
        let CreateInput::Visual { id, draft } = input else {
            return create_document(input);
        };
        // Switching to YAML is a draft projection. Saving still validates the
        // complete document, including the ID, name, and all steps.
        let yaml = serialize_create_draft(&id, &draft)?;
        Ok(Document {
            id,
            title: draft.name.clone(),
            revision: String::new(),
            editable_variable_metadata: false,
            renamable_variable_rows: vec![],
            removable_variable_rows: vec![],
            can_append_variable: false,
            draft: Some(draft),
            yaml,
        })
    }

    pub(crate) fn native_create(&self, input: CreateInput) -> Result<(), Error> {
        let document = create_document(input)?;
        let draft = document.draft.ok_or(Error::Invalid)?;
        let now = chrono::Utc::now().to_rfc3339();
        let record = WorkflowDefinitionRecord {
            id: document.id,
            name: draft.name,
            description: draft.description,
            visibility: WorkflowVisibility::User,
            definition_yaml: document.yaml,
            created_at: now.clone(),
            updated_at: now,
        };
        let mut cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        self.append_new_record(&mut cache, record, false)
    }

    /// Shared persistence operation for a newly created workflow. Keep unrelated
    /// rows as raw JSON and reject a changed/stale store. The caller holds the
    /// same in-process mutex as ordinary workflow upserts and deletes.
    pub(super) fn append_new_record(
        &self,
        cache: &mut Vec<WorkflowDefinitionRecord>,
        record: WorkflowDefinitionRecord,
        strict_stock_append: bool,
    ) -> Result<(), Error> {
        let path = self.edit_path()?;
        let original = match read(&path) {
            Ok(blob) => Some(blob),
            Err(Error::Missing) if cache.is_empty() => None,
            Err(Error::Missing) => return Err(Error::Changed),
            Err(error) => return Err(error),
        };
        let mut rows: Vec<Box<RawValue>> = match original.as_ref() {
            Some(blob) => {
                if strict_stock_append {
                    let _: super::native_widget_edit::UniqueJson =
                        serde_json::from_slice(&blob.raw).map_err(|_| Error::Invalid)?;
                }
                let raw: Vec<Box<RawValue>> =
                    serde_json::from_slice(&blob.raw).map_err(|_| Error::Invalid)?;
                let decoded = raw
                    .iter()
                    .map(|r| serde_json::from_str(r.get()))
                    .collect::<Result<Vec<WorkflowDefinitionRecord>, _>>()
                    .map_err(|_| Error::Invalid)?;
                if decoded.as_slice() != cache.as_slice() {
                    return Err(Error::Changed);
                }
                raw
            }
            None => Vec::new(),
        };
        if cache.iter().any(|existing| existing.id == record.id) {
            return Err(Error::DuplicateId);
        }
        rows.push(to_raw(&record)?);
        let bytes = serde_json::to_vec_pretty(&rows).map_err(|_| Error::Invalid)?;
        if bytes.len() > FILE_MAX {
            return Err(Error::Unsupported);
        }
        let parent = path.parent().ok_or(Error::Unavailable)?;
        let mut stage = tempfile::Builder::new()
            .prefix(".workflow-create-")
            .tempfile_in(parent)
            .map_err(|_| Error::Unavailable)?;
        stage.write_all(&bytes).map_err(|_| Error::Unavailable)?;
        if original.is_some() {
            stage
                .as_file()
                .set_permissions(ordinary(&path)?.permissions())
                .map_err(|_| Error::Unavailable)?;
        }
        stage.as_file().sync_all().map_err(|_| Error::Unavailable)?;
        if self.edit_path()? != path {
            return Err(Error::Changed);
        }
        match original {
            Some(blob) => {
                // Same in-process lock and observed-change check as Edit;
                // the final replacement is not a cross-process CAS.
                if read(&path).map_err(|_| Error::Changed)? != blob {
                    return Err(Error::Changed);
                }
                stage.persist(&path).map_err(|_| Error::Unavailable)?;
            }
            None => {
                stage.persist_noclobber(&path).map_err(|error| {
                    if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                        Error::Changed
                    } else {
                        Error::Unavailable
                    }
                })?;
            }
        }
        cache.push(record);
        Ok(())
    }

    /// Publish a fresh recipe for one card. The original remains readable until
    /// the dashboard swaps its reference, including after an interrupted save.
    pub(super) fn publish_report_revision(
        &self,
        expected: &WorkflowDefinitionRecord,
        definition: super::WorkflowDefinition,
        publish: impl FnOnce() -> Result<(), datazen_ui_api::native_dashboard_widget_edit::Error>,
    ) -> Result<(), datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen::workflow::domain::repository::encode_definition;
        use datazen_ui_api::native_dashboard_widget_edit::Error as SaveError;
        let path = self.edit_path().map_err(|_| SaveError::PersistFailed)?;
        let mut cache = self.state.lock().map_err(|_| SaveError::Unavailable)?;
        if cache.iter().find(|row| row.id == expected.id) != Some(expected) {
            return Err(SaveError::Stale);
        }
        let before = read(&path).map_err(|_| SaveError::Stale)?;
        let parent = path.parent().ok_or(SaveError::Unavailable)?;
        let mut rollback = tempfile::Builder::new()
            .prefix(".report-recipe-rollback-")
            .tempfile_in(parent)
            .map_err(|_| SaveError::PersistFailed)?;
        rollback
            .write_all(&before.raw)
            .map_err(|_| SaveError::PersistFailed)?;
        rollback
            .as_file()
            .set_permissions(ordinary(&path).map_err(|_| SaveError::Stale)?.permissions())
            .map_err(|_| SaveError::PersistFailed)?;
        rollback
            .as_file()
            .sync_all()
            .map_err(|_| SaveError::PersistFailed)?;
        let now = chrono::Utc::now().to_rfc3339();
        let record = WorkflowDefinitionRecord {
            definition_yaml: encode_definition(&definition).map_err(|_| SaveError::Refused)?,
            id: definition.id,
            name: definition.name,
            description: definition.description,
            visibility: WorkflowVisibility::DashboardHidden,
            created_at: now.clone(),
            updated_at: now,
        };
        if read(&path).map_err(|_| SaveError::Stale)? != before {
            return Err(SaveError::Stale);
        }
        self.append_new_record(&mut cache, record, true)
            .map_err(|_| SaveError::PersistFailed)?;
        let appended = read(&path);
        if let Err(error) = publish() {
            if appended
                .as_ref()
                .is_ok_and(|snapshot| read(&path).is_ok_and(|current| current == *snapshot))
                && rollback.persist(&path).is_ok()
            {
                cache.pop();
            } else {
                tracing::error!(
                    "could not restore the workflow store after an unpublished dashboard edit"
                );
            }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn native_edit_open(&self, id: &str) -> Result<Document, Error> {
        let cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let mut rows = cache.iter().filter(|r| r.id == id);
        let selected = rows.next().ok_or(Error::Missing)?;
        if rows.next().is_some() || selected.visibility != WorkflowVisibility::User {
            return Err(Error::Missing);
        }
        // Viewing a real selected definition does not require writer
        // eligibility: unsupported/legacy data can still show its full YAML.
        let mut document = Document {
            id: id.to_owned(),
            title: selected.name.clone(),
            revision: String::new(),
            draft: None,
            editable_variable_metadata: false,
            renamable_variable_rows: vec![],
            removable_variable_rows: vec![],
            can_append_variable: false,
            yaml: selected.definition_yaml.clone(),
        };
        if document.yaml.len() > YAML_MAX {
            return Err(Error::Unsupported);
        }
        let eligible = (|| {
            let path = self.edit_path()?;
            let blob = read(&path)?;
            inspect(&blob, id, &cache)?;
            yaml(&document.yaml)?;
            let draft = projection(&document.yaml, id)?;
            if draft.name != selected.name || draft.description != selected.description {
                return Err(Error::Unsupported);
            }
            validate(&draft)?;
            Ok((revision(&blob, id), draft))
        })();
        if let Ok((revision, draft)) = eligible {
            document.revision = revision;
            document.editable_variable_metadata = can_edit_variable_metadata(&draft);
            let source = yaml(&document.yaml)?;
            document.renamable_variable_rows = unused_rename_slots(&source, &draft);
            document.removable_variable_rows = removable_variable_rows(&source, &draft);
            document.can_append_variable = can_append_variable(&source, &draft);
            document.draft = Some(draft);
        }
        Ok(document)
    }

    pub(crate) fn native_edit_preview(
        &self,
        id: &str,
        expected: &str,
        input: Input,
    ) -> Result<Document, Error> {
        let cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let blob = read(&self.edit_path()?)?;
        let (_, index) = inspect(&blob, id, &cache)?;
        let revision = revision(&blob, id);
        if expected != revision.as_str() {
            return Err(Error::Changed);
        }
        let original = &cache[index].definition_yaml;
        let previous = projection(original, id)?;
        if matches!(&input, Input::Visual(draft) if draft.variables.len() != previous.variables.len()
            || previous.variables.iter().zip(&draft.variables).any(|(old, next)| old.kind != next.kind))
        {
            return Err(Error::Unsupported);
        }
        let renamable_variable_rows = unused_rename_slots(&yaml(original)?, &previous);
        let (draft, yaml) = replacement(&cache[index], input)?;
        Ok(Document {
            id: id.to_owned(),
            title: draft.name.clone(),
            revision,
            renamable_variable_rows,
            removable_variable_rows: vec![],
            can_append_variable: false,
            editable_variable_metadata: can_edit_variable_metadata(&draft),
            draft: Some(draft),
            yaml,
        })
    }

    pub(crate) fn native_edit_save(
        &self,
        id: &str,
        expected: &str,
        input: Input,
    ) -> Result<(), Error> {
        let mut cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let path = self.edit_path()?;
        let blob = read(&path)?;
        let (mut raw, i) = inspect(&blob, id, &cache)?;
        if revision(&blob, id) != expected {
            return Err(Error::Changed);
        }
        let selected = &cache[i];
        let (draft, yaml) = replacement(selected, input)?;
        if draft.name == selected.name
            && draft.description == selected.description
            && yaml == selected.definition_yaml
        {
            return Ok(());
        }

        let mut obj = distinct_fields(raw[i].get())?;
        let mut changed = selected.clone();
        changed.name = draft.name;
        changed.description = draft.description;
        changed.definition_yaml = yaml;
        changed.updated_at = chrono::Utc::now().to_rfc3339();
        for (key, value) in [
            ("name", &changed.name),
            ("description", &changed.description),
            ("definitionYaml", &changed.definition_yaml),
            ("updatedAt", &changed.updated_at),
        ] {
            obj.insert(key.to_owned(), to_raw(value)?);
        }
        raw[i] = to_raw(&obj)?;
        self.persist_observed_workflows(&path, &blob, &raw)?;
        cache[i] = changed;
        Ok(())
    }

    pub(crate) fn delete_observed_workflow(
        &self,
        reviewed: &WorkflowDefinitionRecord,
    ) -> Result<(), Error> {
        let mut cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let path = self.edit_path()?;
        let blob = read(&path)?;
        let (mut raw, index) = inspect(&blob, &reviewed.id, &cache)?;
        if cache.get(index) != Some(reviewed) {
            return Err(Error::Changed);
        }
        raw.remove(index);
        self.persist_observed_workflows(&path, &blob, &raw)?;
        cache.remove(index);
        Ok(())
    }

    fn persist_observed_workflows(
        &self,
        path: &Path,
        blob: &Blob,
        raw: &[Box<RawValue>],
    ) -> Result<(), Error> {
        let bytes = serde_json::to_vec_pretty(raw).map_err(|_| Error::Invalid)?;
        if bytes.len() > FILE_MAX {
            return Err(Error::Unsupported);
        }
        let parent = path.parent().ok_or(Error::Unavailable)?;
        let original_mode = ordinary(path)?.permissions();
        let mut stage = tempfile::Builder::new()
            .prefix(".workflow-edit-")
            .tempfile_in(parent)
            .map_err(|_| Error::Unavailable)?;
        stage
            .write_all(&bytes)
            .and_then(|_| stage.as_file().set_permissions(original_mode))
            .and_then(|_| stage.as_file().sync_all())
            .map_err(|_| Error::Unavailable)?;
        if self.edit_path()? != path || &read(path).map_err(|_| Error::Changed)? != blob {
            return Err(Error::Changed);
        }
        stage.persist(path).map_err(|_| Error::Unavailable)?;
        Ok(())
    }
}

fn to_raw(value: &impl serde::Serialize) -> Result<Box<RawValue>, Error> {
    serde_json::value::to_raw_value(value).map_err(|_| Error::Invalid)
}

fn distinct_fields(input: &str) -> Result<BTreeMap<String, Box<RawValue>>, Error> {
    use serde::de::{Error as _, MapAccess, Visitor};
    struct Distinct;
    impl<'de> Visitor<'de> for Distinct {
        type Value = BTreeMap<String, Box<RawValue>>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a saved workflow record with distinct fields")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> Result<Self::Value, M::Error> {
            let mut fields = BTreeMap::new();
            while let Some((k, v)) = m.next_entry()? {
                if fields.insert(k, v).is_some() {
                    return Err(M::Error::custom("repeated field"));
                }
            }
            Ok(fields)
        }
    }
    use serde::Deserializer;
    serde_json::Deserializer::from_str(input)
        .deserialize_map(Distinct)
        .map_err(|_| Error::Invalid)
}

#[cfg(test)]
mod tests;
