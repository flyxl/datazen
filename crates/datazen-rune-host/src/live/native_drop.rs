//! Bind each navigator drop to the exact session, driver command and validated input.
use super::{
    sql_jobs::{Access, SqlAction},
    LiveSession, QueuedSqlAdmission,
};
use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver,
};
use datazen_ui_api::NativeQueryToolTarget;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

pub(super) const DATABASE_UNAVAILABLE: &str =
    "Database deletion is unavailable for this connection.";
pub(super) const SCHEMA_UNAVAILABLE: &str = "Schema deletion is unavailable for this connection.";
const CHANGED: &str = "The active database connection changed. Reopen the menu and try again.";

#[derive(Clone, Copy)]
pub(super) enum DropObject<'a> {
    Database,
    Schema(&'a str),
}

struct CheckedDrop {
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
    command: String,
    input: Value,
}

impl DropObject<'_> {
    fn prepare(
        self,
        live: &Mutex<LiveSession>,
        target: &NativeQueryToolTarget,
        database: &str,
        admission: Option<&QueuedSqlAdmission>,
    ) -> Result<CheckedDrop, &'static str> {
        let (id, unavailable) = match self {
            Self::Database => ("drop_database", DATABASE_UNAVAILABLE),
            Self::Schema(_) => ("drop_schema", SCHEMA_UNAVAILABLE),
        };
        let session = live.lock().map_err(|_| unavailable)?;
        let driver = SqlAction {
            unavailable,
            changed: CHANGED,
        }
        .query_tool_driver(&session, admission, target, Some(database), Access::Write)?;
        let input = match self {
            Self::Database => json!({ "name": database }),
            Self::Schema(schema) => {
                if schema.trim().is_empty() || datazen_ui_api::protected_schema(schema) {
                    return Err(CHANGED);
                }
                json!({ "name": schema, "cascade": true, "database": database })
            }
        };
        let definition = driver
            .command_definitions()
            .into_iter()
            .find(|d| {
                d.id == id
                    && d.metadata.ui
                    && !d.metadata.deprecated
                    && (matches!(self, Self::Database)
                        || d.input_schema["properties"].get("database").is_some())
            })
            .ok_or(unavailable)?;
        validate_command_input(&definition, &input).map_err(|_| unavailable)?;
        check_command_access(&definition, CommandAccessLevel::HighRisk).map_err(|_| unavailable)?;
        Ok(CheckedDrop {
            driver: Arc::clone(driver),
            handle: session.handle.clone().ok_or(CHANGED)?,
            command: definition.id,
            input,
        })
    }

    pub(super) fn available(
        self,
        live: &Mutex<LiveSession>,
        target: &NativeQueryToolTarget,
        database: &str,
    ) -> bool {
        self.prepare(live, target, database, None).is_ok()
    }

    pub(super) async fn execute(
        self,
        live: &Mutex<LiveSession>,
        admission: &QueuedSqlAdmission,
        target: &NativeQueryToolTarget,
        database: &str,
    ) -> Result<(), String> {
        let CheckedDrop {
            driver,
            handle,
            command,
            input,
        } = self.prepare(live, target, database, Some(admission))?;
        let failed = match self {
            Self::Database => {
                "The database could not be dropped. Check the connection and database permissions."
            }
            Self::Schema(_) => {
                "The schema could not be dropped. Check the connection and schema permissions."
            }
        };
        if let Self::Schema(schema) = self {
            let schemas = driver
                .get_schemas(&handle, database)
                .await
                .map_err(|_| failed)?
                .ok_or(SCHEMA_UNAVAILABLE)?;
            if schemas
                .iter()
                .filter(|name| name.as_str() == schema)
                .count()
                != 1
            {
                return Err(CHANGED.into());
            }
        }
        driver
            .execute_command(&handle, &command, input)
            .await
            .map_err(|_| failed)?;
        if matches!(self, Self::Database) {
            let mut session = live.lock().map_err(|_| DATABASE_UNAVAILABLE)?;
            remove_database(&mut session, target, database);
        }
        Ok(())
    }
}

fn remove_database(session: &mut LiveSession, target: &NativeQueryToolTarget, database: &str) {
    if session.generation != target.live_generation
        || session.connection.as_deref() != Some(target.current.connection_id.as_str())
        || session.database.as_deref() != Some(target.current.database.as_str())
    {
        return;
    }
    let fallback = datazen_ui_api::native_drop_database::resolve_fallback(
        &session.dashboard_databases,
        database,
        session.database.as_deref(),
    );
    session
        .dashboard_databases
        .retain(|known| known != database);
    if session.database.as_deref() == Some(database) {
        session.database = fallback.clone();
    }
    session.query_databases = session.query_databases.take().and_then(|mut context| {
        context.choices.retain(|known| known != database);
        if context.current.database == database {
            context.current.database = fallback?;
        }
        Some(context)
    });
}

/// Reuse the live fallback after the configured database was dropped.
/// A file location and a catalog namespace have different identities.
pub(super) fn reconnect_database(live: &LiveSession, id: &str, configured: &str) -> Option<String> {
    if live.connection.as_deref() != Some(id)
        || !live.is_open()
        || live.driver.as_ref()?.database_names_location()
        || live
            .dashboard_databases
            .iter()
            .any(|name| name == configured)
    {
        return None;
    }
    let current = live.database.as_ref()?;
    live.dashboard_databases
        .iter()
        .find(|name| *name == current)
        .cloned()
}

#[cfg(test)]
mod tests;
