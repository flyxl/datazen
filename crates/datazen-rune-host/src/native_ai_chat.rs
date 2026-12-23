//! One native chat turn at a time, with a separately authorized write review.
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use datazen::ai::{
    application::{chat_injection::ChatInjection, ports::McpToolBroker, tool_loop::StreamCallback},
    AiDataEgressLevel, AiProviderRegistry, AiToolPermissionPolicy,
};
use datazen::connection::application::ConnectionService;
use datazen::workflow::application::registry::WorkflowRegistry;
use datazen_ui_api::{
    native_ai_chat::{NativeAiChatRequest, NativeAiChatUpdate, NativeAiRole},
    native_approvals::ApprovalError,
    native_query_diagnosis::{NativeQueryDiagnosisRequest, NativeQueryDiagnosisUpdate},
    native_sql_generation::{NativeSqlGenerationRequest, NativeSqlGenerationUpdate},
};
use tokio_util::sync::CancellationToken;

use super::{LiveSession, RuntimeConnectionUseCases};
use crate::{
    ai_profiles::NativeAiProfileStore,
    backend::{HostProfiles, HostSessionBackend},
    native_approval_bridge::ApprovalBridge,
};

#[path = "native_ai_write.rs"]
mod native_ai_write;
use native_ai_write::{ReviewHost, Target};
#[path = "native_ai_chat_support.rs"]
mod native_ai_chat_support;
use native_ai_chat_support::bound_tool_limits;
#[path = "native_ai_chat_tools.rs"]
mod native_ai_chat_tools;
use native_ai_chat_tools::AgentTurn;
#[path = "native_ai_mcp_broker.rs"]
mod native_ai_mcp_broker;
#[path = "native_ai_plugin_tools.rs"]
mod native_ai_plugin_tools;
#[path = "native_ai_workflow_tools.rs"]
mod native_ai_workflow_tools;
use native_ai_mcp_broker::NativeAiMcpBroker;
#[path = "native_ai_chat_turn.rs"]
mod native_ai_chat_turn;
use native_ai_chat_turn::chat;

#[cfg(test)]
#[path = "native_ai_chat_tests.rs"]
mod tests;

const MAX_RENDERED_BYTES: usize = 128_000;

pub(super) struct NativeAiChat {
    host: Arc<ReviewHost>,
    approvals: ApprovalBridge,
    mcp_broker: Arc<dyn McpToolBroker>,
    run: Option<Run>,
    sql_run: Option<SqlRun>,
    diagnosis_run: Option<DiagnosisRun>,
}

struct Run {
    id: String,
    cancel: CancellationToken,
    updates: mpsc::Receiver<NativeAiChatUpdate>,
}

struct SqlRun {
    id: String,
    target: Target,
    cancel: CancellationToken,
    updates: mpsc::Receiver<NativeSqlGenerationUpdate>,
}

struct DiagnosisRun {
    id: String,
    target: Target,
    cancel: CancellationToken,
    updates: mpsc::Receiver<NativeQueryDiagnosisUpdate>,
}

impl NativeAiChat {
    pub(super) fn new(
        data_dir: PathBuf,
        model_profiles: NativeAiProfileStore,
        approvals: ApprovalBridge,
        mcp_clients: Arc<crate::native_mcp_client::NativeMcpClientManager>,
        service: Arc<ConnectionService>,
        session: Arc<Mutex<LiveSession>>,
        runtime: Arc<RuntimeConnectionUseCases>,
        profiles: Arc<HostProfiles>,
        execution_backend: Arc<HostSessionBackend>,
        workflows: Arc<WorkflowRegistry>,
        workflow_history: Arc<crate::workflow_run_history::FileWorkflowRunHistory>,
    ) -> Result<Self, ApprovalError> {
        let mcp_broker: Arc<dyn McpToolBroker> =
            Arc::new(NativeAiMcpBroker::new(data_dir.clone(), mcp_clients));
        let host = Arc::new(ReviewHost::new(
            data_dir,
            model_profiles,
            approvals.clone(),
            service,
            session,
            runtime,
            profiles,
            execution_backend,
            workflows,
            workflow_history,
        ));
        let decisions = Arc::downgrade(&host);
        approvals.install_ai_decisions(Arc::new(move |decision| {
            decisions.upgrade().ok_or(ApprovalError)?.submit(decision)
        }))?;
        Ok(Self {
            host,
            approvals,
            mcp_broker,
            run: None,
            sql_run: None,
            diagnosis_run: None,
        })
    }

