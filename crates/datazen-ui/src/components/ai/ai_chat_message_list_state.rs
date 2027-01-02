

use super::ai_chat_panel::{format_mcp_tool_display_name, QuestionBlockState};
use super::chat_bubble::{AiChatMessage, AiChatRole, AiMemoryReference, ChatBubbleState};
use crate::i18n::t;

pub const AUTO_SCROLL_THRESHOLD: f32 = 120.0;

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct AiChatMessageListState {
        has_session: bool = true,
        messages: Vec<AiChatMessage>,
        bubble_states: Vec<ChatBubbleState>,
        question_states: Vec<QuestionBlockState>,
        fallback_bubble_state: ChatBubbleState = ChatBubbleState::default(),
        fallback_question_state: QuestionBlockState = QuestionBlockState::default(),
        streaming_bubble_state: ChatBubbleState = ChatBubbleState::default(),
        is_streaming: bool,
        stream_content: String,
        stream_reasoning: String,
        stream_mcp_tool_name: Option<String>,
        stream_memory_used: Vec<AiMemoryReference>,
        session_memory_used: Vec<AiMemoryReference>,
        memory_candidate_count: Option<u32>,
        remember_notice: Option<String>,
        at_bottom: bool = true,
        viewport_reported: bool,
        unread_count: u32,
        sql_dialect: String = "postgresql".to_string(),
    }
}

impl AiChatMessageListState {
    crate::state_macros::getters! {
        pub has_session: bool;
        pub messages: &[AiChatMessage] => borrow;
        pub is_streaming: bool;
        pub stream_content: &str => borrow;
        pub stream_reasoning: &str => borrow;
        pub stream_mcp_tool_name: Option<&str> => as_deref;
        pub memory_candidate_count: Option<u32>;
        pub remember_notice: Option<&str> => as_deref;
        pub at_bottom: bool;
        pub unread_count: u32;
    }

    pub fn show_empty(&self) -> bool {
        self.has_session && self.messages.is_empty() && !self.is_streaming
    }

    pub fn show_jump_to_bottom(&self) -> bool {
        !self.at_bottom && self.unread_count > 0
    }

    pub fn show_streaming_bubble(&self) -> bool {
        self.is_streaming && (!self.stream_content.is_empty() || !self.stream_reasoning.is_empty())
    }

    pub fn show_thinking_row(&self) -> bool {
        self.is_streaming && self.stream_content.is_empty() && self.stream_reasoning.is_empty()
    }

    pub fn effective_message(&self, index: usize) -> Option<AiChatMessage> {
        let message = self.messages.get(index)?.clone();
        let is_last = index + 1 == self.messages.len();
        if message.role == AiChatRole::Assistant
            && is_last
            && message.memory_used.is_empty()
            && !self.session_memory_used.is_empty()
        {
            let mut inherited = message;
            inherited.memory_used = self.session_memory_used.clone();
            Some(inherited)
        } else {
            Some(message)
        }
    }

    pub fn streaming_message(&self) -> AiChatMessage {
        let mut message = AiChatMessage::new(AiChatRole::Assistant, self.stream_content.clone());
        if !self.stream_reasoning.is_empty() {
            message = message.reasoning(self.stream_reasoning.clone());
        }
        if !self.stream_memory_used.is_empty() {
            message = message.memory_used(self.stream_memory_used.clone());
        } else if !self.session_memory_used.is_empty() {
            message = message.memory_used(self.session_memory_used.clone());
        }
        message
    }

    pub fn thinking_label(&self) -> String {
        match &self.stream_mcp_tool_name {
            Some(name) => {
                t("chat.callingMcpTool").replacen("{name}", &format_mcp_tool_display_name(name), 1)
            }
            None => t("chat.thinking").to_string(),
        }
    }

    pub fn bubble_state(&self, index: usize) -> &ChatBubbleState {
        self.bubble_states
            .get(index)
            .unwrap_or(&self.fallback_bubble_state)
    }

