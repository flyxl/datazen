//! Review and execute an additive table change on the live database.
use super::{live_query_command, LiveSession, QueuedSqlAdmission, RuntimeConnectionUseCases};
use super::{ConnectionId, Counter, ExecutionTarget};
use datazen::execution::application::ConnectionUseCases;
use datazen::connection::domain::NamespaceTarget;
use datazen::execution::{
    application::requests::{
        CloseMode, CloseSessionRequest, CommandCall, ExecuteAtTargetRequest,
        ExecuteInSessionRequest, OpenSessionRequest,
    },
    IdempotentOperation,
};
use datazen_driver_api::{BackupDialect, LegacyBackupDialect};
use datazen_driver_api::{
    PlanStatement, StatementRisk, StructureChangeMode, StructureChangeRequest,
    StructureColumnDraft, StructureIndexDraft,
};
use datazen_ui_api::native_create_table::{Preview, Request, Setup};
use std::sync::{Arc, Mutex};

const STALE: &str = "The connection or database changed. Open the table editor again.";

fn live_target(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    target: &datazen_ui_api::NativeQueryToolTarget,
) -> Result<
    (
        Arc<dyn datazen_driver_api::DatabaseDriver>,
        datazen_driver_api::ConnectionHandle,
    ),
    String,
> {
    if !admission.allows(live) {
        return Err(STALE.into());
    }
    {
        let state = live.lock().map_err(|_| STALE)?;
        if state.generation != target.live_generation
            || state.connection.as_deref() != Some(&target.current.connection_id)
            || state.database.as_deref() != Some(&target.current.database)
            || state.read_only
        {
            return Err(STALE.into());
        }
        let driver = state.driver.clone().ok_or(STALE)?;
        if driver.driver_type() != target.engine {
            return Err(STALE.into());
        }
        Ok((driver, state.handle.clone().ok_or(STALE)?))
    }
}
pub(super) async fn describe(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    target: datazen_ui_api::NativeQueryToolTarget,
) -> Result<Setup, String> {
    let (driver, handle) = live_target(live, admission, &target)?;
    let caps = driver
        .structure_capabilities(&handle)
        .await
        .map_err(|_| "The driver capabilities could not be read.")?;
    if !caps.create_table {
        return Err("This driver does not support creating a table.".into());
    }
    let schemas = driver
        .get_schemas(&handle, &target.current.database)
        .await
        .map_err(|_| "The database schemas could not be read.")?;
    if !admission.allows(live) {
        return Err(STALE.into());
    }
    Ok(Setup {
        schemas: schemas.unwrap_or_default(),
        primary_key: caps.alter_primary_key,
        unique: caps.create_index
            && driver.ddl_atomicity() == datazen_driver_api::DdlAtomicity::Transactional,
        index_methods: if caps.index_type {
            caps.index_methods
        } else {
            Vec::new()
        },
        comment: caps.comment,
    })
}