    pub(super) fn begin(&mut self, request: NativeAiChatRequest) -> Option<String> {
        if self.run.is_some()
            || request.messages.is_empty()
            || !matches!(request.messages.last()?.role, NativeAiRole::User)
        {
            return None;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let run_id = id.clone();
        let cancel = CancellationToken::new();
        let turn_cancel = cancel.clone();
        let host = Arc::clone(&self.host);
        let approvals = self.approvals.clone();
        let mcp_broker = Arc::clone(&self.mcp_broker);
        let target = self
            .host
            .bind(request.connection_id.as_deref(), request.target.clone());
        let (tx, updates) = mpsc::sync_channel(64);
        thread::Builder::new()
            .name("datazen-native-ai".into())
            .spawn(move || {
                let succeeded = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .is_ok_and(|runtime| {
                        runtime.block_on(chat(
                            &host,
                            &run_id,
                            request,
                            target,
                            turn_cancel.clone(),
                            approvals,
                            mcp_broker,
                            tx.clone(),
                        ))
                    });
                if !turn_cancel.is_cancelled() {
                    let _ = tx.send(NativeAiChatUpdate::Finished {
                        id: run_id,
                        succeeded,
                    });
                }
            })
            .ok()?;
        self.run = Some(Run {
            id: id.clone(),
            cancel,
            updates,
        });
        Some(id)
    }

    pub(super) fn cancel(&mut self, id: &str) {
        if self.run.as_ref().is_some_and(|run| run.id == id) {
            if let Some(run) = self.run.take() {
                run.cancel.cancel();
                self.host.retire_turn(id);
            }
        }
    }

    pub(super) fn poll(&mut self) -> Vec<NativeAiChatUpdate> {
        let Some(run) = self.run.as_ref() else {
            return Vec::new();
        };
        let updates: Vec<_> = run.updates.try_iter().take(64).collect();
        if updates
            .iter()
            .any(|update| matches!(update, NativeAiChatUpdate::Finished { .. }))
        {
            self.run = None;
        }
        updates
    }

    pub(super) fn begin_sql_generation(
        &mut self,
        request: NativeSqlGenerationRequest,
    ) -> Option<String> {
        if self.sql_run.is_some() || request.natural_language.trim().is_empty() {
            return None;
        }
        let target = self.host.bind(
            Some(&request.target.connection_id),
            Some(request.target.clone()),
        )?;
        let id = uuid::Uuid::new_v4().to_string();
        let run_id = id.clone();
        let cancel = CancellationToken::new();
        let turn_cancel = cancel.clone();
        let host = Arc::clone(&self.host);
        let target_for_worker = target.clone();
        let (tx, updates) = mpsc::sync_channel(64);
        thread::Builder::new()
            .name("datazen-native-sql-generation".into())
            .spawn(move || {
                let generated_result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| error.to_string())
                    .and_then(|runtime| {
                        runtime.block_on(generate_sql(
                            Arc::clone(&host),
                            &run_id,
                            request,
                            target_for_worker,
                            turn_cancel.clone(),
                            tx.clone(),
                        ))
                    });
                if !turn_cancel.is_cancelled() {
                    let generated_sql = match generated_result {
                        Ok(sql) => Some(sql),
                        Err(error) => {
                            tracing::warn!(
                                error = %datazen_infra::redaction::redact_secrets_for_log(&error),
                                "native SQL generation failed"
                            );
                            None
                        }
                    };
                    let _ = tx.send(NativeSqlGenerationUpdate::Finished {
                        id: run_id,
                        succeeded: generated_sql.is_some(),
                        generated_sql,
                    });
                }
            })
            .ok()?;
        self.sql_run = Some(SqlRun {
            id: id.clone(),
            target,
            cancel,
            updates,
        });
        Some(id)
    }

    pub(super) fn cancel_sql_generation(&mut self, id: &str) {
        if self.sql_run.as_ref().is_some_and(|run| run.id == id) {
            if let Some(run) = self.sql_run.take() {
                run.cancel.cancel();
            }
        }
    }

    pub(super) fn poll_sql_generation(&mut self) -> Vec<NativeSqlGenerationUpdate> {
        let Some(run) = self.sql_run.as_ref() else {
            return Vec::new();
        };
        if !self.host.target_is_attached(&run.target) {
            let id = run.id.clone();
            if let Some(run) = self.sql_run.take() {
                run.cancel.cancel();
            }
            return vec![NativeSqlGenerationUpdate::Finished {
                id,
                succeeded: false,
                generated_sql: None,
            }];
        }
        let updates: Vec<_> = run.updates.try_iter().take(64).collect();
        if updates
            .iter()
            .any(|update| matches!(update, NativeSqlGenerationUpdate::Finished { .. }))
        {
            self.sql_run = None;
        }
        updates
    }

