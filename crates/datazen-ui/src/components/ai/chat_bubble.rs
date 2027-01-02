

use super::chat_actions::{activate, wire_button};
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{Color, LoopSpec, TextEdit};

use super::ai_chat_panel::{AiQuestion, QuestionBlock, QuestionBlockState};
use super::ai_message_content::{AiMessageCodeWiring, AiMessageContent};
use crate::components::ai::ai_code_block_state::AiCodeBlockState;
use crate::icons::{ICON_BOOK_OPEN, ICON_SPARKLES, ICON_TOOLS};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiChatRole {
    System,
    User,
    Assistant,
    Tool,
}

pub use datazen_ui_api::AiMemoryReference;

#[derive(Clone, Debug, PartialEq)]
pub struct AiChatMessage {
    pub id: Option<String>,
    pub role: AiChatRole,
    pub content: String,
    pub reasoning: Option<String>,
    pub questions: Vec<AiQuestion>,
    pub cancelled: bool,
    pub memory_used: Vec<AiMemoryReference>,
}

impl AiChatMessage {
    pub fn new(role: AiChatRole, content: impl Into<String>) -> Self {
        Self {
            id: None,
            role,
            content: content.into(),
            reasoning: None,
            questions: Vec::new(),
            cancelled: false,
            memory_used: Vec::new(),
        }
    }

    crate::ui::setters! {
        pub id: impl Into<String> => Into::into => Some;
        pub reasoning: impl Into<String> => Into::into => Some;
        pub questions: Vec<AiQuestion>;
        pub cancelled: bool;
        pub memory_used: Vec<AiMemoryReference>;
    }
}

#[derive(Clone, Debug)]
pub struct ChatBubbleState {
    reasoning_open: bool,
    tool_collapsed: bool,
    memory_open: bool,
    memory_focused: Option<String>,
    code_blocks: Vec<AiCodeBlockState>,
}

impl Default for ChatBubbleState {
    fn default() -> Self {
        Self {
            reasoning_open: false,
            tool_collapsed: true,
            memory_open: false,
            memory_focused: None,
            code_blocks: Vec::new(),
        }
    }
}

impl ChatBubbleState {
    pub fn code_blocks(&self) -> &[AiCodeBlockState] {
        &self.code_blocks
    }

    pub fn code_blocks_mut(&mut self) -> &mut [AiCodeBlockState] {
        &mut self.code_blocks
    }

    pub fn sync_code_blocks(&mut self, content: &str, sql_dialect: &str) {
        let needed = crate::components::ai::ai_message_content::parse_message_segments(content)
            .iter()
            .filter(|segment| {
                matches!(
                    segment,
                    crate::components::ai::ai_message_content::MessageSegment::Code { .. }
                )
            })
            .count();
        while self.code_blocks.len() < needed {
            self.code_blocks.push(AiCodeBlockState::new(sql_dialect));
        }
        self.code_blocks.truncate(needed);
    }

    crate::state_macros::getters! {
        pub reasoning_open: bool;
        pub tool_collapsed: bool;
        pub memory_open: bool;
        pub memory_focused: Option<&str> => as_deref;
    }

    pub fn toggle_reasoning(&mut self) {
        self.reasoning_open = !self.reasoning_open;
    }

    pub fn toggle_tool(&mut self) {
        self.tool_collapsed = !self.tool_collapsed;
    }

    pub fn toggle_memory(&mut self) {
        self.memory_open = !self.memory_open;
    }

    pub fn open_memory_citation(&mut self, reference: &str) {
        self.memory_open = true;
        self.memory_focused = Some(reference.to_string());
    }

    pub fn has_reasoning(message: &AiChatMessage) -> bool {
        message
            .reasoning
            .as_deref()
            .is_some_and(|reasoning| !reasoning.is_empty())
    }

    pub fn is_tool_bubble(message: &AiChatMessage) -> bool {
        message.role == AiChatRole::Tool && !message.content.is_empty()
    }

    pub fn is_pulsing(message: &AiChatMessage, is_streaming: bool) -> bool {
        is_streaming && message.content.is_empty() && Self::has_reasoning(message)
    }

    pub fn has_questions(message: &AiChatMessage, is_streaming: bool) -> bool {
        message.role != AiChatRole::User && !is_streaming && !message.questions.is_empty()
    }

