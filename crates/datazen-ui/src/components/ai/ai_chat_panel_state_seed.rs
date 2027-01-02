

use super::ai_chat_header::{AiProfile, AiPromptTemplate};
use super::ai_chat_panel_state::AiChatPanelState;
use super::chat_bubble::{AiChatMessage, AiMemoryReference};

impl AiChatPanelState {

    pub fn set_messages(&mut self, messages: Vec<AiChatMessage>) {
        let added = messages
            .len()
            .saturating_sub(self.list_mut().messages().len());
        self.list_mut().set_messages(messages);
        let empty = self.list().messages().is_empty();
        self.header_mut().set_has_messages(!empty);
        if added > 0 {
            self.list_mut().note_new_messages(added as u32);
        }
    }

    pub fn set_streaming(&mut self, is_streaming: bool) {
        if is_streaming && !self.list_mut().has_session() {
            return;
        }
        self.list_mut().set_streaming(is_streaming);
        self.area_mut().set_streaming(is_streaming);
    }

    pub fn set_stream_content(&mut self, content: impl Into<String>) {
        self.list_mut().set_stream_content(content);
    }

    pub fn set_stream_reasoning(&mut self, reasoning: impl Into<String>) {
        self.list_mut().set_stream_reasoning(reasoning);
    }

    pub fn set_stream_mcp_tool_name(&mut self, name: Option<String>) {
        self.list_mut().set_stream_mcp_tool_name(name);
    }

    pub fn set_stream_memory_used(&mut self, memory: Vec<AiMemoryReference>) {
        self.list_mut().set_stream_memory_used(memory);
    }

    pub fn set_session_memory_used(&mut self, memory: Vec<AiMemoryReference>) {
        self.list_mut().set_session_memory_used(memory);
    }

    pub fn set_memory_candidate_count(&mut self, count: Option<u32>) {
        self.list_mut().set_memory_candidate_count(count);
    }

    pub fn dismiss_memory_candidate(&mut self) {
        self.list_mut().dismiss_memory_candidate();
    }

    pub fn dismiss_remember_notice(&mut self) {
        self.list_mut().dismiss_remember_notice();
    }

    pub fn set_session_migration_error(&mut self, error: Option<String>) {
        self.header_mut()
            .set_session_migration_error(error.filter(|value| !value.is_empty()));
    }

    pub fn set_session_migration_success(&mut self, count: u32) {
        self.header_mut().set_session_migration_success(count);
    }

    pub fn set_share_error(&mut self, error: Option<String>) {
        self.header_mut()
            .set_share_error(error.filter(|value| !value.is_empty()));
    }

    pub fn set_can_share(&mut self, can_share: bool) {
        self.header_mut().set_can_share(can_share);
    }

    pub fn set_sharing(&mut self, sharing: bool) {
        self.header_mut().set_sharing(sharing);
    }

    pub fn set_templates(&mut self, templates: Vec<AiPromptTemplate>) {
        self.header_mut().set_templates(templates);
    }

    pub fn set_profiles(&mut self, profiles: Vec<AiProfile>) {
        self.header_mut().set_profiles(profiles);
    }

    pub fn set_active_profile_id(&mut self, profile_id: impl Into<String>) {
        self.header_mut().set_active_profile_id(profile_id);
    }
}