    pub(super) fn begin_query_diagnosis(
        &mut self,
        request: NativeQueryDiagnosisRequest,
    ) -> Option<String> {
        if self.diagnosis_run.is_some()
            || request.sql.trim().is_empty()
            || request.error_message.trim().is_empty()
        {
            return None;
        }
        let target = self.host.bind(
            Some(&request.target.connection_id),
            Some(request.target.clone()),
        )?;
        let id = uuid::Uuid::new_v4().to_string();
        let run_id = id.clone();
        let cancel = CancellationToken::new();
        let turn_cancel = cancel.clone();
        let host = Arc::clone(&self.host);
        let target_for_worker = target.clone();
        let (tx, updates) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("datazen-native-query-diagnosis".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| error.to_string())
                    .and_then(|runtime| {
                        runtime.block_on(diagnose_sql_error(
                            Arc::clone(&host),
                            request,
                            target_for_worker,
                            turn_cancel.clone(),
                        ))
                    })
                    .map(|result| datazen_ui_api::DiagnosisResult {
                        explanation: result.explanation,
                        suggested_sql: result.suggested_sql,
                        changes: result.changes,
                    })
                    .map_err(|error| {
                        tracing::warn!(
                            error = %datazen_infra::redaction::redact_secrets_for_log(&error),
                            "native query diagnosis failed"
                        );
                        "The query could not be diagnosed.".to_owned()
                    });
                if !turn_cancel.is_cancelled() {
                    let _ = tx.send(NativeQueryDiagnosisUpdate::Finished { id: run_id, result });
                }
            })
            .ok()?;
        self.diagnosis_run = Some(DiagnosisRun {
            id: id.clone(),
            target,
            cancel,
            updates,
        });
        Some(id)
    }

    pub(super) fn cancel_query_diagnosis(&mut self, id: &str) {
        if self.diagnosis_run.as_ref().is_some_and(|run| run.id == id) {
            if let Some(run) = self.diagnosis_run.take() {
                run.cancel.cancel();
            }
        }
    }

    pub(super) fn poll_query_diagnosis(&mut self) -> Vec<NativeQueryDiagnosisUpdate> {
        let Some(run) = self.diagnosis_run.as_ref() else {
            return Vec::new();
        };
        if !self.host.target_is_attached(&run.target) {
            let id = run.id.clone();
            if let Some(run) = self.diagnosis_run.take() {
                run.cancel.cancel();
            }
            return vec![NativeQueryDiagnosisUpdate::Finished {
                id,
                result: Err("The database target is no longer active.".into()),
            }];
        }
        let updates: Vec<_> = run.updates.try_iter().take(1).collect();
        if updates
            .iter()
            .any(|update| matches!(update, NativeQueryDiagnosisUpdate::Finished { .. }))
        {
            self.diagnosis_run = None;
        }
        updates
    }

    pub(super) fn retire_unavailable(&self) {
        self.host.retire_unavailable();
    }
}

impl Drop for NativeAiChat {
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            run.cancel.cancel();
            self.host.retire_turn(&run.id);
        }
        if let Some(run) = self.sql_run.take() {
            run.cancel.cancel();
        }
        if let Some(run) = self.diagnosis_run.take() {
            run.cancel.cancel();
        }
    }
}

