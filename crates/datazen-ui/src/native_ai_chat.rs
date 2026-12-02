//! Connect the mounted native chat drawer to the host's asynchronous stream.
use std::time::Duration;

use datazen_ui_api::native_ai_chat::{
    NativeAiChatRequest, NativeAiChatUpdate, NativeAiMessage, NativeAiRole,
};
use rune::Tx;

use crate::components::ai::{AiAgentMode, AiChatMessage, AiChatRole};
use crate::i18n::t;
use crate::AppState;

impl AppState {
    pub(crate) fn sync_native_ai_chat(&mut self, tx: &mut Tx) -> bool {
        if !self.desktop.supports_native_ai_chat() {
            return false;
        }
        let mut changed = false;
        for id in self.ai_chat_panel.take_cancelled_request_ids() {
            self.desktop.cancel_native_ai_chat(&id);
            if self.ai_chat_panel.request_id() == Some(id.as_str()) {
                self.finish_native_ai_chat(None);
                changed = true;
            }
        }
        for update in self.desktop.poll_native_ai_chat() {
            match update {
                NativeAiChatUpdate::Text { id, delta }
                    if self.ai_chat_panel.request_id() == Some(id.as_str()) =>
                {
                    let content = self.ai_chat_panel.list().stream_content().to_owned() + &delta;
                    self.ai_chat_panel.set_stream_content(content);
                    changed = true;
                }
                NativeAiChatUpdate::Finished { id, succeeded }
                    if self.ai_chat_panel.request_id() == Some(id.as_str()) =>
                {
                    self.finish_native_ai_chat(Some(succeeded));
                    changed = true;
                }
                _ => {}
            }
        }
        let sent = self.ai_chat_panel.take_sent_messages();
        if self.ai_chat_mounted {
            if let Some(message) = sent.into_iter().last() {
                let messages: Vec<_> = self
                    .ai_chat_panel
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
                let target = self.query_database_target().or_else(|| {
                    self.desktop
                        .native_query_database_context()
                        .map(|context| context.current)
                });
                let request = NativeAiChatRequest {
                    language: self.builtin_language(),
                    target,
                    agent: message.agent_mode == AiAgentMode::Agent,
                    messages,
                };
                if let Some(id) = self.desktop.begin_native_ai_chat(request) {
                    self.ai_chat_panel.set_request_id(Some(id));
                    self.ai_chat_panel.set_streaming(true);
                    self.ai_chat_panel.set_stream_content(String::new());
                } else {
                    self.finish_native_ai_chat(Some(false));
                }
                changed = true;
            }
        }
        if self.ai_chat_panel.request_id().is_some() {
            tx.wake_after(Duration::from_millis(35));
        }
        changed
    }

    fn finish_native_ai_chat(&mut self, succeeded: Option<bool>) {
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