pub(super) async fn preview(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    request: Request,
) -> Result<Preview, String> {
    let target = &request.target;
    let (driver, handle) = live_target(live, admission, target)?;
    let capabilities = driver
        .structure_capabilities(&handle)
        .await
        .map_err(|_| "The driver capabilities could not be read.")?;
    if !capabilities.create_table {
        return Err("This driver does not support creating a table.".into());
    }
    let schemas = driver
        .get_schemas(&handle, &target.current.database)
        .await
        .map_err(|_| "The database schemas could not be read.")?;
    match (schemas, &request.schema) {
        (Some(schemas), Some(schema)) if schemas.contains(schema) => {}
        (None, None) => {}
        _ => return Err("Select an existing schema in the target database.".into()),
    }
    let table = request.table.trim();
    let valid_name = |name: &str| !name.is_empty() && !name.chars().any(char::is_control);
    let mut names = std::collections::BTreeSet::new();
    if !valid_name(table)
        || request.columns.is_empty()
        || request.columns.iter().any(|column| {
            !valid_name(column.name.trim())
                || column.data_type.trim().is_empty()
                || !names.insert(column.name.trim().to_owned())
        })
    {
        return Err("Enter a table name and distinct named columns with types.".into());
    }
    let mut index_names = std::collections::BTreeSet::new();
    if request.indexes.iter().any(|index| {
        !capabilities.create_index
            || !valid_name(index.name.trim())
            || !index_names.insert(index.name.trim())
            || index.columns.is_empty()
            || index.columns.iter().any(|column| !names.contains(column))
            || index
                .columns
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != index.columns.len()
    }) {
        return Err("Use distinct index names and existing, non-repeated columns.".into());
    }
    let plan = driver
        .plan_structure_changes(
            &handle,
            &StructureChangeRequest {
                mode: StructureChangeMode::Create,
                schema: request.schema,
                table: table.to_owned(),
                original_columns: Vec::new(),
                current_columns: request
                    .columns
                    .into_iter()
                    .enumerate()
                    .map(|(index, column)| StructureColumnDraft {
                        id: index.to_string(),
                        name: column.name.trim().to_owned(),
                        data_type: column.data_type,
                        nullable: column.nullable,
                        default_value: column.default_value,
                        comment: column.comment,
                        is_primary_key: column.primary_key,
                        is_auto_increment: column.auto_increment,
                        is_unique: column.unique,
                    })
                    .collect(),
                original_indexes: Vec::new(),
                current_indexes: request
                    .indexes
                    .into_iter()
                    .enumerate()
                    .map(|(index, draft)| StructureIndexDraft {
                        id: index.to_string(),
                        name: draft.name.trim().to_owned(),
                        columns: draft.columns,
                        is_unique: draft.unique,
                        is_primary: false,
                        index_type: draft.method.unwrap_or_default(),
                        include_columns: Vec::new(),
                        filter: None,
                        comment: None,
                    })
                    .collect(),
            },
        )
        .await
        .map_err(|_| "The driver could not plan the new table.")?;
    if !admission.allows(live) {
        return Err(STALE.into());
    }
    if plan.statements.is_empty()
        || plan
            .statements
            .iter()
            .any(|s| s.risk != StatementRisk::Additive)
    {
        return Err("The driver did not produce an additive create-table plan.".into());
    }
    Ok(plan)
}

