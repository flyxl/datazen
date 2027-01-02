use std::time::Duration;

use datazen_ui_api::native_ai_chat::{
    NativeAiChatRequest, NativeAiChatUpdate, NativeAiMessage, NativeAiRole,
};
use rune::Tx;

use crate::components::ai::{AiAgentMode, AiChatRole};
use crate::AppState;

impl AppState {
    pub(crate) fn sync_native_ai_chat(&mut self, tx: &mut Tx) -> bool {
        if !self.desktop.supports_native_ai_chat() {
            return false;
        }
        let mut changed = false;
        for id in self.ai.ai_chat_panel.take_cancelled_request_ids() {
            self.desktop.cancel_native_ai_chat(&id);
            if self.ai.ai_chat_panel.request_id() == Some(id.as_str()) {
                self.ai.finish_chat(None);
                changed = true;
            }
        }
        for update in self.desktop.poll_native_ai_chat() {
            match update {
                NativeAiChatUpdate::Text { id, delta }
                    if self.ai.ai_chat_panel.request_id() == Some(id.as_str()) =>
                {
                    let content = self.ai.ai_chat_panel.list().stream_content().to_owned() + &delta;
                    self.ai.ai_chat_panel.set_stream_content(content);
                    changed = true;
                }
                NativeAiChatUpdate::Finished { id, succeeded }
                    if self.ai.ai_chat_panel.request_id() == Some(id.as_str()) =>
                {
                    self.ai.finish_chat(Some(succeeded));
                    changed = true;
                }
                _ => {}
            }
        }
        let sent = self.ai.ai_chat_panel.take_sent_messages();
        if self.ai.ai_chat_mounted {
            if let Some(message) = sent.into_iter().last() {
                let messages: Vec<_> = self
                    .ai.ai_chat_panel
                    .list()
                    .messages()
                    .iter()
                    .filter_map(|item| {
                        let role = match item.role {
                            AiChatRole::User => NativeAiRole::User,
                            AiChatRole::Assistant if !item.cancelled => NativeAiRole::Assistant,
                            _ => return None,
                        };
                        Some(NativeAiMessage {
                            role,
                            text: item.content.clone(),
                        })
                    })
                    .collect();
                let request = NativeAiChatRequest {
                    language: self.builtin_language(),
                    connection_id: self.connection.desktop_connection.clone(),
                    target: self.query_database_target(),
                    agent: message.agent_mode == AiAgentMode::Agent,
                    messages,
                };
                if let Some(id) = self.desktop.begin_native_ai_chat(request) {
                    self.ai.ai_chat_panel.set_request_id(Some(id));
                    self.ai.ai_chat_panel.set_streaming(true);
                    self.ai.ai_chat_panel.set_stream_content(String::new());
                } else {
                    self.ai.finish_chat(Some(false));
                }
                changed = true;
            }
        }
        if self.ai.ai_chat_panel.request_id().is_some() {
            tx.wake_after(Duration::from_millis(35));
        }
        changed
    }
}
