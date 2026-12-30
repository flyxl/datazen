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
mod tests {
    use super::*;
    use datazen_driver_api::{
        execute_command_definition,
        mock_driver::{MockDriver, MockDriverOptions},
    };
    use datazen_ui_api::{NativeQueryDatabase, QueryDatabaseContext};

    fn fixture() -> (Mutex<LiveSession>, NativeQueryToolTarget) {
        let mut database = execute_command_definition();
        database.id = "drop_database".into();
        database.metadata.ui = true;
        database.input_schema = json!({"type":"object","required":["name"],
            "properties":{"name":{"type":"string"}},"additionalProperties":false});
        let mut schema = database.clone();
        schema.id = "drop_schema".into();
        schema.input_schema["properties"]["database"] = json!({"type":"string"});
        schema.input_schema["properties"]["cascade"] = json!({"type":"boolean"});
        let driver = MockDriver::new(
            "example",
            MockDriverOptions {
                extra_commands: vec![database, schema],
                ..Default::default()
            },
        );
        let current = NativeQueryDatabase {
            connection_id: "conn".into(),
            database: "active".into(),
        };
        let choices = vec!["active".into(), "other".into()];
        let live = LiveSession {
            driver: Some(driver),
            handle: Some(ConnectionHandle {
                id: "h".into(),
                pool_id: "first".into(),
            }),
            connection: Some(current.connection_id.clone()),
            database: Some(current.database.clone()),
            dashboard_databases: choices.clone(),
            query_databases: Some(QueryDatabaseContext {
                current: current.clone(),
                choices,
            }),
            ..Default::default()
        };
        let target = NativeQueryToolTarget {
            live_generation: live.generation,
            current,
            engine: "example".into(),
            connection_read_only: false,
        };
        (Mutex::new(live), target)
    }

    #[test]
    fn schema_and_database_bind_distinct_commands_and_inputs() {
        let (live, target) = fixture();
        let owner = QueuedSqlAdmission::capture(&live);
        let database = DropObject::Database
            .prepare(&live, &target, "other", Some(&owner))
            .unwrap();
        assert_eq!(database.command, "drop_database");
        assert_eq!(database.input, json!({"name":"other"}));
        let schema = DropObject::Schema("sales")
            .prepare(&live, &target, "other", Some(&owner))
            .unwrap();
        assert_eq!(schema.command, "drop_schema");
        assert_eq!(
            schema.input,
            json!({"name":"sales","database":"other","cascade":true})
        );
        for name in ["", "  ", "information_schema", "pg_temp"] {
            assert!(!DropObject::Schema(name).available(&live, &target, "other"));
        }
    }

    #[test]
    fn both_drops_reject_unknown_databases_read_only_and_replaced_pools() {
        let (live, mut target) = fixture();
        for action in [DropObject::Database, DropObject::Schema("sales")] {
            assert!(!action.available(&live, &target, "missing"));
            target.connection_read_only = true;
            assert!(!action.available(&live, &target, "other"));
            target.connection_read_only = false;
            live.lock().unwrap().read_only = true;
            assert!(!action.available(&live, &target, "other"));
            live.lock().unwrap().read_only = false;
            let owner = QueuedSqlAdmission::capture(&live);
            live.lock()
                .unwrap()
                .handle
                .as_mut()
                .unwrap()
                .pool_id
                .push('x');
            assert!(action.available(&live, &target, "other"));
            assert!(matches!(
                action.prepare(&live, &target, "other", Some(&owner)),
                Err(CHANGED)
            ));
        }
    }

    #[test]
    fn only_the_originating_session_follows_the_catalog_fallback() {
        let (live, mut target) = fixture();
        let mut session = live.lock().unwrap();
        target.live_generation += 1;
        remove_database(&mut session, &target, "active");
        assert_eq!(session.dashboard_databases, ["active", "other"]);
        target.live_generation -= 1;
        remove_database(&mut session, &target, "active");
        assert_eq!(session.database.as_deref(), Some("other"));
        let context = session.query_databases.as_ref().unwrap();
        assert_eq!(context.current.database, "other");
        assert_eq!(context.choices, ["other"]);
        assert_eq!(
            reconnect_database(&session, "conn", "active").as_deref(),
            Some("other")
        );
        target.current.database = "other".into();
        remove_database(&mut session, &target, "other");
        assert!(session.database.is_none() && session.query_databases.is_none());
    }
}
