//! Live driver-command boundary for the Native navigator's schema confirmation.

use super::{LiveSession, QueuedSqlAdmission};
use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DriverCategory, DriverCommandDefinition,
};
use datazen_ui_api::NativeQueryToolTarget;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};

pub(super) const UNAVAILABLE: &str = "Schema deletion is unavailable for this connection.";
const CHANGED: &str = "The active database connection changed. Reopen the menu and try again.";
const READ_ONLY: &str = "This connection is read-only.";
const FAILED: &str =
    "The schema could not be dropped. Check the connection and schema permissions.";

fn protected_schema(schema: &str) -> bool {
    schema.starts_with("pg_") || schema == "information_schema"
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

fn command(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    database: &str,
    schema: &str,
    admission: Option<&QueuedSqlAdmission>,
) -> Result<
    (
        Arc<dyn DatabaseDriver>,
        ConnectionHandle,
        DriverCommandDefinition,
    ),
    &'static str,
> {
    let session = live.lock().map_err(|_| UNAVAILABLE)?;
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
        || database.trim().is_empty()
        || schema.trim().is_empty()
        || protected_schema(schema)
        || session.generation != target.live_generation
        || session.connection.as_deref() != Some(target.current.connection_id.as_str())
        || session.database.as_deref() != Some(target.current.database.as_str())
        || !session
            .dashboard_databases
            .iter()
            .any(|known| known == database)
        || !driver.driver_type().eq_ignore_ascii_case(&target.engine)
    {
        return Err(CHANGED);
    }
    let definition = driver
        .command_definitions()
        .into_iter()
        .find(|definition| {
            definition.id == "drop_schema"
                && definition.metadata.ui
                && !definition.metadata.deprecated
                && definition.input_schema["properties"]
                    .get("database")
                    .is_some()
        })
        .ok_or(UNAVAILABLE)?;
    let input = Value::Object(Map::from_iter([
        ("name".to_owned(), Value::String(schema.to_owned())),
        ("cascade".to_owned(), Value::Bool(true)),
        ("database".to_owned(), Value::String(database.to_owned())),
    ]));
    validate_command_input(&definition, &input).map_err(|_| UNAVAILABLE)?;
    check_command_access(&definition, CommandAccessLevel::HighRisk).map_err(|_| UNAVAILABLE)?;
    Ok((
        Arc::clone(driver),
        session.handle.clone().ok_or(CHANGED)?,
        definition,
    ))
}

pub(super) fn available(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    database: &str,
    schema: &str,
) -> bool {
    command(live, target, database, schema, None).is_ok()
}

pub(super) async fn execute(
    live: &Mutex<LiveSession>,
    admission: &QueuedSqlAdmission,
    target: &NativeQueryToolTarget,
    database: &str,
    schema: &str,
) -> Result<(), String> {
    let (driver, handle, definition) =
        command(live, target, database, schema, Some(admission)).map_err(str::to_owned)?;
    let schemas = driver
        .get_schemas(&handle, database)
        .await
        .map_err(|_| FAILED)?
        .ok_or_else(|| UNAVAILABLE.to_owned())?;
    if schemas
        .iter()
        .filter(|known| known.as_str() == schema)
        .count()
        != 1
    {
        return Err(CHANGED.into());
    }
    let input = Value::Object(Map::from_iter([
        ("name".to_owned(), Value::String(schema.to_owned())),
        ("cascade".to_owned(), Value::Bool(true)),
        ("database".to_owned(), Value::String(database.to_owned())),
    ]));
    check_command_access(&definition, CommandAccessLevel::HighRisk).map_err(|_| UNAVAILABLE)?;
    driver
        .execute_command(&handle, "drop_schema", input)
        .await
        .map(|_| ())
        .map_err(|_| FAILED.to_owned())
}
