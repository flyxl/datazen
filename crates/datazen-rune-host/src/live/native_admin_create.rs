//! Live driver-command boundary for the shared Native admin-create dialog.

use super::{LiveSession, QueuedSqlAdmission};
use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DriverCategory, DriverCommandDefinition,
};
use datazen_ui_api::NativeQueryToolTarget;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};

pub(super) const UNAVAILABLE: &str = "This create operation is unavailable for this connection.";
const CHANGED: &str = "The active database connection changed. Reopen the dialog and try again.";
const READ_ONLY: &str = "This connection is read-only.";
const INVALID_INPUT: &str = "Enter a valid name and options.";
const EXECUTE_FAILED: &str =
    "The database object could not be created. Check the name, options, and database permissions.";
const CREATE_DATABASE: &str = "create_database";
const CREATE_SCHEMA: &str = "create_schema";
const CREATE_USER: &str = "create_user";
const GRANT_PRIVILEGES: &str = "grant_privileges";

fn allowed_command(command: &str) -> bool {
    matches!(
        command,
        CREATE_DATABASE | CREATE_SCHEMA | CREATE_USER | GRANT_PRIVILEGES
    )
}

fn current_command(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    admission: Option<&QueuedSqlAdmission>,
    command: &str,
) -> Result<
    (
        Arc<dyn DatabaseDriver>,
        ConnectionHandle,
        DriverCommandDefinition,
    ),
    &'static str,
> {
    let session = live.lock().map_err(|_| UNAVAILABLE)?;
    if !allowed_command(command) {
        return Err(UNAVAILABLE);
    }
    if admission.is_some_and(|admission| !admission_matches(admission, &session)) {
        return Err(CHANGED);
    }
    let driver = session.driver.as_ref().ok_or(UNAVAILABLE)?;
    if session.kv.is_some() || driver.driver_category() != DriverCategory::Sql {
        return Err(UNAVAILABLE);
    }
    if session.read_only || target.connection_read_only {
        return Err(READ_ONLY);
    }
    if !session.is_open()
        || session.generation != target.live_generation
        || session.connection.as_deref() != Some(target.current.connection_id.as_str())
        || session.database.as_deref() != Some(target.current.database.as_str())
        || !driver.driver_type().eq_ignore_ascii_case(&target.engine)
    {
        return Err(CHANGED);
    }
    let definition = driver
        .command_definitions()
        .into_iter()
        .find(|definition| {
            definition.id == command && definition.metadata.ui && !definition.metadata.deprecated
        })
        .ok_or(UNAVAILABLE)?;
    ensure_dialog_schema(&definition)?;
    Ok((
        Arc::clone(driver),
        session.handle.clone().ok_or(CHANGED)?,
        definition,
    ))
}

fn admission_matches(admission: &QueuedSqlAdmission, session: &LiveSession) -> bool {
    match admission {
        QueuedSqlAdmission::Legacy => true,
        QueuedSqlAdmission::Unavailable => false,
        QueuedSqlAdmission::ExactSql(expected) => {
            &QueuedSqlAdmission::snapshot(session) == expected
        }
        QueuedSqlAdmission::ExactAsk {
            owner,
            default_database,
        } => {
            QueuedSqlAdmission::snapshot(session).as_ref() == Some(owner)
                && session.database.as_ref() == Some(default_database)
        }
    }
}

fn ensure_dialog_schema(definition: &DriverCommandDefinition) -> Result<(), &'static str> {
    let schema = &definition.input_schema;
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Err(UNAVAILABLE);
    };
    let Some(required) = schema.get("required").and_then(Value::as_array) else {
        return Err(UNAVAILABLE);
    };
    let has_required_identifier = ["name", "username"].iter().any(|name| {
        required.iter().any(|field| field.as_str() == Some(name))
            && properties
                .get(*name)
                .and_then(|field| field.get("type"))
                .and_then(Value::as_str)
                == Some("string")
    });
    if schema.get("type").and_then(Value::as_str) != Some("object")
        || required.iter().any(|required_field| {
            required_field
                .as_str()
                .is_none_or(|name| !properties.contains_key(name))
        })
        || !has_required_identifier
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

pub(super) fn available(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    command: &str,
) -> bool {
    current_command(live, target, None, command).is_ok()
}

pub(super) async fn describe(
    live: &Mutex<LiveSession>,
    admission: &QueuedSqlAdmission,
    target: &NativeQueryToolTarget,
    command: &str,
) -> Result<datazen_ui_api::native_admin_create::Definition, String> {
    let (_, _, definition) =
        current_command(live, target, Some(admission), command).map_err(str::to_owned)?;
    let fields = definition
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        .ok_or(UNAVAILABLE)?
        .iter()
        .map(
            |(name, schema)| datazen_ui_api::native_admin_create::Field {
                name: name.clone(),
                schema_type: schema
                    .get("type")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                title: schema
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                description: schema
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                example: schema
                    .get("example")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                examples: schema
                    .get("examples")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            },
        )
        .collect();
    Ok(datazen_ui_api::native_admin_create::Definition { fields })
}

pub(super) async fn execute(
    live: &Mutex<LiveSession>,
    admission: &QueuedSqlAdmission,
    target: &NativeQueryToolTarget,
    command: &str,
    fields: Vec<(String, String)>,
) -> Result<(), String> {
    let (driver, handle, definition) =
        current_command(live, target, Some(admission), command).map_err(str::to_owned)?;
    let mut input = Map::new();
    for (name, value) in fields {
        if input.insert(name, Value::String(value)).is_some() {
            return Err(INVALID_INPUT.into());
        }
    }
    let input = Value::Object(input);
    validate_command_input(&definition, &input).map_err(|_| INVALID_INPUT)?;
    check_command_access(&definition, CommandAccessLevel::HighRisk).map_err(|_| UNAVAILABLE)?;
    driver
        .execute_command(&handle, command, input)
        .await
        .map(|_| ())
        .map_err(|_| EXECUTE_FAILED.into())
}