async fn generate_sql(
    host: Arc<ReviewHost>,
    id: &str,
    request: NativeSqlGenerationRequest,
    target: Target,
    cancel: CancellationToken,
    updates: mpsc::SyncSender<NativeSqlGenerationUpdate>,
) -> Result<String, String> {
    use datazen::ai::application::{
        chat_session::{run_sql_generation_session, ChatSessionEnv, SqlGenerationInput},
        context::SchemaContextBuilder,
        schema_pipeline::SchemaContextPipeline,
    };
    use datazen::schema::{
        application::{
            physical_context::PhysicalSchemaContextAdapter, ports::PhysicalSchemaContextSource,
        },
        SchemaCache,
    };

    let model = host
        .model_profiles()
        .active_model_profile()
        .map_err(|_| "The AI profile is unavailable".to_owned())?
        .ok_or_else(|| "The AI profile is not configured".to_owned())?;
    let context_entries = if request.context_files.is_empty() {
        Vec::new()
    } else {
        let settings = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(host.data_dir()),
        )
        .strict_document()
        .map_err(|_| "The selected context is unavailable".to_owned())?;
        crate::native_ai_context_files::read_selected(
            host.data_dir(),
            &settings,
            &request.context_files,
        )?
    };
    let providers = AiProviderRegistry::with_http_client(datazen::ai::http::HttpClient::desktop());
    providers.ensure_registered().await;
    let provider = providers
        .get(&model.provider_type)
        .await
        .ok_or_else(|| "The configured AI provider is unavailable".to_owned())?;
    let provider_config = (&model).into();
    let initialized = tokio::select! {
        () = cancel.cancelled() => return Err("cancelled".to_owned()),
        result = provider.initialize(&provider_config) => result.is_ok(),
    };
    if !initialized {
        return Err("The configured AI provider could not be initialized".to_owned());
    }

    let session_id = target.schema_session_id();
    let schema_source = Arc::new(LivePhysicalSchemaSource {
        host: Arc::clone(&host),
        target: target.clone(),
        session_id: session_id.clone(),
    });
    let (driver, _) = schema_source.get_session(&session_id).await?;
    let logical_source = Arc::new(PhysicalSchemaContextAdapter::new(
        schema_source,
        Arc::new(SchemaCache::new()),
    ));
    let mut gate = model.safety_gate.clone();
    gate.redact_credentials = true;
    gate.data_egress_level = AiDataEgressLevel::Strict;
    gate.mcp_tool_policy = AiToolPermissionPolicy::Disabled;
    bound_tool_limits(&mut gate);
    let language = request.language.code().to_owned();
    let prompt_resolver = Arc::new(
        datazen::ai::application::prompt_resolver::PromptResolver::new(host.data_dir(), None),
    );
    let env = ChatSessionEnv {
        provider,
        model: model.model.clone(),
        gate,
        lang: language,
        connections_context: String::new(),
        injection: ChatInjection::default(),
        memory_injection: None,
        memory_used: Vec::new(),
        mcp_tools: Vec::new(),
        skill_tools: Vec::new(),
        bridge_tools: Vec::new(),
        context_entries,
        schema_driver: None,
        prompt_resolver,
        schema_pipeline: SchemaContextPipeline::new(Arc::new(SchemaContextBuilder::new(
            logical_source,
        ))),
        cancel_registry: Default::default(),
        cancel_owner: format!("native-sql-generation:{id}"),
    };
    let stream = Arc::new(Mutex::new(String::new()));
    let stream_for_callback = Arc::clone(&stream);
    let updates_for_callback = updates.clone();
    let cancel_for_callback = cancel.clone();
    let budget = std::sync::atomic::AtomicUsize::new(MAX_RENDERED_BYTES);
    let on_chunk: StreamCallback = Arc::new(move |request_id, chunk| {
        if cancel_for_callback.is_cancelled() {
            return;
        }
        match chunk {
            Ok(chunk) if !chunk.content.is_empty() => {
                let length = chunk.content.len();
                if budget
                    .try_update(
                        std::sync::atomic::Ordering::Relaxed,
                        std::sync::atomic::Ordering::Relaxed,
                        |remaining| remaining.checked_sub(length),
                    )
                    .is_err()
                {
                    return;
                }
                if let Ok(mut content) = stream_for_callback.lock() {
                    content.push_str(&chunk.content);
                } else {
                    return;
                }
                let _ = updates_for_callback.send(NativeSqlGenerationUpdate::Chunk {
                    id: request_id.to_owned(),
                    delta: chunk.content,
                });
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(
                error = %datazen_infra::redaction::redact_secrets_for_log(&error.to_string()),
                "native SQL generation stream chunk failed"
            ),
        }
    });
    let tool_host = AgentTurn {
        host: &host,
        id,
        target: None,
        model_id: &model.id,
        cancel: cancel.clone(),
        max_result_bytes: MAX_RENDERED_BYTES,
        mcp_broker: None,
        approvals: None,
        skill_catalog: None,
        plugin_authorizations: std::sync::Mutex::new(std::collections::HashMap::new()),
        workflow_authorizations: std::sync::Mutex::new(std::collections::HashMap::new()),
    };
    let session = SqlGenerationInput {
        request_id: id.to_owned(),
        db_session_id: session_id,
        database: target.database.database.clone(),
        natural_language: request.natural_language,
        current_table: request.current_table,
        recent_queries: request.recent_queries,
        context_tables: request.context_tables,
        database_tools_allowed: false,
        cancel_token: Some(cancel.clone()),
    };
    let result = tokio::select! {
        () = cancel.cancelled() => return Err("cancelled".to_owned()),
        result = run_sql_generation_session(env, driver, &tool_host, on_chunk, session) => result,
    };
    result.map_err(|error| error.to_string())?;
    let raw = stream
        .lock()
        .map_err(|_| "The AI response is unavailable".to_owned())?;
    let sql = datazen_ui_api::extract_sql_from_response(&raw);
    if sql.trim().is_empty() {
        return Err("The AI provider returned no SQL".to_owned());
    }
    Ok(sql)
}

