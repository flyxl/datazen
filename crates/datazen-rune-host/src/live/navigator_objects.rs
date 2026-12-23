use std::sync::{Arc, Mutex};

use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DatabaseObject, ObjectKind as DriverKind,
};
use datazen_ui_api::native_navigator_objects::{
    Attachment, Operation, Reply, Request, SchemaObject,
};
use datazen_ui_api::ObjectKind;

use super::{bound_structure, navigator_values, LiveSession, QueuedSqlAdmission, QueuedSqlOwner};

pub(super) const UNAVAILABLE: &str = "The Navigator worker is unavailable.";
const CHANGED: &str = "The connection changed before the Navigator request could run.";
const OBJECT_KINDS: [ObjectKind; 5] = [
    ObjectKind::Function,
    ObjectKind::Procedure,
    ObjectKind::Trigger,
    ObjectKind::Sequence,
    ObjectKind::Type,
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
    let document_reads = has("find_documents");
    let process_list = has("list_processes");
    let terminate_process = process_list && !session.read_only && has("kill_process");
    let mut privileges = false;
    let mut object_databases = Vec::new();
    let mut object_kinds = Vec::new();
    if let Some(provider) = driver.schema_object_sql() {
        privileges = session.database.is_some()
            && has("list_privileges")
            && provider.list_privileges_sql().is_some();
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
        && !privileges
        && !server_status
        && !document_reads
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
    let grant_options = if privileges && !session.read_only {
        definitions
            .iter()
            .find(|definition| definition.id == "grant_privileges")
            .and_then(|definition| {
                definition.input_schema["x-datazen"]["privilegeGroups"].as_array()
            })
            .into_iter()
            .flatten()
            .filter_map(|group| {
                let privileges: Vec<_> = group["privileges"]
                    .as_array()?
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_owned))
                    .collect();
                if privileges.is_empty() {
                    return None;
                }
                Some(datazen_ui_api::native_navigator_objects::PrivilegeGroup {
                    label: group["label"].as_str().unwrap_or_default().to_owned(),
                    privileges,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let revoke_table_privilege = privileges && !session.read_only && has("revoke_table_privilege");
    let drop_privilege_role = privileges
        && !session.read_only
        && definitions.iter().any(|definition| {
            definition.id == "drop_user"
                && definition.input_schema["x-datazen"]["roleDropReassignsOwnership"].as_bool()
                    == Some(true)
        });
    Some(Attachment {
        connection,
        generation: session.generation,
        attachment_token,
        engine: driver.driver_type(),
        quote_char: driver.quote_char(),
        default_database: session.database.clone(),
        object_kinds,
        object_databases,
        database_counts,
        relation_reads: batch_export,
        batch_export,
        sqlite_csv_import: !session.read_only && session.sqlite_backup_identity.is_some(),
        server_status,
        process_list,
        terminate_process,
        privileges,
        grant_options,
        revoke_table_privilege,
        drop_privilege_role,
        document_reads,
        document_writes: document_reads && !session.read_only && has("mutate_document"),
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
        Operation::RelationSchema(target)
        | Operation::RelationDdl(target)
        | Operation::SearchValues { target, .. } => {
            attachment.relation_reads && bound_structure::resolve(target, &session).is_some()
        }
        Operation::DatabaseCounts => attachment.database_counts,
        Operation::Privileges { database } => {
            attachment.privileges
                && attachment.default_database.as_deref() == Some(database.as_str())
        }
        Operation::GrantPrivileges {
            database,
            username,
            privileges,
            grant_option,
        } => {
            let supports_grant_option = session.driver.as_ref().is_some_and(|driver| {
                driver.command_definitions().into_iter().any(|definition| {
                    definition.id == "grant_privileges"
                        && definition.input_schema["properties"]["grantOption"]["type"].as_str()
                            == Some("boolean")
                })
            });
            attachment.privileges
                && !session.read_only
                && (!grant_option || supports_grant_option)
                && attachment.default_database.as_deref() == Some(database.as_str())
                && !username.trim().is_empty()
                && !privileges.is_empty()
                && privileges.iter().all(|privilege| {
                    attachment
                        .grant_privileges()
                        .any(|allowed| allowed == privilege)
                })
        }
        Operation::RevokeTablePrivilege { database, grant } => {
            attachment.revoke_table_privilege
                && attachment.default_database.as_deref() == Some(database.as_str())
                && grant
                    .object_schema
                    .as_deref()
                    .is_some_and(|schema| !schema.is_empty() && schema != "*")
                && !grant.object_name.is_empty()
                && grant.object_name != "*"
        }
        Operation::DropPrivilegeRole { database, username } => {
            attachment.drop_privilege_role
                && attachment.default_database.as_deref() == Some(database.as_str())
                && !username.trim().is_empty()
        }
        Operation::FindDocuments {
            database,
            collection,
            ..
        } => {
            let relation = datazen_ui_api::native_batch_export::Relation {
                schema: database.clone(),
                name: collection.clone(),
            };
            attachment.document_reads
                && session
                    .table_targets
                    .export_relation(database, &relation)
                    .is_some()
        }
        Operation::MutateDocument {
            database,
            collection,
            ..
        } => {
            let relation = datazen_ui_api::native_batch_export::Relation {
                schema: database.clone(),
                name: collection.clone(),
            };
            attachment.document_writes
                && session
                    .table_targets
                    .export_relation(database, &relation)
                    .is_some()
        }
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
        Operation::RelationSchema(target) => {
            let relation = {
                let live = session.lock().map_err(|_| CHANGED)?;
                bound_structure::resolve(&target, &live).ok_or(CHANGED)?
            };
            let schema = driver
                .get_table_schema(
                    &handle,
                    &target.table,
                    &relation.database,
                    relation.schema.as_deref(),
                )
                .await
                .map_err(|_| "The selected relation's metadata could not be read.")?;
            ensure_current(session, &request.attachment, &target)?;
            let columns = schema
                .columns
                .into_iter()
                .map(|column| datazen_ui_api::types::ColumnSchema {
                    name: column.name,
                    data_type: column.data_type,
                    nullable: column.nullable,
                    default_value: column.default_value,
                    is_primary_key: Some(column.is_primary_key),
                    is_auto_increment: Some(column.is_auto_increment),
                    comment: column.comment,
                })
                .collect();
            Ok(Reply::RelationSchema(datazen_ui_api::TableSchema {
                table_name: target.table,
                columns,
                primary_keys: schema.primary_keys,
                ..Default::default()
            }))
        }
        Operation::RelationDdl(target) => {
            let (relation, kind) = {
                let live = session.lock().map_err(|_| CHANGED)?;
                let relation = bound_structure::resolve(&target, &live).ok_or(CHANGED)?;
                let kind = if bound_structure::is_view(&target, &live) {
                    "view"
                } else {
                    "table"
                };
                (relation, kind)
            };
            let mut input = json!({
                "kind": kind, "name": target.table, "database": relation.database,
            });
            if let Some(schema) = relation.schema {
                input["schema"] = json!(schema);
            }
            let result = read_command("get_object_ddl", input).await?;
            ensure_current(session, &request.attachment, &target)?;
            let ddl = result["ddl"]
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .ok_or("The selected relation has no definition.")?;
            Ok(Reply::Definition(ddl.to_owned()))
        }
        Operation::SearchValues {
            target,
            mode,
            value,
            cell_types,
        } => {
            let relation = {
                let live = session.lock().map_err(|_| CHANGED)?;
                let relation = bound_structure::resolve(&target, &live).ok_or(CHANGED)?;
                if bound_structure::is_view(&target, &live) {
                    return Err(CHANGED.into());
                }
                relation
            };
            let result = navigator_values::search(
                driver.as_ref(),
                &handle,
                &target.table,
                &relation,
                mode,
                &value,
                &cell_types,
            )
            .await?;
            ensure_current(session, &request.attachment, &target)?;
            Ok(result)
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
        Operation::Privileges { .. } => {
            let result = read_command("list_privileges", json!({})).await?;
            let grants = result
                .get("grants")
                .ok_or("The privilege catalog was missing.")?;
            serde_json::from_value(grants.clone())
                .map(Reply::Privileges)
                .map_err(|_| "The privilege catalog could not be read.".into())
        }
        Operation::GrantPrivileges {
            database,
            username,
            privileges,
            grant_option,
        } => {
            let supports_grant_option =
                driver.command_definitions().into_iter().any(|definition| {
                    definition.id == "grant_privileges"
                        && definition.input_schema["properties"]["grantOption"]["type"].as_str()
                            == Some("boolean")
                });
            if grant_option && !supports_grant_option {
                return Err(
                    "This driver does not support granting privileges with grant option.".into(),
                );
            }
            let mut input =
                json!({ "database": database, "username": username, "privileges": privileges });
            if supports_grant_option {
                input["grantOption"] = json!(grant_option);
            }
            command(
                driver.as_ref(),
                &handle,
                "grant_privileges",
                input,
                CommandAccessLevel::HighRisk,
            )
            .await?;
            Ok(Reply::PrivilegesGranted)
        }
        Operation::RevokeTablePrivilege { grant, .. } => {
            command(
                driver.as_ref(),
                &handle,
                "revoke_table_privilege",
                json!({
                    "username": grant.grantee, "schema": grant.object_schema,
                    "table": grant.object_name, "privilege": grant.privilege
                }),
                CommandAccessLevel::HighRisk,
            )
            .await?;
            Ok(Reply::PrivilegeRevoked)
        }
        Operation::DropPrivilegeRole { username, .. } => {
            command(
                driver.as_ref(),
                &handle,
                "drop_user",
                json!({ "username": username }),
                CommandAccessLevel::HighRisk,
            )
            .await?;
            Ok(Reply::PrivilegeRoleDropped)
        }
        Operation::FindDocuments {
            database,
            collection,
            filter,
            pipeline,
            limit,
        } => {
            let mut input = json!({ "database": database, "collection": collection, "filter": filter, "limit": limit });
            if let Some(pipeline) = pipeline {
                input["pipeline"] = json!(pipeline);
            }
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(15),
                read_command("find_documents", input),
            )
            .await
            .map_err(|_| "The document read timed out.")??;
            let columns = serde_json::from_value(result["columns"].clone())
                .map_err(|_| "The driver returned invalid document columns.")?;
            let rows = serde_json::from_value(result["rows"].clone())
                .map_err(|_| "The driver returned invalid document rows.")?;
            Ok(Reply::Documents { columns, rows })
        }
        Operation::MutateDocument {
            database,
            collection,
            change,
        } => {
            use datazen_ui_api::native_navigator_objects::DocumentChange;
            let input = match change {
                DocumentChange::Insert(document) => {
                    json!({"action":"insert", "database":database, "collection":collection, "document":document})
                }
                DocumentChange::Update { id, fields } => {
                    json!({"action":"update", "database":database, "collection":collection, "id":id, "document":fields})
                }
                DocumentChange::Delete { id } => {
                    json!({"action":"delete", "database":database, "collection":collection, "id":id})
                }
            };
            command(
                driver.as_ref(),
                &handle,
                "mutate_document",
                input,
                CommandAccessLevel::HighRisk,
            )
            .await?;
            Ok(Reply::DocumentChanged)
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

fn ensure_current(
    session: &Mutex<LiveSession>,
    expected: &Attachment,
    target: &datazen_ui_api::NativeStructureTarget,
) -> Result<(), String> {
    let live = session.lock().map_err(|_| CHANGED)?;
    if attachment(&live).as_ref() == Some(expected)
        && bound_structure::resolve(target, &live).is_some()
    {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}
