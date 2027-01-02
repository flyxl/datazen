

use super::chat_actions::{activate, wire_button};
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{Color, ScrollSpec, TextEdit};
use rune_kit::{IconButton, IconButtonVariant};

use super::ai_chat_message_list_state::AiChatMessageListState;
use super::ai_message_content::AiMessageCodeWiring;
use super::chat_bubble::{AiChatMessage, AiChatRole, ChatBubble, ChatBubbleState};
use crate::icons::{ICON_ARROW_DOWN, ICON_BOOK_OPEN, ICON_X};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

pub struct AiChatMessageList<'a, S: 'static> {
    state: &'a AiChatMessageListState,
    sql_dialect: Option<String>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiChatMessageList<'_, S> {
        on_insert_sql(&mut S, &str);
        on_run_code(&mut S, &str, &str);
        on_new_query(&mut S, &str);
        on_toggle_reasoning(&mut S, usize);
        on_toggle_tool(&mut S, usize);
        on_toggle_memory(&mut S, usize);
        on_cite_memory(&mut S, usize, &str);
        on_remember(&mut S, &AiChatMessage);
        on_toggle_question(&mut S, usize, &str, &str, bool);
        on_custom_edit<'b, 'c>(&'b mut S, usize, &'c str) -> &'b mut TextEdit;
        on_submit_questions(&mut S, usize);
        on_dismiss_memory_candidate(&mut S);
        on_dismiss_remember_notice(&mut S);
        on_jump_to_bottom(&mut S, &mut Tx);
        on_at_bottom(&mut S, bool);
        code_wiring(usize) -> AiMessageCodeWiring<S>;
        on_copy_code(&mut S, usize, String, u64);
        on_open_link(&mut S, usize, String);
    }
}