async fn diagnose_sql_error(
    host: Arc<ReviewHost>,
    request: NativeQueryDiagnosisRequest,
    target: Target,
    cancel: CancellationToken,
) -> Result<datazen::ai::domain::types::DiagnosisResult, String> {
    use datazen::ai::application::context::SchemaContextBuilder;
    use datazen::schema::{
        application::{
            physical_context::PhysicalSchemaContextAdapter, ports::PhysicalSchemaContextSource,
        },
        SchemaCache,
    };

    let model = host
        .model_profiles()
        .active_model_profile()
        .map_err(|_| "The AI profile is unavailable".to_owned())?
        .ok_or_else(|| "The AI profile is not configured".to_owned())?;
    let providers = AiProviderRegistry::with_http_client(datazen::ai::http::HttpClient::desktop());
    providers.ensure_registered().await;
    let provider = providers
        .get(&model.provider_type)
        .await
        .ok_or_else(|| "The configured AI provider is unavailable".to_owned())?;
    let provider_config = (&model).into();
    let initialized = tokio::select! {
        () = cancel.cancelled() => return Err("cancelled".to_owned()),
        result = provider.initialize(&provider_config) => result.is_ok(),
    };
    if !initialized {
        return Err("The configured AI provider could not be initialized".to_owned());
    }

    let session_id = target.schema_session_id();
    let schema_source = Arc::new(LivePhysicalSchemaSource {
        host: Arc::clone(&host),
        target: target.clone(),
        session_id: session_id.clone(),
    });
    let (driver, _) = schema_source.get_session(&session_id).await?;
    let schema_builder = SchemaContextBuilder::new(Arc::new(PhysicalSchemaContextAdapter::new(
        schema_source,
        Arc::new(SchemaCache::new()),
    )));
    let schema = tokio::select! {
        () = cancel.cancelled() => return Err("cancelled".to_owned()),
        result = schema_builder.build_sql_context(
            &session_id,
            &target.database.database,
            None,
            &[],
            datazen::ai::domain::budget::DIAGNOSE,
        ) => result?,
    };

    let mut gate = model.safety_gate.clone();
    gate.redact_credentials = true;
    gate.data_egress_level = AiDataEgressLevel::Strict;
    gate.mcp_tool_policy = AiToolPermissionPolicy::Disabled;
    bound_tool_limits(&mut gate);
    let safe_schema = datazen::ai::safety::redact_for_gate(&schema.schema_ddl, &gate);
    let safe_sql = datazen::ai::safety::redact_for_gate(&request.sql, &gate);
    let safe_error = datazen::ai::safety::redact_for_gate(&request.error_message, &gate);
    let prompt_resolver =
        datazen::ai::application::prompt_resolver::PromptResolver::new(host.data_dir(), None);
    let result = tokio::select! {
        () = cancel.cancelled() => return Err("cancelled".to_owned()),
        result = datazen::ai::application::single_turn::diagnose_sql_error(
            provider.as_ref(),
            &model.model,
            &prompt_resolver,
            driver.as_ref(),
            request.language.code(),
            &safe_schema,
            &safe_sql,
            &safe_error,
        ) => result,
    };
    result.map_err(|error| error.to_string())
}

struct LivePhysicalSchemaSource {
    host: Arc<ReviewHost>,
    target: Target,
    session_id: String,
}

#[async_trait::async_trait]
impl datazen::schema::application::ports::PhysicalSchemaContextSource for LivePhysicalSchemaSource {
    async fn get_session(
        &self,
        session_id: &str,
    ) -> Result<
        (
            Arc<dyn datazen_driver_api::DatabaseDriver>,
            datazen_driver_api::ConnectionHandle,
        ),
        String,
    > {
        if session_id != self.session_id {
            return Err("The database target is no longer active".to_owned());
        }
        self.host.physical_schema_session(&self.target)
    }

    async fn configured_schema(&self, session_id: &str) -> Option<String> {
        if session_id != self.session_id {
            return None;
        }
        self.host.configured_schema(&self.target).await
    }
}
