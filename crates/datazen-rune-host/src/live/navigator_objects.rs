use std::sync::{Arc, Mutex};

use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DatabaseObject, ObjectKind as DriverKind,
};
use datazen_ui_api::native_navigator_objects::{
    Attachment, Operation, Reply, Request, SchemaObject,
};
use datazen_ui_api::ObjectKind;

use super::{LiveSession, QueuedSqlAdmission, QueuedSqlOwner};

pub(super) const UNAVAILABLE: &str = "The Navigator worker is unavailable.";
const CHANGED: &str = "The connection changed before the Navigator request could run.";
const OBJECT_KINDS: [ObjectKind; 4] = [
    ObjectKind::Function,
    ObjectKind::Procedure,
    ObjectKind::Trigger,
    ObjectKind::Sequence,
];

fn driver_kind(kind: ObjectKind) -> DriverKind {
    match kind {
        ObjectKind::Function => DriverKind::Function,
        ObjectKind::Procedure => DriverKind::Procedure,
        ObjectKind::Trigger => DriverKind::Trigger,
        ObjectKind::Sequence => DriverKind::Sequence,
        ObjectKind::Type => DriverKind::Type,
    }
}

pub(super) fn attachment(session: &LiveSession) -> Option<Attachment> {
    let driver = session.driver.as_ref()?;
    let handle = session.handle.as_ref()?;
    let definitions = driver.command_definitions();
    let has = |id: &str| definitions.iter().any(|command| command.id == id);
    let database_counts = session.kv.is_some() && has("db_sizes");
    let batch_export = QueuedSqlAdmission::snapshot(session).is_some();
    let server_status = has("server_status_snapshot");
    let process_list = has("list_processes");
    let terminate_process = process_list && !session.read_only && has("kill_process");
    let mut object_databases = Vec::new();
    let mut object_kinds = Vec::new();
    if let Some(provider) = driver.schema_object_sql() {
        object_kinds.extend(
            OBJECT_KINDS
                .into_iter()
                .filter(|kind| provider.list_objects_sql(driver_kind(*kind)).is_some()),
        );
        object_databases.extend(session.database.iter().cloned());
        if provider.supports_cross_database_objects() {
            if let Some(context) = &session.query_databases {
                object_databases.extend(context.choices.iter().cloned());
                object_databases.sort();
                object_databases.dedup();
            }
        }
    }
    if object_kinds.is_empty()
        && !database_counts
        && !server_status
        && !process_list
        && !batch_export
    {
        return None;
    }
    let connection = session.connection.clone()?;
    let owner = QueuedSqlOwner {
        connection: connection.clone(),
        generation: session.generation,
        handle_id: handle.id.clone(),
        pool_id: handle.pool_id.clone(),
    };
    let attachment_token = QueuedSqlAdmission::ExactSql(Some(owner))
        .attachment_digest(b"datazen-native-navigator-objects-v1")?;
    Some(Attachment {
        connection,
        generation: session.generation,
        attachment_token,
        engine: driver.driver_type(),
        default_database: session.database.clone(),
        object_kinds,
        object_databases,
        database_counts,
        batch_export,
        server_status,
        process_list,
        terminate_process,
    })
}

fn owner_for_request(
    session: &Mutex<LiveSession>,
    request: &Request,
) -> Option<(Arc<dyn DatabaseDriver>, ConnectionHandle)> {
    let session = session.lock().ok()?;
    let attachment = attachment(&session)?;
    if attachment != request.attachment {
        return None;
    }
    let owns_objects = |database: &str, kind| {
        attachment.object_kinds.contains(&kind)
            && attachment
                .object_databases
                .iter()
                .any(|name| name == database)
    };
    let allowed = match &request.operation {
        Operation::List { database, kind } => owns_objects(database, *kind),
        Operation::Definition(target) => owns_objects(&target.database, target.object.kind),
        Operation::DatabaseCounts => attachment.database_counts,
        Operation::ServerStatus => attachment.server_status,
        Operation::ProcessList => attachment.process_list,
        Operation::TerminateProcess { pid } => attachment.terminate_process && *pid > 0,
    };
    if !allowed {
        return None;
    }
    Some((session.driver.clone()?, session.handle.clone()?))
}