impl<'a, S: 'static> AiChatMessageList<'a, S> {
    pub fn new(state: &'a AiChatMessageListState) -> Self {
        Self {
            state,
            sql_dialect: None,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub sql_dialect: impl Into<String> => Into::into => Some;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let mut root = layout::flexible_column("ai-chat-message-list").flex_height();
        if state.memory_candidate_count().is_some() || state.remember_notice().is_some() {
            root = root.child(self.toasts(dark));
        }
        root = root.child(self.message_viewport(dark, layer));
        root.push_if(state.show_jump_to_bottom(), || self.jump_pill(dark));
        root
    }

    fn toasts(&self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut toasts = layout::flexible_stack("ai-chat-message-list-toasts", 4.0)
            .px(12.0)
            .pt(8.0);
        if let Some(count) = state.memory_candidate_count() {
            let message = t("chat.memoryCandidates").replacen("{count}", &count.to_string(), 1);
            toasts = toasts.child(self.toast_row(
                dark,
                "ai-memory-candidate-toast",
                "ai-memory-candidate-dismiss",
                message,
                k.alpha(k.c.text_accent, 0.05),
                k.alpha(k.c.text_accent, 0.30),
                &self.callbacks.on_dismiss_memory_candidate,
            ));
        }
        if let Some(notice) = state.remember_notice() {
            toasts = toasts.child(self.toast_row(
                dark,
                "ai-memory-remember-toast",
                "ai-memory-remember-dismiss",
                notice.to_string(),
                k.c.layer_01,
                k.c.border_base,
                &self.callbacks.on_dismiss_remember_notice,
            ));
        }
        toasts
    }

    fn toast_row(
        &self,
        dark: bool,
        key: &str,
        dismiss_key: &str,
        message: String,
        fill: Color,
        border: Color,
        on_dismiss: &Option<Rc<dyn Fn(&mut S)>>,
    ) -> El {
        let k = kit(dark);
        let dismiss_label = t("chat.dismiss").to_string();
        let dismiss = wire_button(
            IconButton::new(&ICON_X)
                .variant(IconButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .label(dismiss_label.clone())
                .help(dismiss_label)
                .build_keyed(k, dismiss_key.to_string()),
            on_dismiss,
        );
        layout::flexible_row(key.to_string())
            .center_y()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .radius(k.radius.sm)
            .border(1.0, border)
            .fill(fill)
            .child(
                rune::icon(&ICON_BOOK_OPEN, 12.0)
                    .color(k.c.text_accent)
                    .key(format!("{key}-icon")),
            )
            .child(
                typography::caption(k, message)
                    .key(format!("{key}-text"))
                    .wrap()
                    .min_w(0.0)
                    .shrink(),
            )
            .child(dismiss)
    }

    fn message_viewport(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut list = layout::flexible_column("ai-chat-message-list-viewport")
            .flex_height()
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .scroll(ScrollSpec::stick_bottom());
        if let Some(on_at_bottom) = &self.callbacks.on_at_bottom {
            let report = Rc::clone(on_at_bottom);
            list = list.on_at_bottom(move |state: &mut S, at: bool| report(state, at));
        }
        list.push_if(state.show_empty(), || {
            typography::caption(k, t("chat.welcome"))
                .key("ai-chat-empty")
                .wrap()
        });
        for index in 0..state.messages().len() {
            list = list.child(self.message_row(dark, index, layer));
        }
        if state.show_streaming_bubble() {
            list = list.child(self.streaming_bubble(dark, layer));
        } else if state.show_thinking_row() {
            list = list.child(self.thinking_row(dark));
        }
        list.child(rune::el().key("messages-end"))
    }

    fn message_row(&self, dark: bool, index: usize, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let Some(message) = state.effective_message(index) else {
            return col().min_w(0.0);
        };
        let is_last_assistant = message.role == AiChatRole::Assistant
            && index + 1 == state.messages().len()
            && !state.is_streaming();
        let bubble_state = state.bubble_state(index);
        let mut bubble = ChatBubble::new(&message, bubble_state).last_assistant(is_last_assistant);
        if let Some(dialect) = &self.sql_dialect {
            bubble = bubble.sql_dialect(dialect.clone());
        }
        if let Some(on_insert_sql) = &self.callbacks.on_insert_sql {
            let f = Rc::clone(on_insert_sql);
            bubble = bubble.on_insert_sql(move |state: &mut S, sql: &str| f(state, sql));
        }
        if let Some(on_run_code) = &self.callbacks.on_run_code {
            let f = Rc::clone(on_run_code);
            bubble = bubble
                .on_run_code(move |state: &mut S, sql: &str, dialect: &str| f(state, sql, dialect));
        }
        if let Some(on_new_query) = &self.callbacks.on_new_query {
            let f = Rc::clone(on_new_query);
            bubble = bubble.on_new_query(move |state: &mut S, sql: &str| f(state, sql));
        }
        if let Some(on_toggle) = &self.callbacks.on_toggle_reasoning {
            let f = Rc::clone(on_toggle);
            bubble = bubble.on_toggle_reasoning(move |state: &mut S| f(state, index));
        }
        if let Some(on_toggle) = &self.callbacks.on_toggle_tool {
            let f = Rc::clone(on_toggle);
            bubble = bubble.on_toggle_tool(move |state: &mut S| f(state, index));
        }
        if let Some(on_toggle) = &self.callbacks.on_toggle_memory {
            let f = Rc::clone(on_toggle);
            bubble = bubble.on_toggle_memory(move |state: &mut S| f(state, index));
        }
        if let Some(on_cite) = &self.callbacks.on_cite_memory {
            let f = Rc::clone(on_cite);
            bubble = bubble
                .on_cite_memory(move |state: &mut S, reference: &str| f(state, index, reference));
        }
        if let Some(on_remember) = &self.callbacks.on_remember {
            let f = Rc::clone(on_remember);
            bubble =
                bubble.on_remember(move |state: &mut S, message: &AiChatMessage| f(state, message));
        }
        if let Some(factory) = &self.callbacks.code_wiring {
            let wiring = factory(index);
            bubble = bubble.code_wiring(wiring);
        }
        if let Some(on_copy_code) = &self.callbacks.on_copy_code {
            let f = Rc::clone(on_copy_code);
            bubble = bubble.on_copy_code(move |state: &mut S, code: String, request: u64| {
                f(state, index, code, request);
            });
        }
        if let Some(on_open_link) = &self.callbacks.on_open_link {
            let f = Rc::clone(on_open_link);
            bubble = bubble.on_open_link(move |state: &mut S, url: String| f(state, index, url));
        }
        if is_last_assistant && ChatBubbleState::has_questions(&message, false) {
            if let (Some(on_toggle), Some(on_custom_edit), Some(on_submit)) = (
                self.callbacks.on_toggle_question.as_ref(),
                self.callbacks.on_custom_edit.as_ref(),
                self.callbacks.on_submit_questions.as_ref(),
            ) {
                let on_toggle = Rc::clone(on_toggle);
                let on_custom_edit = Rc::clone(on_custom_edit);
                let on_submit = Rc::clone(on_submit);
                let question_state = state.question_state(index);
                bubble = bubble.with_questions(
                    question_state,
                    move |state: &mut S, qid, oid, multi| on_toggle(state, index, qid, oid, multi),
                    move |state: &mut S, qid: &str| on_custom_edit(state, index, qid),
                    move |state: &mut S| on_submit(state, index),
                );
            }
        }
        layout::flexible_column(format!("ai-chat-message-{index}")).child(bubble.build(dark, layer))
    }

    fn streaming_bubble(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let message = state.streaming_message();
        let bubble_state = state.streaming_bubble_state();
        let mut bubble: ChatBubble<'_, S> = ChatBubble::new(&message, bubble_state).streaming(true);
        if let Some(dialect) = &self.sql_dialect {
            bubble = bubble.sql_dialect(dialect.clone());
        }
        layout::flexible_column("ai-chat-streaming-bubble").child(bubble.build(dark, layer))
    }

    fn thinking_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let label = self.state.thinking_label();
        layout::flexible_row("ai-chat-streaming-thinking")
            .center_y()
            .gap(8.0)
            .py(8.0)
            .child(
                Spinner::new("ai-chat-streaming-thinking-spinner")
                    .size(SpinnerSize::Md)
                    .tone(SpinnerTone::Muted)
                    .build(dark),
            )
            .child(typography::caption(k, label).key("ai-chat-streaming-thinking-label"))
    }

    fn jump_pill(&self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let count = state.unread_count().to_string();
        let label = t("chat.jumpToBottom").to_string();
        let pill = layout::control_group("jump-to-bottom", 6.0)
            .px(12.0)
            .py(6.0)
            .framed(k, crate::ui::BUTTON_RADIUS, k.c.layer_01)
            .role("button")
            .focusable(true)
            .child(
                rune::icon(&ICON_ARROW_DOWN, 12.0)
                    .color(k.c.text_muted)
                    .key("jump-to-bottom-icon"),
            )
            .child(typography::compact(k, label).key("jump-to-bottom-label"))
            .child(typography::accent_caption(k, count).key("jump-to-bottom-count"));
        let wired = match self.callbacks.on_jump_to_bottom.clone() {
            Some(action) => activate(pill, move |s, tx| action(s, tx)),
            None => pill,
        };
        layout::flexible_row("ai-chat-jump-to-bottom-wrap")
            .justify_center()
            .py(4.0)
            .child(wired)
    }
}
