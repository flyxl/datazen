//! Ordinary table structure and inbound reference reads.
use super::*;

/// One table's structure, four reads in one job (E1): the schema — columns,
/// indexes, foreign keys — and the DDL, over the live session the worker
/// owns. The same two driver calls the adapter's synchronous reads used to
/// make (N10), now on the runtime that owns the session's pool, so a
/// remote driver costs the frame loop one delivery, never a blocking read.
/// The schema lands in the shared cache the page turns already warm; the
/// DDL segment degrades to empty — the DDL view's own empty state —
/// because a driver without a DDL command is not a failed structure read.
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
    // The schema: the shared cache first, the driver on a miss — the same
    // miss path `read_table` warms beside every page read. The guard drops
    // before the match: the miss arm takes the lock again to insert.
    let cached = schemas.lock().expect("the schema lock").get(table).cloned();
    let schema = match cached {
        Some(schema) => schema,
        None => {
            let schema = driver
                .get_table_schema(&handle, table, &target.database, target.schema.as_deref())
                .await
                .map_err(|error| error.to_string())?;
            if schema.columns.is_empty() {
                // A schema with no columns is a table the catalog does not
                // have — the driver's honest answer for an unknown name.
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

/// One table's inbound references (E3): the shared scan over the live
/// session the worker owns — the same `list_inbound_foreign_keys` use case
/// T5 ran on the adapter's own connection, now on the runtime that owns
/// the session's pool, so the catalog walk never blocks the frame loop.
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
                // The worker's session holds for as long as the connection
                // does; nothing to lease.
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
        // The envelope requires a session label; the host's one session
        // is the live one.
        db_session_id: "live".into(),
        database: None,
        schema: None,
        table: table.to_owned(),
        qualified_table: None,
    };
    let catalog = datazen::services::referenced_by::list_inbound_foreign_keys(&source, &request)
        .await
        .map_err(|error| error.to_string())?;
    // Flatten the pairings: one row per (referencing column, referenced
    // column), the shape the UI's list and filters speak.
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
    // A failed index operation can reveal external DDL. Retry must
    // read the current catalog instead of reusing the page's schema.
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