    pub fn show_remember(
        message: &AiChatMessage,
        is_streaming: bool,
        is_last_assistant: bool,
        has_on_remember: bool,
    ) -> bool {
        message.role != AiChatRole::User
            && is_last_assistant
            && !is_streaming
            && !message.content.is_empty()
            && has_on_remember
    }
}

pub struct ChatBubbleQuestions<'a, S: 'static> {
    state: &'a QuestionBlockState,
    on_toggle: Rc<dyn Fn(&mut S, &str, &str, bool)>,
    on_custom_edit: Rc<dyn for<'b, 'c> Fn(&'b mut S, &'c str) -> &'b mut TextEdit>,
    on_submit: Rc<dyn Fn(&mut S)>,
}

pub struct ChatBubble<'a, S: 'static> {
    message: &'a AiChatMessage,
    state: &'a ChatBubbleState,
    is_streaming: bool,
    is_last_assistant: bool,
    sql_dialect: Option<String>,
    questions: Option<ChatBubbleQuestions<'a, S>>,
    code_wiring: Option<AiMessageCodeWiring<S>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for ChatBubble<'_, S> {
        on_insert_sql(&mut S, &str);
        on_run_code(&mut S, &str, &str);
        on_new_query(&mut S, &str);
        on_toggle_reasoning(&mut S);
        on_toggle_tool(&mut S);
        on_toggle_memory(&mut S);
        on_cite_memory(&mut S, &str);
        on_remember(&mut S, &AiChatMessage);
        on_copy_code(&mut S, String, u64);
        on_open_link(&mut S, String);
    }
}