    pub fn bubble_state_mut(&mut self, index: usize) -> &mut ChatBubbleState {
        match self.bubble_states.get_mut(index) {
            Some(state) => state,
            None => &mut self.fallback_bubble_state,
        }
    }

    pub fn question_state(&self, index: usize) -> &QuestionBlockState {
        self.question_states
            .get(index)
            .unwrap_or(&self.fallback_question_state)
    }

    pub fn question_state_mut(&mut self, index: usize) -> &mut QuestionBlockState {
        match self.question_states.get_mut(index) {
            Some(state) => state,
            None => &mut self.fallback_question_state,
        }
    }

    pub fn streaming_bubble_state(&self) -> &ChatBubbleState {
        &self.streaming_bubble_state
    }

    pub fn streaming_bubble_state_mut(&mut self) -> &mut ChatBubbleState {
        &mut self.streaming_bubble_state
    }


    pub fn set_has_session(&mut self, has_session: bool) {
        self.has_session = has_session;
    }

    pub fn set_messages(&mut self, messages: Vec<AiChatMessage>) {
        let dialect = self.sql_dialect.clone();
        self.bubble_states = messages
            .iter()
            .map(|message| {
                let mut state = ChatBubbleState::default();
                state.sync_code_blocks(&message.content, &dialect);
                state
            })
            .collect();
        self.question_states = messages
            .iter()
            .map(|message| QuestionBlockState::new(&message.questions))
            .collect();
        self.messages = messages;
    }

    pub fn set_sql_dialect(&mut self, dialect: impl Into<String>) {
        self.sql_dialect = dialect.into();
    }

    pub fn set_streaming(&mut self, is_streaming: bool) {
        self.is_streaming = is_streaming;
    }

    pub fn set_stream_content(&mut self, content: impl Into<String>) {
        let content = content.into();
        self.streaming_bubble_state
            .sync_code_blocks(&content, &self.sql_dialect.clone());
        self.stream_content = content;
    }

    pub fn set_stream_reasoning(&mut self, reasoning: impl Into<String>) {
        self.stream_reasoning = reasoning.into();
    }

    pub fn set_stream_mcp_tool_name(&mut self, name: Option<String>) {
        self.stream_mcp_tool_name = name;
    }

    pub fn set_stream_memory_used(&mut self, memory: Vec<AiMemoryReference>) {
        self.stream_memory_used = memory;
    }

    pub fn set_session_memory_used(&mut self, memory: Vec<AiMemoryReference>) {
        self.session_memory_used = memory;
    }

    pub fn set_memory_candidate_count(&mut self, count: Option<u32>) {
        self.memory_candidate_count = count;
    }

    pub fn dismiss_memory_candidate(&mut self) {
        self.memory_candidate_count = None;
    }

    pub fn set_remember_notice(&mut self, notice: Option<String>) {
        self.remember_notice = notice;
    }

    pub fn dismiss_remember_notice(&mut self) {
        self.remember_notice = None;
    }

    pub fn on_scroll(&mut self, distance_from_bottom: f32) {
        self.at_bottom = distance_from_bottom <= AUTO_SCROLL_THRESHOLD;
        if self.at_bottom {
            self.unread_count = 0;
        }
    }

    pub(super) fn report_viewport(&mut self, at_bottom: bool) {
        let first = !std::mem::replace(&mut self.viewport_reported, true);
        if !first || !self.show_jump_to_bottom() {
            self.set_at_bottom(at_bottom);
        }
    }

    pub fn set_at_bottom(&mut self, at_bottom: bool) {
        self.at_bottom = at_bottom;
        if at_bottom {
            self.unread_count = 0;
        }
    }

    pub fn note_new_messages(&mut self, count: u32) {
        if !self.at_bottom {
            self.unread_count = self.unread_count.saturating_add(count);
        }
    }

    pub fn jump_to_bottom(&mut self) {
        self.at_bottom = true;
        self.unread_count = 0;
    }
}
