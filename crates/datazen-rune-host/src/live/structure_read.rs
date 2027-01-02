use super::*;

pub(super) async fn read_structure(
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    table: &str,
    generation: u32,
) -> Result<(TableStructure, Option<StructureFkSidecar>), String> {
    let (driver, handle, target, scope) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        let target = session.table_targets.resolve(table)?;
        let scope = session
            .table_targets
            .ordinary_structure_schema(table, &target)
            .zip(navigator_objects::attachment(&session))
            .map(
                |(schema, attachment)| datazen_ui_api::NativeForeignKeyActionsRequest {
                    generation,
                    target: datazen_ui_api::NativeStructureTarget {
                        connection: attachment.connection.clone(),
                        session: attachment.generation,
                        database: target.database.clone(),
                        schema,
                        table: table.to_owned(),
                    },
                    attachment,
                },
            );
        (
            session.driver.clone().expect("checked"),
            session.handle.clone().expect("checked"),
            target,
            scope,
        )
    };
    let cached = schemas.lock().expect("the schema lock").get(table).cloned();
    let schema = match cached {
        Some(schema) => schema,
        None => {
            let schema = driver
                .get_table_schema(&handle, table, &target.database, target.schema.as_deref())
                .await
                .map_err(|error| error.to_string())?;
            if schema.columns.is_empty() {
                return Err(format!("the catalog has no table '{table}'"));
            }
            schemas
                .lock()
                .expect("the schema lock")
                .insert(table.to_owned(), schema.clone());
            schema
        }
    };
    let ddl = structure_view::relation_ddl(driver.as_ref(), &handle, table, &target, "table").await;
    let (structure, actions) = structure_view::project(schema, ddl, scope.is_some());
    let fk_actions = scope.filter(|scope| {
        let Ok(current) = session.lock() else {
            return false;
        };
        navigator_objects::attachment(&current).as_ref() == Some(&scope.attachment)
            && current.table_targets.resolve(table).ok().as_ref() == Some(&target)
            && current
                .table_targets
                .ordinary_structure_schema(table, &target)
                .as_deref()
                == Some(scope.target.schema.as_str())
    });
    Ok((structure, fk_actions.map(|scope| (scope, actions))))
}

pub(super) async fn inbound_references(
    session: &Arc<Mutex<LiveSession>>,
    table: &str,
) -> Result<Vec<InboundRef>, String> {
    let (driver, handle, database) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        (
            session.driver.clone().expect("checked"),
            session.handle.clone().expect("checked"),
            session.database.clone().unwrap_or_default(),
        )
    };
    struct LiveNavigationSource {
        driver: Arc<dyn DatabaseDriver>,
        handle: ConnectionHandle,
        database: String,
    }

    #[async_trait::async_trait]
    impl datazen::services::ports::ForeignKeyNavigationSource for LiveNavigationSource {
        async fn bind_session(
            &self,
            _: &str,
        ) -> Result<
            datazen::services::ports::FkSessionBinding,
            datazen::services::ports::FkSessionError,
        > {
            Ok(datazen::services::ports::FkSessionBinding {
                driver: Arc::clone(&self.driver),
                handle: self.handle.clone(),
                database: Some(self.database.clone()),
                schema: None,
                guard: Box::new(()),
            })
        }
    }

    let source = LiveNavigationSource {
        driver,
        handle,
        database,
    };
    let request = datazen::services::referenced_by::ListInboundForeignKeysRequest {
        db_session_id: "live".into(),
        database: None,
        schema: None,
        table: table.to_owned(),
        qualified_table: None,
    };
    let catalog = datazen::services::referenced_by::list_inbound_foreign_keys(&source, &request)
        .await
        .map_err(|error| error.to_string())?;
    let mut refs = Vec::new();
    for reference in &catalog.references {
        for (column, referenced) in reference.columns.iter().zip(&reference.referenced_columns) {
            refs.push(InboundRef {
                table: reference.table.clone(),
                column: column.clone(),
                referenced_column: referenced.clone(),
                constraint: reference.constraint_name.clone(),
            });
        }
    }
    Ok(refs)
}

pub(super) fn apply_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_settings: &Arc<Mutex<serde_json::Value>>,
    worker_schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    index_attachment_revision: &Option<(String, u32, u64)>,
    latest_table_page: &mut Option<table_page_receipt::Receipt>,
    session: QueuedSqlAdmission,
    target: datazen_ui_api::NativeStructureTarget,
    revision: u64,
    change: column_change::Change,
    reply: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let safe = worker_settings
        .lock()
        .map_or(true, |settings| native_safe_mode(&settings));
    let attached = index_attachment_revision.as_ref()
        == Some(&(target.connection.clone(), target.session, revision));
    let refresh_index_metadata = attached
        && matches!(&change, column_change::Change::Index(..))
        && session.allows(worker_session);
    let result = if attached {
        match change {
            column_change::Change::Index(change, reviewed) => {
                runtime.block_on(index_change::apply(
                    worker_session,
                    &session,
                    worker_runtime,
                    &target,
                    revision,
                    change,
                    reviewed,
                    safe,
                ))
            }
            column_change::Change::Column(change) => runtime.block_on(column_change::apply(
                worker_session,
                &session,
                worker_runtime,
                &target,
                revision,
                change,
                safe,
            )),
        }
    } else {
        Err("The connection profile changed. Reopen the table and review the action.".into())
    };
    if result.is_ok() || refresh_index_metadata {
        if let Ok(mut schemas) = worker_schemas.lock() {
            schemas.remove(&target.table);
        }
    }
    if result.is_ok() {
        *latest_table_page = None;
    }
    let _ = reply.send(result);
}
