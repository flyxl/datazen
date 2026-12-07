//! One native chat turn at a time, with a separately authorized write review.
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use datazen::ai::{
    application::{
        chat_injection::ChatInjection,
        chat_request::{build_chat_request, ChatRequestInput, ChatScenario},
        tool_loop::{run_streaming_tool_loop, AiToolContext, AiToolLoopHost, StreamCallback},
        tools::{agent_db_tool_definitions, ToolLoopLimits},
    },
    AiDataEgressLevel, AiModelProfile, AiProviderRegistry, AiSafetyGateConfig,
    AiToolPermissionPolicy, ChatMessage, MessageRole, ToolCall,
};
use datazen::connection::application::ConnectionService;
use datazen_ui_api::{
    native_ai_chat::{NativeAiChatRequest, NativeAiChatUpdate, NativeAiRole},
    native_approvals::ApprovalError,
    NativeQueryDatabase,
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

#[cfg(test)]
#[path = "native_ai_chat_tests.rs"]
mod tests;

const MAX_HISTORY_BYTES: usize = 32_000;
const MAX_RENDERED_BYTES: usize = 128_000;

pub(super) struct NativeAiChat {
    host: Arc<ReviewHost>,
    run: Option<Run>,
}

struct Run {
    id: String,
    cancel: CancellationToken,
    updates: mpsc::Receiver<NativeAiChatUpdate>,
}

impl NativeAiChat {
    pub(super) fn new(
        data_dir: PathBuf,
        model_profiles: NativeAiProfileStore,
        approvals: ApprovalBridge,
        service: Arc<ConnectionService>,
        session: Arc<Mutex<LiveSession>>,
        runtime: Arc<RuntimeConnectionUseCases>,
        profiles: Arc<HostProfiles>,
        execution_backend: Arc<HostSessionBackend>,
    ) -> Result<Self, ApprovalError> {
        let host = Arc::new(ReviewHost::new(
            data_dir,
            model_profiles,
            approvals.clone(),
            service,
            session,
            runtime,
            profiles,
            execution_backend,
        ));
        let decisions = Arc::downgrade(&host);
        approvals.install_ai_decisions(Arc::new(move |decision| {
            decisions.upgrade().ok_or(ApprovalError)?.submit(decision)
        }))?;
        Ok(Self { host, run: None })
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
    }
}

struct AgentTurn<'a> {
    host: &'a ReviewHost,
    id: &'a str,
    target: Option<Target>,
    model_id: &'a str,
    cancel: CancellationToken,
}

#[async_trait::async_trait]
impl AiToolLoopHost for AgentTurn<'_> {
    async fn egress_summary(&self) -> String {
        "Only the conversation and the selected logical target are sent.".into()
    }

    async fn execute_db_tool(&self, context: &AiToolContext, call: &ToolCall) -> String {
        let unavailable = "No write was made. A review requires the active database target.";
        let Some(target) = self.target.as_ref().filter(|target| {
            !self.cancel.is_cancelled()
                && context.allowed_connection_id.as_deref()
                    == Some(target.database.connection_id.as_str())
        }) else {
            return unavailable.into();
        };
        if call.name != "propose_write" {
            return unavailable.into();
        }
        let Ok(arguments) = serde_json::from_str::<ProposalArguments>(&call.arguments) else {
            return unavailable.into();
        };
        if !matches_target(&target.database, &arguments) {
            return unavailable.into();
        }
        match self
            .host
            .propose(
                self.id,
                self.model_id,
                target,
                arguments.sql,
                arguments.previous_sql,
                &self.cancel,
            )
            .await
        {
            Ok(()) => "A local review is available. The statement has not executed.".into(),
            Err(_) => "The write proposal could not be opened. No write was made.".into(),
        }
    }

    async fn execute_mcp_tool(&self, _: &str, _: &str, _: &str) -> String {
        "This assistant turn has no external tool permissions.".into()
    }

    async fn confirm_tool_call(&self, tool: &str, _: &str) -> bool {
        // This admits only creation of a review. Applying it requires a separate
        // window-owned approval with the exact SQL and target.
        tool == "propose_write" && self.target.is_some() && !self.cancel.is_cancelled()
    }
}

#[derive(serde::Deserialize)]
struct ProposalArguments {
    connection_id: String,
    database: Option<String>,
    sql: String,
    previous_sql: Option<String>,
}

fn matches_target(target: &NativeQueryDatabase, input: &ProposalArguments) -> bool {
    input.connection_id == target.connection_id
        && input
            .database
            .as_ref()
            .is_none_or(|database| database == &target.database)
}

pub(super) fn permits_review(model: &AiModelProfile) -> bool {
    matches!(
        model.safety_gate.db_tool_policy,
        AiToolPermissionPolicy::RequireConfirm | AiToolPermissionPolicy::Unrestricted
    )
}

