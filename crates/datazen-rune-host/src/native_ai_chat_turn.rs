//! Native Agent chat turn wiring and streamed response delivery.

use std::sync::{mpsc, Arc};

use datazen::ai::{
    application::{
        chat_injection::ChatInjection,
        chat_request::{build_chat_request, ChatRequestInput, ChatScenario},
        ports::McpToolBroker,
        tool_loop::{run_streaming_tool_loop, AiToolContext, StreamCallback},
        tools::ToolLoopLimits,
    },
    AiDataEgressLevel, AiProviderRegistry, AiToolPermissionPolicy,
};
use datazen_ui_api::native_ai_chat::{NativeAiChatRequest, NativeAiChatUpdate};
use tokio_util::sync::CancellationToken;

use super::{
    native_ai_chat_support::{agent_instructions, bound_tool_limits, bounded_history},
    native_ai_chat_tools::{native_agent_tool_definitions, native_execution_settings, AgentTurn},
    native_ai_write::{ReviewHost, Target},
    MAX_RENDERED_BYTES,
};
use crate::native_approval_bridge::ApprovalBridge;

fn agent_skill_catalog(host: &ReviewHost) -> Option<Arc<datazen::ai::skills::SkillCatalog>> {
    let settings = host.model_profiles().profiles().ok()?.skills?;
    if !settings.enabled {
        return None;
    }
    let settings = datazen::ai::AiSkillsSettings {
        enabled: settings.enabled,
        custom_dir: settings.custom_dir,
        auto_use: settings.auto_use,
        selected: settings.selected,
    };
    let catalog = Arc::new(datazen::ai::skills::SkillCatalog::from_settings(&settings));
    (!catalog.list().is_empty()).then_some(catalog)
}

pub(super) async fn chat(
    host: &ReviewHost,
    id: &str,
    request: NativeAiChatRequest,
    target: Option<Target>,
    cancel: CancellationToken,
    approvals: ApprovalBridge,
    mcp_broker: Arc<dyn McpToolBroker>,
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
    let agent_mode = request.agent;
    let target = target.filter(|_| {
        agent_mode
            && model.safety_gate.db_tool_policy != AiToolPermissionPolicy::Disabled
            && provider.supports_tools()
    });
    let language = request.language.code();
    let mut gate = model.safety_gate.clone();
    gate.redact_credentials = true;
    if native_execution_settings(host.data_dir()).ai_strict_egress {
        gate.data_egress_level = AiDataEgressLevel::Strict;
    }
    bound_tool_limits(&mut gate);
    let Some(messages) = bounded_history(request.messages, gate.max_context_bytes) else {
        return false;
    };
    let mcp_tools = if agent_mode
        && provider.supports_tools()
        && gate.mcp_tool_policy != AiToolPermissionPolicy::Disabled
    {
        datazen::ai::mcp_tools::mcp_tool_definitions(mcp_broker.as_ref()).await
    } else {
        Vec::new()
    };
    let skill_catalog = (agent_mode && provider.supports_tools())
        .then(|| agent_skill_catalog(host))
        .flatten();
    let plugin_tools = if agent_mode && provider.supports_tools() {
        super::native_ai_plugin_tools::definitions(host, target.as_ref())
    } else {
        Vec::new()
    };
    let workflow_tools = if agent_mode && provider.supports_tools() {
        super::native_ai_workflow_tools::definitions(host, target.as_ref()).await
    } else {
        Vec::new()
    };
    let native_tools = (agent_mode && provider.supports_tools()).then(|| {
        native_agent_tool_definitions(
            &gate,
            target.is_some(),
            mcp_tools,
            skill_catalog.is_some(),
            plugin_tools,
            workflow_tools,
        )
    });
    let injection = ChatInjection {
        global_instructions: if agent_mode {
            agent_instructions(
                target.as_ref().map(|target| &target.database),
                native_tools.as_deref(),
            )
        } else {
            String::new()
        },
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
    completion.tools = native_tools;
    completion.cancel_token = Some(cancel.clone());
    let tool_context = AiToolContext {
        allowed_connection_id: target
            .as_ref()
            .map(|target| target.database.connection_id.clone()),
        max_sample_rows: gate.max_sample_rows.clamp(1, 100),
        cancel_token: Some(cancel.clone()),
    };
    let turn = AgentTurn {
        host,
        id,
        target,
        model_id: &model.id,
        cancel: cancel.clone(),
        max_result_bytes: gate.max_tool_result_bytes,
        mcp_broker: Some(mcp_broker),
        approvals: Some(approvals),
        skill_catalog,
        plugin_authorizations: std::sync::Mutex::new(std::collections::HashMap::new()),
        workflow_authorizations: std::sync::Mutex::new(std::collections::HashMap::new()),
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