pub(super) async fn submit(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    runtime: &RuntimeConnectionUseCases,
    request: Request,
    reviewed: Preview,
    revision: u64,
) -> Result<(), String> {
    let target = request.target.clone();
    let plan = preview(live, admission, request).await?;
    // Review identity is the ordered SQL, risk and warnings. Driver summaries
    // are explanatory text, not an executable part of the plan.
    if plan.warnings != reviewed.warnings
        || plan.statements.len() != reviewed.statements.len()
        || plan
            .statements
            .iter()
            .zip(&reviewed.statements)
            .any(|(fresh, shown)| fresh.sql != shown.sql || fresh.risk != shown.risk)
    {
        return Err("The table plan changed. Review the SQL again.".into());
    }
    let (driver, _) = live_target(live, admission, &target)?;
    let dialect = LegacyBackupDialect::new(driver.as_ref());
    if plan
        .statements
        .iter()
        .any(|statement| dialect.split_restore_sql(&statement.sql).len() != 1)
    {
        return Err("The create-table plan contains an invalid statement.".into());
    }
    if plan.statements.len() > 1 {
        if driver.ddl_atomicity() != datazen_driver_api::DdlAtomicity::Transactional {
            return Err("This driver cannot create the table and indexes atomically.".into());
        }
        return submit_transaction(
            runtime,
            live,
            admission,
            ExecutionTarget::new(
                ConnectionId::new(target.current.connection_id),
                NamespaceTarget::new(Some(target.current.database), None, None, Vec::new()),
            ),
            "createTable",
            revision,
            &plan.statements,
        )
        .await;
    }
    let [statement] = plan.statements.as_slice() else {
        return Err("The table plan is empty.".into());
    };
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::ExecuteAtTarget, None)
        .await
        .map_err(|_| "The table change could not be submitted.")?;
    if !admission.allows(live) {
        return Err(STALE.into());
    }
    let receipt = runtime
        .execute_at_target(
            context,
            ExecuteAtTargetRequest {
                target: ExecutionTarget::new(
                    ConnectionId::new(target.current.connection_id),
                    NamespaceTarget::new(Some(target.current.database), None, None, Vec::new()),
                ),
                expected_config_revision: Counter::new(revision),
                call: CommandCall {
                    command: "execute".into(),
                    input: serde_json::json!({ "sql": statement.sql }),
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await
        .map_err(|_| "The table change could not be submitted.")?;
    live_query_command::capture(
        runtime,
        &receipt.execution_id,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
        |_| Ok(()),
    )
    .await
    .map(|_| ())
    .map_err(|_| {
        "The driver could not create the table. Check the name and column definitions.".into()
    })
}

pub(super) async fn submit_transaction(
    runtime: &RuntimeConnectionUseCases,
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    target: ExecutionTarget,
    purpose: &str,
    revision: u64,
    statements: &[PlanStatement],
) -> Result<(), String> {
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::OpenSession, None)
        .await
        .map_err(|_| "The table transaction could not be opened.")?;
    let receipt = runtime
        .open_session(
            context,
            OpenSessionRequest::new(
                target,
                datazen::shared::context::OwnerRef::ClientSession {
                    client_instance_id: context.client_instance_id.clone(),
                    purpose: purpose.into(),
                },
                token.idempotency_key,
            ),
        )
        .await
        .map_err(|_| "The table transaction could not be opened.")?;
    let handle = receipt.session.handle;
    let result = async {
        if receipt.session.config_revision != Counter::new(revision) || !admission.allows(live) {
            return Err(STALE);
        }
        // Materialize the runtime resource before its transaction state is read.
        execute_on_session(runtime, &handle, "query", "SELECT 1").await?;
        execute_on_session(runtime, &handle, "execute", "BEGIN")
            .await
            .map_err(|_| "The table transaction could not begin.")?;
        for statement in statements {
            if !admission.allows(live) {
                return Err(STALE);
            }
            execute_on_session(runtime, &handle, "execute", &statement.sql).await?;
        }
        execute_on_session(runtime, &handle, "execute", "COMMIT")
            .await
            .map_err(|_| {
                "The table transaction outcome could not be verified. Inspect the database."
            })
    }
    .await;
    let close = runtime
        .close_session(
            context,
            CloseSessionRequest::new(handle, CloseMode::RollbackAndClose),
        )
        .await;
    if result.is_err()
        && !close.is_ok_and(|receipt| {
            receipt.resource_release == datazen::execution::domain::ResourceRelease::Confirmed
        })
    {
        return Err(
            "The table transaction outcome could not be verified. Inspect the database.".into(),
        );
    }
    result.map_err(str::to_owned)
}

async fn execute_on_session(
    runtime: &RuntimeConnectionUseCases,
    handle: &datazen::execution::SessionHandle,
    command: &str,
    sql: &str,
) -> Result<(), &'static str> {
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::ExecuteInSession, Some(handle))
        .await
        .map_err(|_| "A table statement could not be submitted.")?;
    let receipt = runtime
        .execute_in_session(
            context,
            ExecuteInSessionRequest::new(
                handle.clone(),
                CommandCall::new(command, serde_json::json!({ "sql": sql })),
                token.idempotency_key,
            ),
        )
        .await
        .map_err(|_| "A table statement could not be submitted.")?;
    live_query_command::capture(
        runtime,
        &receipt.execution_id,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
        |_| Ok(()),
    )
    .await
    .map(|_| ())
    .map_err(|_| "The database rejected a structure statement.")
}