async fn chat(
    host: &ReviewHost,
    id: &str,
    request: NativeAiChatRequest,
    target: Option<Target>,
    cancel: CancellationToken,
    tx: mpsc::SyncSender<NativeAiChatUpdate>,
) -> bool {
    let Ok(Some(model)) = host.model_profiles().active_model_profile() else {
        return false;
    };
    let providers = AiProviderRegistry::with_http_client(datazen::ai::http::HttpClient::desktop());
    providers.ensure_registered().await;
    let Some(provider) = providers.get(&model.provider_type).await else {
        return false;
    };
    let provider_config = (&model).into();
    let initialized = tokio::select! {
        () = cancel.cancelled() => return false,
        result = provider.initialize(&provider_config) => result.is_ok(),
    };
    if !initialized {
        return false;
    }
    let target =
        target.filter(|_| request.agent && permits_review(&model) && provider.supports_tools());
    let language = request.language.code();
    let mut gate = model.safety_gate.clone();
    gate.redact_credentials = true;
    gate.data_egress_level = AiDataEgressLevel::Strict;
    gate.mcp_tool_policy = AiToolPermissionPolicy::Disabled;
    bound_tool_limits(&mut gate);
    let Some(messages) = bounded_history(request.messages, gate.max_context_bytes) else {
        return false;
    };
    let injection = ChatInjection {
        global_instructions: target
            .as_ref()
            .map(|target| {
                format!(
                    "The active review target is connection {:?}, database {:?}. \
                 Use propose_write to prepare review only. Never claim a proposal has executed.",
                    target.database.connection_id, target.database.database
                )
            })
            .unwrap_or_default(),
        ..Default::default()
    };
    let resolver = datazen::ai::prompt_resolver::PromptResolver::new(host.data_dir(), None);
    let mut completion = build_chat_request(
        &resolver,
        ChatRequestInput {
            request_id: id,
            model: &model.model,
            lang: language,
            scenario: ChatScenario::Chat,
            schema: None,
            connections_context: "",
            messages,
            context_block: None,
            injection,
            memory: None,
            safety_gate: &gate,
            attach_db_tools: false,
            attach_agent_db_tools: false,
            attach_agent_query_tools: false,
            mcp_tools: Vec::new(),
        },
    )
    .await;
    // Ask, or a provider without tools, sends its messages without an executable
    // tool surface. The only native Agent tool available here prepares review.
    completion.tools = target.as_ref().map(|_| {
        agent_db_tool_definitions(true)
            .into_iter()
            .filter(|tool| tool.name == "propose_write")
            .collect()
    });
    completion.cancel_token = Some(cancel.clone());
    let tool_context = AiToolContext {
        allowed_connection_id: target
            .as_ref()
            .map(|target| target.database.connection_id.clone()),
        max_sample_rows: 0,
        cancel_token: Some(cancel.clone()),
    };
    let turn = AgentTurn {
        host,
        id,
        target,
        model_id: &model.id,
        cancel: cancel.clone(),
    };
    let stream_cancel = cancel.clone();
    let budget = std::sync::atomic::AtomicUsize::new(MAX_RENDERED_BYTES);
    let callback: StreamCallback = Arc::new(move |id, chunk| {
        if stream_cancel.is_cancelled() {
            return;
        }
        if let Ok(chunk) = chunk {
            let length = chunk.content.len();
            if length > 0
                && budget
                    .fetch_update(
                        std::sync::atomic::Ordering::Relaxed,
                        std::sync::atomic::Ordering::Relaxed,
                        |remaining| remaining.checked_sub(length),
                    )
                    .is_ok()
            {
                let _ = tx.send(NativeAiChatUpdate::Text {
                    id: id.into(),
                    delta: chunk.content,
                });
            }
        }
    });
    tokio::select! {
        () = cancel.cancelled() => false,
        result = run_streaming_tool_loop(provider, &turn, &tool_context, callback, id,
            completion, ToolLoopLimits::from_gate(&gate), "native_ai_chat", &gate) => result.is_ok(),
    }
}

fn bound_tool_limits(gate: &mut AiSafetyGateConfig) {
    let limit = AiSafetyGateConfig::default();
    gate.max_context_bytes = gate.max_context_bytes.clamp(1, MAX_HISTORY_BYTES);
    gate.max_tool_rounds = gate.max_tool_rounds.clamp(1, limit.max_tool_rounds);
    gate.max_tool_tokens = gate.max_tool_tokens.clamp(1, limit.max_tool_tokens);
    gate.max_tool_duration_secs = gate
        .max_tool_duration_secs
        .clamp(1, limit.max_tool_duration_secs);
    gate.max_tool_result_bytes = gate
        .max_tool_result_bytes
        .clamp(1, limit.max_tool_result_bytes);
    gate.api_retries = gate.api_retries.min(limit.api_retries);
}

fn bounded_history(
    messages: Vec<datazen_ui_api::native_ai_chat::NativeAiMessage>,
    limit: usize,
) -> Option<Vec<ChatMessage>> {
    let mut bytes = 0usize;
    let mut recent = Vec::new();
    for message in messages.into_iter().rev() {
        if bytes.saturating_add(message.text.len()) > limit {
            break;
        }
        bytes += message.text.len();
        recent.push(ChatMessage {
            role: match message.role {
                NativeAiRole::User => MessageRole::User,
                NativeAiRole::Assistant => MessageRole::Assistant,
            },
            content: message.text,
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
        });
    }
    recent.reverse();
    (!recent.is_empty()).then_some(recent)
}
