//! Exact, one-time native AI write reviews, bound to the original live attachment.
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
};

use chrono::{DateTime, Utc};
use datazen::ai::write_proposal::{
    sql_hash, ApplyWriteRequest, WriteProposalRequest, WriteProposalStore,
};
use datazen::connection::{application::ConnectionService, domain::NamespaceTarget};
use datazen::execution::application::ConnectionUseCases;
use datazen::execution::{
    application::requests::{CommandCall, ExecuteAtTargetRequest},
    IdempotentOperation,
};
use datazen::workflow::application::registry::WorkflowRegistry;
use datazen_ui_api::{
    native_approvals::{
        ApprovalDecision, ApprovalError, ApprovalEvent, ApprovalOutcome, PendingApproval,
    },
    NativeQueryDatabase,
};
use tokio_util::sync::CancellationToken;

use super::super::{
    live_query_command, native_safe_mode, ConnectionId, Counter, ExecutionTarget, LiveSession,
    QueuedSqlAdmission, QueuedSqlOwner, RuntimeConnectionUseCases,
};
use super::native_ai_chat_tools::permits_review;
use crate::{
    ai_profiles::NativeAiProfileStore,
    backend::{profile_review::fingerprint, HostProfiles, HostSessionBackend},
    native_approval_bridge::ApprovalBridge,
    settings::{settings_path, FileSettingsRepository},
};

const MAX_PENDING: usize = 32;

#[derive(Clone)]
pub(super) struct Target {
    pub(super) database: NativeQueryDatabase,
    owner: Arc<QueuedSqlOwner>,
}

impl Target {
    pub(super) fn schema_session_id(&self) -> String {
        format!("{}:{}", self.owner.connection, self.owner.generation)
    }
}

#[derive(Clone)]
struct Pending {
    turn: String,
    model_id: String,
    target: Target,
    profile_digest: [u8; 32],
    revision: u64,
    hash: String,
    expires_at: DateTime<Utc>,
}

pub(super) struct ReviewHost {
    data_dir: PathBuf,
    model_profiles: NativeAiProfileStore,
    approvals: ApprovalBridge,
    service: Arc<ConnectionService>,
    session: Arc<Mutex<LiveSession>>,
    runtime: Arc<RuntimeConnectionUseCases>,
    profiles: Arc<HostProfiles>,
    execution_backend: Arc<HostSessionBackend>,
    workflows: Arc<WorkflowRegistry>,
    workflow_history: Arc<crate::workflow_run_history::FileWorkflowRunHistory>,
    store: WriteProposalStore,
    pending: Mutex<HashMap<String, Pending>>,
    applying: AtomicBool,
}

impl ReviewHost {
    pub(super) fn new(
        data_dir: PathBuf,
        model_profiles: NativeAiProfileStore,
        approvals: ApprovalBridge,
        service: Arc<ConnectionService>,
        session: Arc<Mutex<LiveSession>>,
        runtime: Arc<RuntimeConnectionUseCases>,
        profiles: Arc<HostProfiles>,
        execution_backend: Arc<HostSessionBackend>,
        workflows: Arc<WorkflowRegistry>,
        workflow_history: Arc<crate::workflow_run_history::FileWorkflowRunHistory>,
    ) -> Self {
        Self {
            data_dir,
            model_profiles,
            approvals,
            service,
            session,
            runtime,
            profiles,
            execution_backend,
            workflows,
            workflow_history,
            store: WriteProposalStore::new(),
            pending: Mutex::new(HashMap::new()),
            applying: AtomicBool::new(false),
        }
    }

    pub(super) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub(super) fn model_profiles(&self) -> &NativeAiProfileStore {
        &self.model_profiles
    }

    pub(super) fn runtime_for_ai_tools(&self) -> &Arc<RuntimeConnectionUseCases> {
        &self.runtime
    }

    pub(super) fn profiles_for_ai_tools(&self) -> &Arc<HostProfiles> {
        &self.profiles
    }

    pub(super) fn execution_backend_for_ai_tools(&self) -> &Arc<HostSessionBackend> {
        &self.execution_backend
    }

    pub(super) fn workflows_for_ai_tools(&self) -> &Arc<WorkflowRegistry> {
        &self.workflows
    }

    pub(super) fn workflow_history_for_ai_tools(
        &self,
    ) -> &Arc<crate::workflow_run_history::FileWorkflowRunHistory> {
        &self.workflow_history
    }

    pub(super) fn session_for_ai_tools(&self) -> &Arc<Mutex<LiveSession>> {
        &self.session
    }

    pub(super) async fn profile_for_ai_tools(
        &self,
        connection_id: &str,
    ) -> Result<datazen_driver_api::ConnectionConfig, String> {
        self.execution_backend.profile_config(connection_id).await
    }

