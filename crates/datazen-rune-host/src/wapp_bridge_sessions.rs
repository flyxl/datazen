//! Stateful Wapp session bridge for the native host.
//!
//! Session identifiers and runtime handles stay in this worker. Opening a
//! database session always waits for a page-scoped host approval first.

use super::{
    NativeWappBridgeDependencies, NativeWappBridgeOutput, PendingSessionApproval, WappPageIdentity,
};
use datazen::{
    execution::{
        application::{
            idempotency::IdempotentOperation,
            requests::{
                CloseMode, CloseSessionRequest, CommandCall, ExecuteInSessionRequest,
                OpenSessionRequest,
            },
            ConnectionUseCases,
        },
        target::{ExecutionTarget, NamespaceTarget},
        ResourceRelease,
    },
    mcp::application::session::{sanitize_ttl, McpSessionRegistry},
    shared::{
        context::{OwnerRef, RequestContext},
        id::{ClientInstanceId, Counter, ExecutionId, RequestId},
    },
    workspace_apps::{manager::WappManager, Permission},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

#[path = "wapp_bridge_receipt.rs"]
mod receipt;
use receipt::{
    result_columns, result_rows, serialized_size, MAX_RECEIPT_BYTES, RECEIPT_METADATA_RESERVE,
};

const INSTANCE_TTL: Duration = Duration::from_secs(3600);
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_INSTANCES: usize = 128;
const MAX_SESSIONS_PER_INSTANCE: usize = 8;
const MAX_EXECUTIONS_PER_INSTANCE: usize = 1024;

struct Instance {
    wapp_id: String,
    context: RequestContext,
    expires: Instant,
    ended: bool,
    sessions: McpSessionRegistry,
    executions: HashMap<String, String>,
    active: HashSet<String>,
}

impl Instance {
    fn check(&self) -> Result<(), String> {
        if self.ended || Instant::now() >= self.expires {
            Err(session_lost())
        } else {
            Ok(())
        }
    }

    fn end(&mut self) {
        if !self.ended {
            self.ended = true;
            self.sessions
                .close_client(self.context.client_instance_id.as_str());
        }
    }
}

pub(super) struct NativeWappSessions {
    manager: Arc<WappManager>,
    dependencies: NativeWappBridgeDependencies,
    output: mpsc::Sender<NativeWappBridgeOutput>,
    approvals: Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    instances: Mutex<HashMap<String, Instance>>,
}

impl NativeWappSessions {
    pub(super) fn new(
        manager: Arc<WappManager>,
        dependencies: NativeWappBridgeDependencies,
        output: mpsc::Sender<NativeWappBridgeOutput>,
        approvals: Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    ) -> Self {
        Self {
            manager,
            dependencies,
            output,
            approvals,
            instances: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn register(&self, wapp_id: &str) -> Result<String, String> {
        self.require_enabled(wapp_id)?;
        let mut instances = self
            .instances
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if instances.len() >= MAX_INSTANCES {
            return Err("Too many Workspace App sessions are active".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let mut context = crate::host_request_context().clone();
        context.client_instance_id = ClientInstanceId::new(uuid::Uuid::new_v4().to_string());
        context.request_id = RequestId::new(uuid::Uuid::new_v4().to_string());
        instances.insert(
            id.clone(),
            Instance {
                wapp_id: wapp_id.to_owned(),
                context,
                expires: Instant::now() + INSTANCE_TTL,
                ended: false,
                sessions: McpSessionRegistry::new(),
                executions: HashMap::new(),
                active: HashSet::new(),
            },
        );
        Ok(id)
    }

    pub(super) fn invoke(
        &self,
        runtime: &tokio::runtime::Runtime,
        page: Option<&WappPageIdentity>,
        request: &Value,
    ) -> Result<Value, String> {
        let action: WappSessionAction = serde_json::from_value(request.clone())
            .map_err(|_| "Invalid Workspace App session request".to_owned())?;
        let instance_id = action.instance_id().to_owned();
        let mut instances = self
            .instances
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let instance = instances.get_mut(&instance_id).ok_or_else(session_lost)?;
        instance.check()?;
        self.require_enabled(&instance.wapp_id).map_err(|error| {
            instance.end();
            error
        })?;
        match action {
            WappSessionAction::Open {
                connection_id,
                database,
                schema,
                ttl_ms,
                ..
            } => self.open(
                runtime,
                page,
                instance,
                connection_id,
                database,
                schema,
                ttl_ms,
            ),
            WappSessionAction::Use {
                reference,
                command,
                input,
                ..
            } => self.use_session(runtime, instance, reference, command, input),
            WappSessionAction::Receipt { execution_id, .. } => {
                self.receipt(runtime, instance, &execution_id)
            }
            WappSessionAction::Close { reference, .. } => {
                instance
                    .sessions
                    .revoke(&reference, instance.context.client_instance_id.as_str());
                Ok(json!({"resourceRelease":"pending"}))
            }
        }
    }

    pub(super) fn end(&self, runtime: &tokio::runtime::Runtime, instance_id: &str) {
        if let Some(instance) = self
            .instances
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get_mut(instance_id)
        {
            instance.end();
            self.sweep_instance(runtime, instance);
        }
    }

    pub(super) fn sweep(&self, runtime: &tokio::runtime::Runtime) {
        let mut instances = self
            .instances
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for instance in instances.values_mut() {
            if Instant::now() >= instance.expires {
                instance.end();
            }
            self.sweep_instance(runtime, instance);
        }
        instances.retain(|_, instance| {
            !(instance.ended
                && instance.sessions.is_empty()
                && instance.sessions.pending_cleanup().is_empty()
                && instance.active.is_empty())
        });
    }

    fn open(
        &self,
        runtime: &tokio::runtime::Runtime,
        page: Option<&WappPageIdentity>,
        instance: &mut Instance,
        connection_id: String,
        database: String,
        schema: Option<String>,
        ttl_ms: Option<u64>,
    ) -> Result<Value, String> {
        let database = database.trim();
        if connection_id.trim().is_empty() || connection_id.len() > 256 {
            return Err("The selected connection is invalid".into());
        }
        if database.is_empty() || database.len() > 256 {
            return Err("An explicit database is required".into());
        }
        if instance.sessions.len() + instance.sessions.pending_cleanup().len()
            >= MAX_SESSIONS_PER_INSTANCE
        {
            return Err("At most eight sessions are allowed per Workspace App".into());
        }
        let schema = schema
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        if schema.as_ref().is_some_and(|value| value.len() > 256) {
            return Err("The selected schema is invalid".into());
        }
        let config = runtime
            .block_on(self.dependencies.backend.profile_config(&connection_id))
            .map_err(|_| "Connection profile unavailable".to_owned())?;
        if !matches!(config.database_type.as_str(), "postgresql" | "mysql") {
            return Err("Wapp sessions support PostgreSQL and MySQL only".into());
        }
        if config.database_type == "postgresql" && schema.as_deref().is_none_or(str::is_empty) {
            return Err("PostgreSQL Wapp sessions require an explicit schema".into());
        }
        let page = page.ok_or_else(|| "Workspace App page is no longer active".to_owned())?;
        if page.wapp_id != instance.wapp_id {
            return Err("Workspace App page identity changed".into());
        }
        request_session_approval(
            &self.approvals,
            &self.output,
            page,
            &connection_id,
            database,
            schema.as_deref(),
        )?;
        instance.check()?;
        if let Err(error) = self.require_enabled(&instance.wapp_id) {
            instance.end();
            return Err(error);
        }

        let mut namespace = NamespaceTarget::database(database);
        if let Some(schema) = schema {
            namespace.schema = Some(schema);
        }
        let context = fresh_request_context(&instance.context);
        let token = runtime
            .block_on(self.dependencies.runtime.issue_submission_token(
                &context,
                IdempotentOperation::OpenSession,
                None,
            ))
            .map_err(|_| "Could not prepare the database session".to_owned())?;
        let receipt = runtime
            .block_on(self.dependencies.runtime.open_session(
                &context,
                OpenSessionRequest::new(
                    ExecutionTarget::new(
                        datazen::shared::id::ConnectionId::new(connection_id.clone()),
                        namespace,
                    ),
                    OwnerRef::ClientSession {
                        client_instance_id: context.client_instance_id.clone(),
                        purpose: "wapp-stateful-session".into(),
                    },
                    token.idempotency_key,
                ),
            ))
            .map_err(|_| "Could not open the database session".to_owned())?;
        let ttl = sanitize_ttl(ttl_ms.map(Duration::from_millis));
        let binding = instance.sessions.open(
            context.client_instance_id.as_str(),
            &connection_id,
            receipt.session.handle,
            receipt.session.context_revision,
            ttl,
            Instant::now(),
        );
        Ok(json!({
            "reference": binding.reference,
            "expiresInMs": ttl.as_millis(),
            "contextRevision": binding.context_revision,
        }))
    }

    fn use_session(
        &self,
        runtime: &tokio::runtime::Runtime,
        instance: &mut Instance,
        reference: String,
        command: String,
        input: Value,
    ) -> Result<Value, String> {
        if !matches!(command.as_str(), "query" | "execute") || !input.is_object() {
            return Err("Wapp sessions accept query or execute object input only".into());
        }
        if instance.executions.len() >= MAX_EXECUTIONS_PER_INSTANCE {
            return Err("Wapp instance receipt limit reached; reload the Wapp".into());
        }
        let client = instance.context.client_instance_id.as_str();
        let binding = instance
            .sessions
            .lookup(&reference, client, Instant::now())
            .map_err(|_| session_lost())?;
        let context = fresh_request_context(&instance.context);
        let token = runtime
            .block_on(self.dependencies.runtime.issue_submission_token(
                &context,
                IdempotentOperation::ExecuteInSession,
                Some(&binding.handle),
            ))
            .map_err(|_| "Could not prepare the database command".to_owned())?;
        instance.check()?;
        instance
            .sessions
            .lookup(&reference, client, Instant::now())
            .map_err(|_| session_lost())?;
        let receipt = runtime
            .block_on(
                self.dependencies.runtime.execute_in_session(
                    &context,
                    ExecuteInSessionRequest::new(
                        binding.handle,
                        CommandCall::new(command, input),
                        token.idempotency_key,
                    )
                    .with_expected_context_revision(binding.context_revision),
                ),
            )
            .map_err(|_| "Could not execute the database command".to_owned())?;
        let execution_id = receipt.execution_id.as_str().to_owned();
        instance.executions.insert(execution_id.clone(), reference);
        instance.active.insert(execution_id.clone());
        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            let view = runtime
                .block_on(
                    self.dependencies
                        .runtime
                        .get_execution(&context, ExecutionId::new(execution_id.clone())),
                )
                .map_err(|_| "Could not read the database command receipt".to_owned())?;
            if view.state.is_terminal() || Instant::now() >= deadline {
                return self.receipt(runtime, instance, &execution_id);
            }
            runtime.block_on(async {
                tokio::time::sleep(Duration::from_millis(20)).await;
            });
        }
    }

    fn receipt(
        &self,
        runtime: &tokio::runtime::Runtime,
        instance: &mut Instance,
        execution: &str,
    ) -> Result<Value, String> {
        if !instance.executions.contains_key(execution) {
            return Err(session_lost());
        }
        let context = fresh_request_context(&instance.context);
        let view = runtime
            .block_on(
                self.dependencies
                    .runtime
                    .get_execution(&context, ExecutionId::new(execution.to_owned())),
            )
            .map_err(|_| "Could not read the database command receipt".to_owned())?;
        if view.state.is_terminal() {
            instance.active.remove(execution);
        }
        let mut columns = Value::Null;
        let mut rows = Vec::new();
        let mut truncated = false;
        let mut receipt_bytes = 0usize;
        for artifact in &view.artifact_ids {
            let first = runtime
                .block_on(self.dependencies.runtime.read_artifact_chunk(
                    &context,
                    artifact.clone(),
                    Counter::ZERO,
                ))
                .map_err(|_| "Could not read the database command result".to_owned())?;
            if columns.is_null() || columns.as_array().is_some_and(Vec::is_empty) {
                if let Some(published_columns) =
                    result_columns(&first.columns, first.output.as_ref())
                {
                    let Some(column_bytes) = serialized_size(
                        published_columns,
                        MAX_RECEIPT_BYTES.saturating_sub(RECEIPT_METADATA_RESERVE),
                    ) else {
                        truncated = true;
                        break;
                    };
                    receipt_bytes = column_bytes;
                    columns = published_columns.clone();
                }
            }
            for index in 0..first.published_chunk_count.get() {
                let chunk = if index == 0 {
                    first.clone()
                } else {
                    runtime
                        .block_on(self.dependencies.runtime.read_artifact_chunk(
                            &context,
                            artifact.clone(),
                            Counter::new(index),
                        ))
                        .map_err(|_| "Could not read the database command result".to_owned())?
                };
                let published_rows = result_rows(&chunk.rows, chunk.output.as_ref());
                for row in published_rows {
                    if rows.len() >= 1000
                        || receipt_bytes
                            >= MAX_RECEIPT_BYTES.saturating_sub(RECEIPT_METADATA_RESERVE)
                    {
                        truncated = true;
                        break;
                    }
                    let remaining = MAX_RECEIPT_BYTES
                        .saturating_sub(RECEIPT_METADATA_RESERVE)
                        .saturating_sub(receipt_bytes)
                        .saturating_sub(1);
                    let Some(row_bytes) = serialized_size(row, remaining) else {
                        truncated = true;
                        break;
                    };
                    receipt_bytes = receipt_bytes.saturating_add(row_bytes).saturating_add(1);
                    rows.push(row.clone());
                }
                if truncated {
                    break;
                }
            }
            if truncated {
                break;
            }
        }
        Ok(json!({
            "executionId": view.execution_id,
            "state": view.state,
            "effectOutcome": view.effect_outcome,
            "errorCode": view.error_code,
            "columns": columns,
            "rows": rows,
            "rowsTruncated": truncated,
            "resultCompleteness": view.result_completeness,
        }))
    }

    fn require_enabled(&self, wapp_id: &str) -> Result<(), String> {
        let wapp = self
            .manager
            .get(wapp_id)
            .filter(|wapp| wapp.enabled)
            .ok_or_else(session_lost)?;
        if !wapp
            .manifest
            .permissions
            .contains(&Permission::SessionStateful)
            || !wapp
                .manifest
                .permissions
                .contains(&Permission::CommandInvoke)
        {
            return Err("Wapp requires command:invoke and session:stateful permissions".into());
        }
        Ok(())
    }

    fn sweep_instance(&self, runtime: &tokio::runtime::Runtime, instance: &mut Instance) {
        instance.sessions.purge_expired(Instant::now());
        let mut completed = Vec::new();
        for execution in instance.active.iter() {
            let Some(reference) = instance.executions.get(execution) else {
                completed.push(execution.clone());
                continue;
            };
            let expired = instance.ended
                || instance
                    .sessions
                    .lookup(
                        reference,
                        instance.context.client_instance_id.as_str(),
                        Instant::now(),
                    )
                    .is_err();
            let context = fresh_request_context(&instance.context);
            if expired {
                let _ = runtime.block_on(
                    self.dependencies
                        .runtime
                        .cancel_execution(&context, ExecutionId::new(execution.clone())),
                );
            }
            if runtime
                .block_on(
                    self.dependencies
                        .runtime
                        .get_execution(&context, ExecutionId::new(execution.clone())),
                )
                .is_ok_and(|view| view.state.is_terminal())
            {
                completed.push(execution.clone());
            }
        }
        for execution in completed {
            instance.active.remove(&execution);
        }
        for binding in instance.sessions.pending_cleanup() {
            let context = fresh_request_context(&instance.context);
            if matches!(
                runtime.block_on(self.dependencies.runtime.close_session(
                    &context,
                    CloseSessionRequest::new(binding.handle, CloseMode::RollbackAndClose),
                )),
                Ok(receipt) if receipt.resource_release == ResourceRelease::Confirmed
            ) {
                instance.sessions.confirm_cleanup(&binding.reference);
            }
        }
    }
}

pub(super) fn respond_session_approval(
    approvals: &Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    request_id: &str,
    tab_key: &str,
    wapp_id: &str,
    reload_nonce: u32,
    approved: bool,
) -> bool {
    let pending = {
        let mut approvals = approvals.lock().unwrap_or_else(|error| error.into_inner());
        let Some(pending) = approvals.get(request_id) else {
            return false;
        };
        if pending.page.tab_key != tab_key
            || pending.page.wapp_id != wapp_id
            || pending.page.reload_nonce != reload_nonce
        {
            return false;
        }
        approvals.remove(request_id)
    };
    pending.is_some_and(|pending| pending.response.send(approved).is_ok())
}

pub(super) fn cancel_session_approvals(
    approvals: &Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    page: &WappPageIdentity,
) {
    cancel_approvals_where(approvals, |pending| pending.page == *page);
}

pub(super) fn cancel_session_approvals_for_tab(
    approvals: &Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    tab_key: &str,
) {
    cancel_approvals_where(approvals, |pending| pending.page.tab_key == tab_key);
}

fn cancel_approvals_where(
    approvals: &Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    matches: impl Fn(&PendingSessionApproval) -> bool,
) {
    let cancelled = {
        let mut approvals = approvals.lock().unwrap_or_else(|error| error.into_inner());
        let ids = approvals
            .iter()
            .filter(|(_, pending)| matches(pending))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        ids.into_iter()
            .filter_map(|id| approvals.remove(&id))
            .collect::<Vec<_>>()
    };
    for pending in cancelled {
        let _ = pending.response.send(false);
    }
}

fn request_session_approval(
    approvals: &Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    output: &mpsc::Sender<NativeWappBridgeOutput>,
    page: &WappPageIdentity,
    connection_id: &str,
    database: &str,
    schema: Option<&str>,
) -> Result<(), String> {
    let request_id = uuid::Uuid::new_v4().simple().to_string();
    let (response, answer) = mpsc::sync_channel(1);
    approvals
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(
            request_id.clone(),
            PendingSessionApproval {
                page: page.clone(),
                response,
            },
        );
    if output
        .send(NativeWappBridgeOutput::SessionApprovalRequired {
            request_id: request_id.clone(),
            page: page.clone(),
            connection_id: connection_id.to_owned(),
            database: database.to_owned(),
            schema: schema.map(str::to_owned),
        })
        .is_err()
    {
        remove_approval(approvals, &request_id);
        return Err("Database session approval is unavailable".into());
    }
    let answer = answer.recv_timeout(APPROVAL_TIMEOUT);
    remove_approval(approvals, &request_id);
    match answer {
        Ok(true) => Ok(()),
        Ok(false) => Err("Database session was not approved".into()),
        Err(_) => Err("Database session approval expired".into()),
    }
}

fn remove_approval(
    approvals: &Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
    request_id: &str,
) {
    approvals
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(request_id);
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum WappSessionAction {
    Open {
        #[serde(rename = "instanceId")]
        instance_id: String,
        #[serde(rename = "connectionId")]
        connection_id: String,
        database: String,
        schema: Option<String>,
        #[serde(rename = "ttlMs")]
        ttl_ms: Option<u64>,
    },
    Use {
        #[serde(rename = "instanceId")]
        instance_id: String,
        reference: String,
        command: String,
        input: Value,
    },
    Close {
        #[serde(rename = "instanceId")]
        instance_id: String,
        reference: String,
    },
    Receipt {
        #[serde(rename = "instanceId")]
        instance_id: String,
        #[serde(rename = "executionId")]
        execution_id: String,
    },
}

impl WappSessionAction {
    fn instance_id(&self) -> &str {
        match self {
            Self::Open { instance_id, .. }
            | Self::Use { instance_id, .. }
            | Self::Close { instance_id, .. }
            | Self::Receipt { instance_id, .. } => instance_id,
        }
    }
}

fn fresh_request_context(instance: &RequestContext) -> RequestContext {
    let mut context = instance.clone();
    context.request_id = RequestId::new(uuid::Uuid::new_v4().to_string());
    context
}

fn session_lost() -> String {
    "SessionLost: Workspace App session ended or expired".to_owned()
}

#[cfg(test)]
#[path = "wapp_bridge_sessions_tests.rs"]
mod tests;
