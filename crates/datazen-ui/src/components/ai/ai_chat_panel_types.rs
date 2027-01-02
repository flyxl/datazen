

use super::ai_chat_header::AiAgentMode;
use super::ai_chat_panel::AiChatContextSnapshot;

pub use datazen_ui_api::{AiMemoryMode, AiMemoryScope};

#[derive(Clone, Debug, PartialEq)]
pub struct AiSentMessage {
    pub content: String,
    pub raw_content: String,
    pub agent_mode: AiAgentMode,
    pub template_id: Option<String>,
    pub memory_mode: AiMemoryMode,
    pub memory_scope: AiMemoryScope,
    pub auto_context: Option<AiChatContextSnapshot>,
    pub context_items: usize,
    pub target_claim: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AiMemoryCreateRequest {
    pub scope_type: &'static str,
    pub connection_id: Option<String>,
    pub kind: &'static str,
    pub subject: String,
    pub content: String,
    pub source: &'static str,
    pub source_ref: Option<String>,
    pub status: &'static str,
    pub sensitivity: &'static str,
    pub confidence: f32,
}