    pub(super) async fn connections_for_ai_tools(
        &self,
    ) -> Result<Vec<datazen_driver_api::ConnectionConfig>, String> {
        self.service
            .list_redacted(&crate::host_connection_scope())
            .await
            .map_err(|_| "The connection list is unavailable".to_owned())
    }

    pub(super) fn physical_schema_session(
        &self,
        target: &Target,
    ) -> Result<
        (
            Arc<dyn datazen_driver_api::DatabaseDriver>,
            datazen_driver_api::ConnectionHandle,
        ),
        String,
    > {
        let live = self
            .session
            .lock()
            .map_err(|_| "The database session is unavailable".to_owned())?;
        if !matches_open_target(&live, &target.database)
            || QueuedSqlAdmission::snapshot(&live).as_ref() != Some(target.owner.as_ref())
        {
            return Err("The database target is no longer active".to_owned());
        }
        let driver = live
            .driver
            .as_ref()
            .cloned()
            .ok_or_else(|| "The database driver is unavailable".to_owned())?;
        let handle = live
            .handle
            .as_ref()
            .cloned()
            .ok_or_else(|| "The database session is unavailable".to_owned())?;
        Ok((driver, handle))
    }

    pub(super) async fn configured_schema(&self, target: &Target) -> Option<String> {
        if !self.still_attached(target) {
            return None;
        }
        let config = self
            .service
            .get(
                &crate::host_connection_scope(),
                &target.database.connection_id,
            )
            .await
            .ok()??;
        (config.database.as_deref() == Some(target.database.database.as_str()))
            .then_some(config.schema)
            .flatten()
            .filter(|schema| !schema.trim().is_empty())
    }

    pub(super) fn bind(
        &self,
        expected_connection: Option<&str>,
        selected: Option<NativeQueryDatabase>,
    ) -> Option<Target> {
        let expected_connection = expected_connection?;
        let live = self.session.lock().ok()?;
        let owner = QueuedSqlAdmission::snapshot(&live)?;
        let database = match selected {
            Some(selected) => selected,
            None => NativeQueryDatabase {
                connection_id: owner.connection.clone(),
                database: live.database.clone()?,
            },
        };
        if owner.connection != expected_connection
            || !safe_identity(&database.connection_id)
            || !safe_identity(&database.database)
            || !matches_open_target(&live, &database)
            || !live
                .driver
                .as_ref()?
                .command_definitions()
                .iter()
                .any(|entry| entry.id == "execute")
        {
            return None;
        }
        Some(Target {
            database,
            owner: Arc::new(owner),
        })
    }

    fn still_attached(&self, target: &Target) -> bool {
        self.session.lock().is_ok_and(|live| {
            matches_open_target(&live, &target.database)
                && QueuedSqlAdmission::snapshot(&live).as_ref() == Some(target.owner.as_ref())
        })
    }

    pub(super) fn target_is_attached(&self, target: &Target) -> bool {
        self.still_attached(target)
    }

    pub(super) async fn propose(
        &self,
        turn: &str,
        model_id: &str,
        target: &Target,
        sql: String,
        previous_sql: Option<String>,
        cancel: &CancellationToken,
    ) -> Result<(), ApprovalError> {
        self.validate_model(model_id)?;
        let config = self.profile(target).await?;
        let policy = self.safe_mode()?;
        let request = WriteProposalRequest {
            connection_id: target.database.connection_id.clone(),
            database: target.database.database.clone(),
            sql,
            previous_sql,
        };
        let proposal = self
            .store
            .propose(&request, &config, policy, Utc::now())
            .map_err(|_| ApprovalError)?;
        let id = proposal.proposal_id.clone();
        let publish = || {
            let wire = serde_json::to_value(&proposal).map_err(|_| ApprovalError)?;
            let displayed = serde_json::from_value(wire).map_err(|_| ApprovalError)?;
            let record = Pending {
                turn: turn.into(),
                model_id: model_id.into(),
                target: target.clone(),
                profile_digest: fingerprint(&config).map_err(|_| ApprovalError)?,
                revision: self.profiles.revision_of(&target.database.connection_id),
                expires_at: DateTime::parse_from_rfc3339(&proposal.expires_at)
                    .map_err(|_| ApprovalError)?
                    .with_timezone(&Utc),
                hash: proposal.sql_hash.clone(),
            };
            self.retire_unavailable();
            let mut pending = self.pending.lock().map_err(|_| ApprovalError)?;
            if cancel.is_cancelled() || pending.len() >= MAX_PENDING || !self.still_attached(target)
            {
                return Err(ApprovalError);
            }
            self.audit(&id, &record, "proposed", None)?;
            self.approvals
                .publish(ApprovalEvent::AiWriteProposed(displayed))?;
            pending.insert(id.clone(), record);
            Ok(())
        };
        let result = publish();
        if result.is_err() {
            let _ = self.store.deny(&id, Utc::now());
        }
        result
    }