impl<'a, S: 'static> ChatBubble<'a, S> {
    pub fn new(message: &'a AiChatMessage, state: &'a ChatBubbleState) -> Self {
        Self {
            message,
            state,
            is_streaming: false,
            is_last_assistant: false,
            sql_dialect: None,
            callbacks: Default::default(),
            questions: None,
            code_wiring: None,
        }
    }

    pub fn streaming(mut self, is_streaming: bool) -> Self {
        self.is_streaming = is_streaming;
        self
    }

    pub fn last_assistant(mut self, is_last_assistant: bool) -> Self {
        self.is_last_assistant = is_last_assistant;
        self
    }

    crate::ui::setters! {
        pub sql_dialect: impl Into<String> => Into::into => Some;
        pub code_wiring: AiMessageCodeWiring<S> => Some;
    }

    pub fn with_questions(
        mut self,
        state: &'a QuestionBlockState,
        on_toggle: impl Fn(&mut S, &str, &str, bool) + 'static,
        on_custom_edit: impl for<'b, 'c> Fn(&'b mut S, &'c str) -> &'b mut TextEdit + 'static,
        on_submit: impl Fn(&mut S) + 'static,
    ) -> Self {
        self.questions = Some(ChatBubbleQuestions {
            state,
            on_toggle: Rc::new(on_toggle),
            on_custom_edit: Rc::new(on_custom_edit),
            on_submit: Rc::new(on_submit),
        });
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        if ChatBubbleState::is_tool_bubble(self.message) {
            return self.build_tool(dark);
        }
        self.build_message(dark, layer)
    }

    fn build_tool(self, dark: bool) -> El {
        let k = kit(dark);
        let collapsed = self.state.tool_collapsed;
        let label = format!(
            "{} {}",
            t("chat.toolRole"),
            t(if collapsed {
                "chat.collapsed"
            } else {
                "chat.expanded"
            })
        );
        let label_text = label.clone();
        let toggle = wire_button(
            button::small(label, ButtonVariant::Ghost)
                .icon(&ICON_TOOLS)
                .expanded(!collapsed)
                .label_with(move |font, _ink| k.muted_text(label_text, font))
                .build_keyed(k, "tool-role-toggle"),
            &self.callbacks.on_toggle_tool,
        );
        let mut root = crate::ui::layout::flexible_stack("chat-bubble", 4.0).child(toggle);
        if !collapsed {
            root = root.child(
                col()
                    .key("chat-bubble-tool-content")
                    .w_frac(0.9)
                    .min_w(0.0)
                    .ml(16.0)
                    .gap(4.0)
                    .px(12.0)
                    .py(8.0)
                    .framed(k, k.radius.md, k.c.layer_01)
                    .child(
                        typography::caption(k, self.message.content.clone())
                            .key("chat-bubble-tool-content-text")
                            .wrap(),
                    ),
            );
        }
        root
    }

    fn build_message(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let message = self.message;
        let is_user = message.role == AiChatRole::User;
        let pulsing = ChatBubbleState::is_pulsing(message, self.is_streaming);

        let mut body = col()
            .key("chat-bubble-body")
            .min_w(0.0)
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(k.radius.md)
            .fill(if is_user {
                k.alpha(k.c.bg_accent, 0.20)
            } else {
                k.c.layer_01
            });
        if is_user {
            body = body.self_end();
        } else if self.code_wiring.is_some() {
            body = body.w_full();
        } else {
            body = body.self_start();
        }
        if pulsing {
            body = body.looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0));
        }

        if ChatBubbleState::has_reasoning(message) {
            body = body.child(self.reasoning_section(dark));
        }

        body.push_if(!message.content.is_empty(), || {
            self.content_section(dark, layer)
        });

        if !is_user && !message.memory_used.is_empty() {
            body = body.child(self.memory_section(dark));
        }

        if ChatBubbleState::show_remember(
            message,
            self.is_streaming,
            self.is_last_assistant,
            self.callbacks.on_remember.is_some(),
        ) {
            body = body.child(self.remember_button(dark));
        }

        if message.content.is_empty()
            && self.is_streaming
            && ChatBubbleState::has_reasoning(message)
        {
            body = body.child(
                Spinner::new("chat-bubble-thinking")
                    .size(SpinnerSize::Sm)
                    .tone(SpinnerTone::Muted)
                    .label(t("chat.thinking"))
                    .build(dark),
            );
        }

        if message.cancelled {
            body = body
                .child(typography::caption(k, t("chat.cancelled")).key("chat-message-cancelled"));
        }

        let mut row_el = crate::ui::layout::flexible_row("chat-bubble-row");
        if is_user {
            row_el = row_el.justify_end();
        }
        row_el = row_el.child(
            col()
                .key("chat-bubble-slot")
                .w_frac(0.9)
                .min_w(0.0)
                .child(body),
        );

        let mut root = crate::ui::layout::flexible_stack("chat-bubble", 8.0);
        root = root.child(row_el);

        if ChatBubbleState::has_questions(message, self.is_streaming) && self.is_last_assistant {
            if let Some(questions) = self.questions {
                let block = QuestionBlock::new(message.questions.clone(), questions.state)
                    .on_toggle(move |state: &mut S, qid, oid, multi| {
                        (questions.on_toggle)(state, qid, oid, multi);
                    })
                    .on_custom_edit(move |state: &mut S, qid: &str| {
                        (questions.on_custom_edit)(state, qid)
                    })
                    .on_submit(move |state: &mut S| {
                        (questions.on_submit)(state);
                    })
                    .build(dark);
                root = root.child(block);
            }
        }
        root
    }

    fn reasoning_section(&self, dark: bool) -> El {
        let k = kit(dark);
        let open = self.state.reasoning_open;
        let label = t("chat.reasoning").to_string();
        let toggle = wire_button(
            button::small(label.clone(), ButtonVariant::Ghost)
                .icon(&ICON_SPARKLES)
                .expanded(open)
                .label_with(move |font, _ink| k.muted_text(label, font))
                .build_keyed(k, "chat-bubble-reasoning"),
            &self.callbacks.on_toggle_reasoning,
        );
        let mut section = col()
            .key("chat-bubble-reasoning-section")
            .min_w(0.0)
            .gap(4.0)
            .child(toggle);
        if open {
            let reasoning = self.message.reasoning.clone().unwrap_or_default();
            section = section.child(
                col()
                    .key("chat-bubble-reasoning-text-wrap")
                    .min_w(0.0)
                    .ml(4.0)
                    .pl(8.0)
                    .child(
                        typography::caption(k, reasoning)
                            .key("chat-bubble-reasoning-text")
                            .wrap(),
                    ),
            );
        }
        section
    }

    fn content_section(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let is_user = self.message.role == AiChatRole::User;
        let content = text(self.message.content.clone())
            .key("chat-bubble-content")
            .font(k.ty.text_xsmall)
            .color(if is_user {
                k.c.text_base
            } else {
                k.c.text_muted
            })
            .wrap();
        if is_user {
            return content;
        }
        if let Some(wiring) = self.code_wiring.clone() {
            let mut builder = AiMessageContent::<S>::new(self.message.content.clone(), wiring)
                .is_streaming(self.is_streaming)
                .key("chat-bubble-content-ai");
            if let Some(dialect) = self.sql_dialect.clone() {
                builder = builder.sql_dialect(dialect);
            }
            let references: Vec<String> = self
                .message
                .memory_used
                .iter()
                .map(|memory| memory.reference.clone())
                .collect();
            if !references.is_empty() {
                builder = builder.memory_references(references);
            }
            if let Some(on_insert_sql) = self.callbacks.on_insert_sql.clone() {
                builder =
                    builder.on_insert_sql(move |s: &mut S, code: String| on_insert_sql(s, &code));
            }
            if let Some(on_run_code) = self.callbacks.on_run_code.clone() {
                builder = builder.on_run_code(move |s: &mut S, code: String, language: String| {
                    on_run_code(s, &code, &language);
                });
            }
            if let Some(on_new_query) = self.callbacks.on_new_query.clone() {
                builder =
                    builder.on_new_query(move |s: &mut S, code: String| on_new_query(s, &code));
            }
            if let Some(on_copy_code) = self.callbacks.on_copy_code.clone() {
                builder = builder.on_copy_code(move |s: &mut S, code: String, request: u64| {
                    on_copy_code(s, code, request);
                });
            }
            if let Some(on_cite_memory) = self.callbacks.on_cite_memory.clone() {
                builder = builder.on_cite_memory(move |s: &mut S, reference: String| {
                    on_cite_memory(s, &reference);
                });
            }
            if let Some(on_open_link) = self.callbacks.on_open_link.clone() {
                builder = builder.on_open_link(move |s: &mut S, url: String| on_open_link(s, url));
            }
            return builder.build(self.state.code_blocks(), dark, layer);
        }
        col()
            .key("chat-bubble-content-placeholder")
            .min_w(0.0)
            .child(content)
    }

    fn memory_section(&self, dark: bool) -> El {
        let k = kit(dark);
        let open = self.state.memory_open;
        let count = self.message.memory_used.len();
        let label = t("chat.memory.used").replacen("{count}", &count.to_string(), 1);
        let label_text = label.clone();
        let chip = wire_button(
            button::small(label, ButtonVariant::Ghost)
                .icon(&ICON_BOOK_OPEN)
                .expanded(open)
                .label_with(move |font, _ink| k.muted_text(label_text, font))
                .build_keyed(k, "ai-memory-chip"),
            &self.callbacks.on_toggle_memory,
        );
        let mut section = col()
            .key("chat-bubble-memory-section")
            .min_w(0.0)
            .gap(4.0)
            .child(chip);
        if open {
            let mut list = col().key("ai-memory-expanded").min_w(0.0).gap(2.0);
            for memory in &self.message.memory_used {
                let focused =
                    self.state.memory_focused.as_deref() == Some(memory.reference.as_str());
                let reference = format!("[{}]", memory.reference);
                let detail = format!("{} · {}", memory.kind, memory.scope);
                list = list.child(
                    crate::ui::layout::control_group(
                        format!("ai-memory-item-{}", memory.reference),
                        4.0,
                    )
                    .min_w(0.0)
                    .px(6.0)
                    .py(4.0)
                    .radius(k.radius.sm)
                    .focus_selected(focused)
                    .fill(if focused {
                        k.alpha(k.c.text_accent, 0.15)
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(
                        typography::muted_code(k, reference)
                            .key(format!("ai-memory-item-{}-reference", memory.reference)),
                    )
                    .child(
                        typography::compact(k, memory.subject.clone())
                            .key(format!("ai-memory-item-{}-subject", memory.reference))
                            .wrap()
                            .min_w(0.0)
                            .shrink(),
                    )
                    .child(
                        typography::faint_caption(k, detail)
                            .key(format!("ai-memory-item-{}-detail", memory.reference)),
                    ),
                );
            }
            section = section.child(list);
        }
        section
    }

    fn remember_button(&self, dark: bool) -> El {
        let k = kit(dark);
        let label = t("chat.rememberThis").to_string();
        let label_text = label.clone();
        let Some(on_remember) = &self.callbacks.on_remember else {
            return col().min_w(0.0);
        };
        let remember = Rc::clone(on_remember);
        let message = self.message.clone();
        let button = button::small(label, ButtonVariant::Ghost)
            .icon(&ICON_BOOK_OPEN)
            .label_with(move |font, _ink| k.muted_text(label_text, font))
            .build_keyed(k, "ai-memory-remember");
        activate(button, move |s, _| remember(s, &message))
    }
}
