use std::sync::{Arc, Mutex};

use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DatabaseObject, ObjectKind};
use datazen_ui_api::native_navigator_objects::{Attachment, Operation, Reply, Request, Trigger};

use super::{LiveSession, QueuedSqlAdmission};

pub(super) const UNAVAILABLE: &str = "The trigger metadata worker is unavailable.";

pub(super) fn attachment(session: &LiveSession) -> Option<Attachment> {
    let driver = session.driver.as_ref()?;
    driver
        .schema_object_sql()?
        .list_objects_sql(ObjectKind::Trigger)?;
    let owner = QueuedSqlAdmission::snapshot(session)?;
    let connection = owner.connection.clone();
    let generation = owner.generation;
    let attachment_token = QueuedSqlAdmission::ExactSql(Some(owner))
        .attachment_digest(b"datazen-native-navigator-objects-v1")?;
    Some(Attachment {
        connection,
        generation,
        attachment_token,
        engine: driver.driver_type(),
    })
}

fn owner_for_request(
    session: &Mutex<LiveSession>,
    request: &Request,
) -> Option<(Arc<dyn DatabaseDriver>, ConnectionHandle)> {
    let session = session.lock().ok()?;
    if attachment(&session).as_ref() != Some(&request.attachment) {
        return None;
    }
    let database = match &request.operation {
        Operation::List { database } => database,
        Operation::Definition(target) => &target.database,
    };
    let current = session.database.as_ref() == Some(database);
    let listed = session
        .query_databases
        .as_ref()
        .is_some_and(|context| context.choices.contains(database));
    if !current && !listed {
        return None;
    }
    Some((session.driver.clone()?, session.handle.clone()?))
}

pub(super) async fn read(session: &Mutex<LiveSession>, request: Request) -> Result<Reply, String> {
    let (driver, handle) = owner_for_request(session, &request)
        .ok_or("The connection changed before the trigger metadata could be read.")?;
    match request.operation {
        Operation::List { database } => {
            let result = driver
                .execute_command(
                    &handle,
                    "list_objects",
                    serde_json::json!({ "kind": "trigger", "database": database }),
                )
                .await
                .map_err(|_| "Could not list triggers for this database.")?;
            let objects: Vec<DatabaseObject> = serde_json::from_value(
                result
                    .data
                    .get("objects")
                    .cloned()
                    .ok_or("The trigger list was missing.")?,
            )
            .map_err(|_| "The trigger metadata could not be read.")?;
            Ok(Reply::Objects(
                objects
                    .into_iter()
                    .filter(|object| object.kind == "trigger" && !object.name.trim().is_empty())
                    .map(|object| Trigger {
                        name: object.name,
                        schema: object.schema,
                        target_schema: object.target_schema,
                        target_name: object.target_name,
                    })
                    .collect(),
            ))
        }
        Operation::Definition(target) => {
            let trigger = target.trigger;
            let result = driver
                .execute_command(
                    &handle,
                    "get_object_ddl",
                    serde_json::json!({
                        "kind": "trigger",
                        "database": target.database,
                        "name": trigger.name,
                        "schema": trigger.schema,
                        "targetSchema": trigger.target_schema,
                        "targetName": trigger.target_name,
                    }),
                )
                .await
                .map_err(|_| "Could not read the definition for this trigger.")?;
            let ddl = result
                .data
                .get("ddl")
                .and_then(serde_json::Value::as_str)
                .filter(|ddl| !ddl.trim().is_empty())
                .ok_or("The trigger no longer has a definition.")?;
            Ok(Reply::Definition(ddl.to_owned()))
        }
    }
}