    pub(super) fn retire_turn(&self, turn: &str) {
        self.retire_matching(|record| record.turn == turn);
    }

    pub(super) fn retire_unavailable(&self) {
        let now = Utc::now();
        self.retire_matching(|record| {
            now >= record.expires_at || !self.still_attached(&record.target)
        });
    }

    fn retire_matching(&self, expired: impl Fn(&Pending) -> bool) {
        let stale = self
            .pending
            .lock()
            .map(|records| {
                records
                    .iter()
                    .filter(|(_, value)| expired(value))
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for id in stale {
            if let Ok(mut pending) = self.pending.lock() {
                if pending.remove(&id).is_some() {
                    let _ = self.store.deny(&id, Utc::now());
                    let _ = self.approvals.publish(ApprovalEvent::AiWriteRetired(id));
                }
            }
        }
    }

    pub(super) fn submit(
        self: Arc<Self>,
        decision: ApprovalDecision,
    ) -> Result<PendingApproval, ApprovalError> {
        let (tx, rx) = mpsc::channel();
        match decision {
            ApprovalDecision::DenyAiWrite { proposal_id } => {
                thread::Builder::new()
                    .name("datazen-native-ai-deny".into())
                    .spawn(move || {
                        let result = self.deny(&proposal_id).map(|()| ApprovalOutcome::Resolved);
                        let _ = tx.send(result);
                    })
                    .map_err(|_| ApprovalError)?;
            }
            ApprovalDecision::ApplyAiWrite {
                proposal_id,
                connection_id,
                database,
                sql,
            } => {
                self.applying
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .map_err(|_| ApprovalError)?;
                let owner = Arc::clone(&self);
                let spawn = thread::Builder::new()
                    .name("datazen-native-ai-write".into())
                    .spawn(move || {
                        let release = Release(&owner.applying);
                        let result = match tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        {
                            Ok(runtime) => runtime.block_on(owner.apply(ApplyWriteRequest {
                                token: proposal_id,
                                connection_id,
                                database,
                                sql,
                            })),
                            Err(_) => Err(ApprovalError),
                        };
                        drop(release);
                        let _ = tx.send(result);
                    });
                if spawn.is_err() {
                    self.applying.store(false, Ordering::Release);
                    return Err(ApprovalError);
                }
            }
            ApprovalDecision::Mcp { .. } => return Err(ApprovalError),
        }
        Ok(rx)
    }

    fn deny(&self, id: &str) -> Result<(), ApprovalError> {
        let mut pending = self.pending.lock().map_err(|_| ApprovalError)?;
        if let Some(record) = pending.remove(id) {
            self.store.deny(id, Utc::now()).map_err(|_| ApprovalError)?;
            // The decision takes effect even if the audit file becomes unavailable.
            let _ = self.audit(id, &record, "denied", None);
        }
        Ok(())
    }

    async fn apply(&self, request: ApplyWriteRequest) -> Result<ApprovalOutcome, ApprovalError> {
        let record = self
            .pending
            .lock()
            .map_err(|_| ApprovalError)?
            .get(&request.token)
            .cloned()
            .ok_or(ApprovalError)?;
        // The runtime resolves a fresh profile for resource acquisition and
        // again for command dispatch. Bind those reads to the reviewed profile.
        let _profile = self
            .execution_backend
            .profile_review
            .pin(&record.target.database.connection_id, record.profile_digest)
            .map_err(|_| ApprovalError)?;
        let verified = self.verify_apply(&request, &record).await;
        if verified.is_err() {
            let _ = self.audit(&request.token, &record, "rejected", None);
        }
        verified?;
        let stop = AtomicBool::new(false);
        let ctx = crate::host_request_context();
        let execution = self
            .runtime
            .issue_submission_token(ctx, IdempotentOperation::ExecuteAtTarget, None)
            .await
            .map_err(|_| ApprovalError)?;
        if !self.still_attached(&record.target) {
            return Err(ApprovalError);
        }
        let target = ExecutionTarget::new(
            ConnectionId::new(record.target.database.connection_id.clone()),
            NamespaceTarget::new(
                Some(record.target.database.database.clone()),
                None,
                None,
                Vec::new(),
            ),
        );
        let result = self
            .runtime
            .execute_at_target(
                ctx,
                ExecuteAtTargetRequest {
                    target,
                    expected_config_revision: Counter::new(record.revision),
                    call: CommandCall {
                        command: "execute".into(),
                        input: serde_json::json!({"sql": request.sql}),
                    },
                    idempotency_key: execution.idempotency_key,
                },
            )
            .await;
        let Ok(receipt) = result else {
            let _ = self.audit(&request.token, &record, "execution_rejected", None);
            return Err(ApprovalError);
        };
        let mut counts = HashMap::new();
        let output = live_query_command::capture(
            &self.runtime,
            &receipt.execution_id,
            &stop,
            |_| {},
            |chunk| {
                let Some(index) = chunk["statementIndex"].as_u64() else {
                    return Ok(());
                };
                let rows = chunk["rowsAffected"].as_u64();
                let kind = chunk["kind"].as_str();
                if kind == Some("statementSummary") {
                    counts.insert(index, rows);
                } else if kind == Some("statementMetadata")
                    || (kind.is_none() && chunk["rows"].is_array())
                {
                    // Legacy providers carry their final total in the row
                    // chunk. A separately published summary takes precedence.
                    counts.entry(index).or_insert(rows);
                }
                Ok(())
            },
        )
        .await;
        if output.is_err() {
            let _ = self.audit(&request.token, &record, "execution_failed", None);
            return Err(ApprovalError);
        }
        let row_count = (!counts.is_empty()).then_some(counts).and_then(|counts| {
            counts
                .into_values()
                .try_fold(0u64, |total, rows| total.checked_add(rows?))
        });
        let _ = self.audit(&request.token, &record, "applied", row_count);
        Ok(ApprovalOutcome::AiWriteApplied { row_count })
    }

    async fn verify_apply(
        &self,
        request: &ApplyWriteRequest,
        record: &Pending,
    ) -> Result<(), ApprovalError> {
        self.validate_model(&record.model_id)?;
        if request.connection_id != record.target.database.connection_id
            || request.database != record.target.database.database
            || sql_hash(&request.sql) != record.hash
        {
            return Err(ApprovalError);
        }
        let config = self.profile(&record.target).await?;
        if fingerprint(&config).map_err(|_| ApprovalError)? != record.profile_digest
            || self.profiles.revision_of(&request.connection_id) != record.revision
            || !self.still_attached(&record.target)
        {
            return Err(ApprovalError);
        }
        let mut pending = self.pending.lock().map_err(|_| ApprovalError)?;
        if !pending.contains_key(&request.token) || Utc::now() >= record.expires_at {
            return Err(ApprovalError);
        }
        self.audit(&request.token, record, "confirmed", None)?;
        self.store
            .apply(request, &config, self.safe_mode()?, Utc::now())
            .map_err(|_| ApprovalError)?;
        pending.remove(&request.token);
        Ok(())
    }

    fn validate_model(&self, id: &str) -> Result<(), ApprovalError> {
        if self
            .model_profiles
            .active_model_profile()
            .is_ok_and(|model| model.is_some_and(|model| model.id == id && permits_review(&model)))
        {
            Ok(())
        } else {
            Err(ApprovalError)
        }
    }

    async fn profile(
        &self,
        target: &Target,
    ) -> Result<datazen_driver_api::ConnectionConfig, ApprovalError> {
        if !self.still_attached(target) {
            return Err(ApprovalError);
        }
        self.service
            .get(
                &crate::host_connection_scope(),
                &target.database.connection_id,
            )
            .await
            .map_err(|_| ApprovalError)?
            .ok_or(ApprovalError)
    }

    fn safe_mode(&self) -> Result<bool, ApprovalError> {
        let settings = FileSettingsRepository::open(&settings_path(&self.data_dir))
            .strict_document()
            .map_err(|_| ApprovalError)?;
        if !settings.is_object() {
            return Err(ApprovalError);
        }
        Ok(native_safe_mode(&settings))
    }

    fn audit(
        &self,
        id: &str,
        record: &Pending,
        decision: &str,
        rows: Option<u64>,
    ) -> Result<(), ApprovalError> {
        let result = (|| {
            let directory = self.data_dir.join("ai");
            fs::create_dir_all(&directory)?;
            let mut file = OpenOptions::new()
                .append(true)
                .create(true)
                .open(directory.join("write-audit.jsonl"))?;
            let mut line = serde_json::to_vec(&serde_json::json!({
                "timestamp": Utc::now().to_rfc3339(), "proposalId": id,
                "who": crate::host_request_context().principal_id.as_str(),
                "connectionId": record.target.database.connection_id,
                "databaseName": record.target.database.database,
                "sqlHash": record.hash, "decision": decision, "rowCount": rows,
            }))?;
            line.push(b'\n');
            file.write_all(&line)?;
            file.sync_data()
        })();
        result.map_err(|_| {
            let _ = self.approvals.publish(ApprovalEvent::AiWriteAuditFailed);
            ApprovalError
        })
    }
}

struct Release<'a>(&'a AtomicBool);
impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn safe_identity(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.trim() == value
        && !value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
}

fn matches_open_target(live: &LiveSession, target: &NativeQueryDatabase) -> bool {
    live.connection.as_deref() == Some(target.connection_id.as_str())
        && (live.database.as_deref() == Some(target.database.as_str())
            || live.allows_query_database(target))
}