async fn command(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    name: &str,
    input: serde_json::Value,
    access: CommandAccessLevel,
) -> Result<serde_json::Value, String> {
    let definition = driver
        .command_definitions()
        .into_iter()
        .find(|item| item.id == name)
        .ok_or_else(|| "This operation is unavailable on the connection.".to_owned())?;
    validate_command_input(&definition, &input)?;
    check_command_access(&definition, access)?;
    driver
        .execute_command(handle, name, input)
        .await
        .map(|result| result.data)
        .map_err(|_| "The driver could not complete the Navigator request.".to_owned())
}

pub(super) async fn read(session: &Mutex<LiveSession>, request: Request) -> Result<Reply, String> {
    use serde_json::json;
    let (driver, handle) = owner_for_request(session, &request).ok_or(CHANGED)?;
    let read_command = |name, input| {
        command(
            driver.as_ref(),
            &handle,
            name,
            input,
            CommandAccessLevel::Read,
        )
    };
    match request.operation {
        Operation::List { database, kind } => {
            let result = read_command(
                "list_objects",
                json!({ "kind": kind.as_str(), "database": database }),
            )
            .await?;
            let objects: Vec<DatabaseObject> = serde_json::from_value(
                result
                    .get("objects")
                    .cloned()
                    .ok_or("The object list was missing.")?,
            )
            .map_err(|_| "The object metadata could not be read.")?;
            Ok(Reply::Objects(
                objects
                    .into_iter()
                    .filter(|object| object.kind == kind.as_str() && !object.name.trim().is_empty())
                    .map(|object| SchemaObject {
                        kind,
                        name: object.name,
                        schema: object.schema,
                        signature: object.signature,
                        target_schema: object.target_schema,
                        target_name: object.target_name,
                    })
                    .collect(),
            ))
        }
        Operation::Definition(target) => {
            let object = target.object;
            let mut input = json!({ "kind": object.kind.as_str(), "database": target.database, "name": object.name });
            for (key, value) in [
                ("schema", object.schema),
                ("signature", object.signature),
                ("targetSchema", object.target_schema),
                ("targetName", object.target_name),
            ] {
                if let Some(value) = value {
                    input[key] = json!(value);
                }
            }
            let result = read_command("get_object_ddl", input).await?;
            let ddl = result
                .get("ddl")
                .and_then(serde_json::Value::as_str)
                .filter(|ddl| !ddl.trim().is_empty())
                .ok_or("The database object no longer has a definition.")?;
            Ok(Reply::Definition(ddl.to_owned()))
        }
        Operation::DatabaseCounts => {
            let result = read_command("db_sizes", json!({})).await?;
            let rows = result
                .as_array()
                .ok_or("The key counts could not be read.")?;
            let counts = rows
                .iter()
                .filter_map(|row| {
                    Some((
                        u32::try_from(row["db"].as_u64()?).ok()?,
                        usize::try_from(row["keys"].as_u64()?).ok()?,
                    ))
                })
                .collect();
            Ok(Reply::DatabaseCounts(counts))
        }
        Operation::ServerStatus => read_command("server_status_snapshot", json!({}))
            .await
            .map(Reply::ServerStatus),
        Operation::ProcessList => read_command("list_processes", json!({}))
            .await
            .map(Reply::ProcessList),
        Operation::TerminateProcess { pid } => {
            let result = command(
                driver.as_ref(),
                &handle,
                "kill_process",
                json!({ "pid": pid, "force": true }),
                CommandAccessLevel::HighRisk,
            )
            .await?;
            if result["ok"].as_bool() != Some(true) {
                return Err("The server did not terminate the selected process.".into());
            }
            Ok(Reply::ProcessTerminated)
        }
    }
}
