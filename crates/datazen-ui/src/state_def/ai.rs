use crate::components::ai::{
    AiChatMessage, AiChatPanelState, AiChatRole, AiPendingDraft, AiWriteProposalHostState,
};
use crate::i18n::t;

crate::state_macros::state_with_defaults! {
    pub struct AiStore {
        pub ai_chat_open: bool,
        pub ai_chat_panel: AiChatPanelState = AiChatPanelState::new(String::new()),
        pub(crate) native_ai_profiles: crate::views::native_ai_profiles::NativeAiSettings,
        pub(crate) ai_workflow_history: crate::views::compact_history::CompactHistory,
        pub ai_pending_draft: Option<AiPendingDraft>,
        pub ai_draft_acks_applied: usize,
        pub ai_draft_last_issue: Option<(String, bool, bool)>,
        pub ai_chat_mounted: bool,
        pub ai_write_proposal: AiWriteProposalHostState = AiWriteProposalHostState::new(),
    }
}

impl AiStore {
    pub(crate) fn toggle_chat(&mut self) {
        let open = !self.ai_chat_open;
        if open {
            self.ai_draft_last_issue = None;
        }
        self.ai_chat_open = open;
    }

    pub(crate) fn open_draft(&mut self, draft: AiPendingDraft) {
        self.ai_pending_draft = Some(draft);
        if !self.ai_chat_open {
            self.ai_chat_open = true;
            self.ai_draft_last_issue = None;
        }
    }

    pub(crate) fn sync_memory_preference(&mut self) -> bool {
        let enabled = self.native_ai_profiles.memory_enabled();
        if self.ai_chat_panel.memory_enabled() == enabled {
            return false;
        }
        self.ai_chat_panel.set_memory_enabled(enabled);
        true
    }

    pub(crate) fn sync_pending_draft(&mut self) -> bool {
        let mut changed = false;
        if let Some(draft) = self.ai_pending_draft.clone() {
            let input_empty = self.ai_chat_panel.area().input_text().trim().is_empty();
            let issue = (
                draft.request_id.clone(),
                input_empty,
                self.ai_chat_panel.is_configured(),
            );
            if self.ai_draft_last_issue.as_ref() != Some(&issue) {
                self.ai_draft_last_issue = Some(issue);
                let input_before = self.ai_chat_panel.area().input_text().to_string();
                let conflict_before = self
                    .ai_chat_panel
                    .area()
                    .pending_conflict()
                    .map(|pending| pending.request_id.clone());
                self.ai_chat_panel.handle_draft_request(Some(&draft));
                let input_after = self.ai_chat_panel.area().input_text().to_string();
                let conflict_after = self
                    .ai_chat_panel
                    .area()
                    .pending_conflict()
                    .map(|pending| pending.request_id.clone());
                if input_after != input_before || conflict_after != conflict_before {
                    changed = true;
                }
            }
        }
        changed
    }

    pub(crate) fn consume_draft_acks(&mut self) -> bool {
        let mut changed = false;
        let acks = self.ai_chat_panel.consumed_draft_ids();
        if acks.len() > self.ai_draft_acks_applied {
            let fresh = &acks[self.ai_draft_acks_applied..];
            if let Some(draft) = &self.ai_pending_draft {
                if fresh.iter().any(|id| id == &draft.request_id) {
                    self.ai_pending_draft = None;
                    self.ai_draft_last_issue = None;
                    changed = true;
                }
            }
            self.ai_draft_acks_applied = acks.len();
        }
        changed
    }

    pub(crate) fn finish_chat(&mut self, succeeded: Option<bool>) {
        let content = self.ai_chat_panel.list().stream_content().to_owned();
        self.ai_chat_panel.set_stream_content(String::new());
        self.ai_chat_panel.set_streaming(false);
        self.ai_chat_panel.set_request_id(None);
        let mut messages = self.ai_chat_panel.list().messages().to_vec();
        match succeeded {
            Some(false) => messages.push(AiChatMessage::new(
                AiChatRole::Assistant,
                t("ai.nativeChatFailed"),
            )),
            _ if !content.is_empty() => {
                let mut message = AiChatMessage::new(AiChatRole::Assistant, content);
                message.cancelled = succeeded.is_none();
                messages.push(message);
            }
            _ => return,
        }
        self.ai_chat_panel.set_messages(messages);
    }
}
