//! `AiChatPanel` message list — T009-S4, the fourth slice of T009.
//!
//! Ported from `packages/frontend/src/components/ai/AiChatPanel.tsx`
//! 642–790: the memory toasts, the scrollable message list with its
//! streaming placeholder, the scroll anchor, and the jump-to-bottom pill.
//! Messages render through S2's [`ChatBubble`]; the header (S3), the
//! input area and the panel shell are other slices. This file has no
//! `aiStore` wiring and is not mounted in `app.rs`'s `Section` dispatch.
//!
//! | React source | Rune item |
//! |---|---|
//! | memory toasts (642–680) | [`AiChatMessageList::toasts`] |
//! | message list + empty state (682–756) | [`AiChatMessageList::message_viewport`] |
//! | streaming bubble (727–740) | [`AiChatMessageListState::streaming_message`] |
//! | streaming thinking row (741–755) | [`AiChatMessageList::thinking_row`] |
//! | `useAutoScroll` (`hooks/useAutoScroll.ts`) | [`AiChatMessageListState`] (`on_scroll`, `jump_to_bottom`, `note_new_messages`) |
//! | scroll anchor `messages-end` (758) | `messages-end` element |
//! | jump-to-bottom pill (759–775) | [`AiChatMessageList::jump_pill`] |
//! | `formatMcpToolDisplayName` (88–91) | S1's [`format_mcp_tool_display_name`] |
//!
//! # State ownership
//!
//! Like S1–S3, the component is a pure render + event router: the caller
//! owns an [`AiChatMessageListState`] and passes it in as `&state` each
//! frame; presses call back into the caller, which drives the state
//! machine. Per-message [`ChatBubbleState`] and [`QuestionBlockState`]
//! live in parallel vectors on the list state, resized by
//! [`AiChatMessageListState::set_messages`]; the panel slice owns them
//! once it lands and seeds them the same way.
//!
//! # View-model boundary (aiStore slice T088 not done)
//!
//! * Messages, streaming fields, the session memory, both notices and the
//!   scroll position are plain fields on [`AiChatMessageListState`],
//!   seeded through its `set_*` methods; the panel slice wires them to
//!   the real store once T088 lands.
//! * `onRemember` is only reported through `on_remember` —
//!   `handleRemember`'s memory creation, its `chat.memoryDisabled` /
//!   `chat.remembered` / `chat.rememberFailed` notices and the 4s
//!   auto-clear (`window.setTimeout(…, 4000)`) live on the panel slice,
//!   which owns the timer (a `Tx::wake_after` like `ui/copyable.rs`).
//!   This slice renders whatever `remember_notice` holds, verbatim.
//! * The candidate notice is only the store's
//!   `{ requestId, count }` count (`stores/ai/types.ts:80`); dismissing
//!   only reports through `on_dismiss_memory_candidate` — the store's
//!   `dismissMemoryCandidateNotice` is the caller's job.
//! * Assistant message content is still S2's plain-text placeholder;
//!   `onInsertSql` / `onRunCode` / `onNewQuery` and `sqlDialect` are
//!   accepted and passed through to each bubble, stored only until T169.
//! * `sendMessage` (the questions submit) is only reported through
//!   `on_submit_questions` with the message index; the caller drives
//!   `QuestionBlockState::submit` and forwards the formatted payload.
//!   (React calls that prop `onAnswerQuestions` on the bubble; the list
//!   forwards the submit, it does not own the send.)
//!
//! # Key convention
//!
//! Keys are React's `data-testid` values verbatim where React has one:
//! `ai-memory-candidate-toast`, `ai-memory-remember-toast`,
//! `messages-end`, `jump-to-bottom`. Internal keys (no React testid)
//! are documented here so the panel slice can find them:
//! `ai-chat-message-list` (root), `ai-chat-message-list-toasts`,
//! `ai-memory-candidate-dismiss`, `ai-memory-remember-dismiss`,
//! `ai-chat-message-list-viewport` (the scroll viewport —
//! `Tx::scroll_to_bottom` targets this key),
//! `ai-chat-empty`, `ai-chat-streaming-thinking`,
//! `ai-chat-streaming-thinking-label`,
//! `ai-chat-jump-to-bottom-wrap`, `jump-to-bottom-count`, and one
//! `ai-chat-message-{i}` wrapper row per message (React keys bubbles by
//! `msg.id ?? i`; the wrapper carries the index so the panel slice can
//! locate a bubble without knowing its id).
//!
//! # Deliberate boundaries
//!
//! * **The unread pill is unreachable in React today, and stays that
//!   way here.** `useAutoScroll` initialises `unreadCount` to 0 and only
//!   ever resets it to 0 — nothing in the hook increments it, and
//!   `AiChatPanel` never calls the `useTrackUnread` helper that would.
//!   So `!atBottom && unreadCount > 0` is a dead gate in React as
//!   shipped. The VM mirrors it exactly: `unread_count` starts 0 and
//!   only [`AiChatMessageListState::note_new_messages`] (the
//!   `useTrackUnread` seam, for the panel slice to call when the store
//!   reports arrivals) increments it, only while away from the bottom.
//!   No increment is invented inside this slice.
//! * **`msg.memoryUsed: []` vs absent cannot be told apart.** React
//!   gates the session-memory inheritance on `msg.memoryUsed` being
//!   present — an empty array is truthy in JS, so a message that
//!   *carries* an empty list does not inherit. S2's `AiChatMessage`
//!   stores `memory_used: Vec<_>` with no absent/empty distinction, so
//!   this slice inherits whenever the list is empty. If a caller needs
//!   the distinction, `memory_used` must become `Option<Vec<_>>` — a
//!   panel-slice decision, not a silent change here.
//! * **The pill is stacked, not absolutely positioned.** React floats
//!   it `absolute bottom-24 left-1/2` over the list; Rune has no
//!   absolute overlay inside a column, so the pill renders as a centred
//!   row directly under the viewport. The panel slice may hoist it into
//!   the `layer` when it composes the panel.
//! * **Auto-scroll rides `stick_bottom`, not the `useEffect`.** React
//!   re-scrolls on every messages / `streamContent` change while
//!   `atBottom` (`requestAnimationFrame(jumpToBottom)`); the viewport's
//!   `ScrollSpec { stick_bottom: true }` is the same behaviour — growth
//!   keeps the bottom in view while pinned — without a per-frame effect.
//!   The 120pt threshold is `useAutoScroll`'s default, kept verbatim.
//! * **No session, no empty state.** React's `chatSession?.messages`
//!   is `undefined` before `initChat`, so the welcome line only renders
//!   once a session exists; [`AiChatMessageListState::has_session`]
//!   (default `true`) carries that `?.`.

// The panel view (a later T009 slice) is the production consumer; until it
// lands the component tests are the only callers, so the dead-code lint is
// silenced here rather than in a crate-wide allow.

use super::chat_actions::{activate, wire_button};
use crate::ui::button::KeyedButton;
use std::rc::Rc;

use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography;
use rune::{col, Color, El, ScrollSpec, TextEdit, Tx};
use rune_kit::{IconButton, IconButtonVariant};

use super::ai_chat_message_list_state::AiChatMessageListState;
use super::ai_message_content::AiMessageCodeWiring;
use super::chat_bubble::{AiChatMessage, AiChatRole, ChatBubble, ChatBubbleState};
use crate::i18n::t;
use crate::icons::{ICON_ARROW_DOWN, ICON_BOOK_OPEN, ICON_X};
use crate::ui::kit::{kit, KitBorder};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

/// `AiChatPanel`'s message list (`AiChatPanel.tsx:642–790`): the memory
/// toasts, the scrollable message list with its streaming placeholder,
/// the scroll anchor, and the jump-to-bottom pill. The caller owns the
/// [`AiChatMessageListState`] and wires the callbacks; the list itself
/// keeps no state.
pub struct AiChatMessageList<'a, S: 'static> {
    state: &'a AiChatMessageListState,
    sql_dialect: Option<String>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiChatMessageList<'_, S> {
        /// `AiMessageContent`'s `onInsertSql` (T169). Stored only.
        on_insert_sql(&mut S, &str);
        /// `AiMessageContent`'s `onRunCode` (T169). Stored only.
        on_run_code(&mut S, &str, &str);
        /// `AiMessageContent`'s `onNewQuery` (T169). Stored only.
        on_new_query(&mut S, &str);
        /// Called with the message index when a bubble's reasoning toggle is
        /// pressed; the caller drives
        /// [`AiChatMessageListState::bubble_state_mut`] +
        /// `ChatBubbleState::toggle_reasoning`.
        on_toggle_reasoning(&mut S, usize);
        /// Called with the message index when a bubble's tool toggle is
        /// pressed; the caller drives `ChatBubbleState::toggle_tool`.
        on_toggle_tool(&mut S, usize);
        /// Called with the message index when a bubble's memory chip is
        /// pressed; the caller drives `ChatBubbleState::toggle_memory`.
        on_toggle_memory(&mut S, usize);
        /// Called with the message index and reference when a
        /// `#memory-<reference>` citation is activated; the caller drives
        /// `ChatBubbleState::open_memory_citation`. No element calls this
        /// yet — the placeholder content has no links (see S2).
        on_cite_memory(&mut S, usize, &str);
        /// Called with the message when a bubble's remember button is
        /// pressed; the caller owns `handleRemember`.
        on_remember(&mut S, &AiChatMessage);
        /// The questions block's option toggle, with the message index; the
        /// caller drives `QuestionBlockState::toggle` on that message's state.
        on_toggle_question(&mut S, usize, &str, &str, bool);
        /// The questions block's custom-text edit accessor, with the message
        /// index; the caller returns that message's `QuestionBlockState`
        /// draft edit.
        on_custom_edit<'b, 'c>(&'b mut S, usize, &'c str) -> &'b mut TextEdit;
        /// The questions block's submit, with the message index; the caller
        /// drives `QuestionBlockState::submit` and forwards the payload to
        /// `sendMessage` (React's `onAnswerQuestions` on the bubble).
        on_submit_questions(&mut S, usize);
        /// Called when the memory-candidate toast's dismiss is pressed; the
        /// caller drives the store's `dismissMemoryCandidateNotice` (here:
        /// `AiChatMessageListState::dismiss_memory_candidate`).
        on_dismiss_memory_candidate(&mut S);
        /// Called when the remember toast's dismiss is pressed; the caller
        /// drives `AiChatMessageListState::dismiss_remember_notice`.
        on_dismiss_remember_notice(&mut S);
        /// Called when the jump-to-bottom pill is pressed; the caller drives
        /// [`AiChatMessageListState::jump_to_bottom`] and issues
        /// `tx.scroll_to_bottom("ai-chat-message-list-viewport")`.
        on_jump_to_bottom(&mut S, &mut Tx);
        /// Called with the viewport's at-bottom report; the caller drives
        /// [`AiChatMessageListState::set_at_bottom`].
        on_at_bottom(&mut S, bool);
        /// T167: the per-message code-block wiring factory — the factory
        /// receives the message index and returns that message's
        /// `AiMessageCodeWiring`. With this set (and only then) message
        /// bubbles render their assistant content through
        /// `AiMessageContent` instead of the plain placeholder.
        code_wiring(usize) -> AiMessageCodeWiring<S>;
        /// The host's clipboard write starter for a code segment's copy
        /// button: `(message index, code, request)`.
        on_copy_code(&mut S, usize, String, u64);
        /// A markdown link press in a message's content: `(message index,
        /// url)`.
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
        /// The SQL dialect for `AiMessageContent`'s code blocks (T169).
        /// Stored only until that slice lands.
        pub sql_dialect: impl Into<String> => Into::into => Some;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let mut root = layout::flexible_column("ai-chat-message-list").flex_height();
        if state.memory_candidate_count().is_some() || state.remember_notice().is_some() {
            root = root.child(self.toasts(dark));
        }
        root = root.child(self.message_viewport(dark, layer));
        if state.show_jump_to_bottom() {
            root = root.child(self.jump_pill(dark));
        }
        root
    }

    /// The memory toasts (`AiChatPanel.tsx:642–680`): the candidate toast
    /// above the remember toast, both with a `chat.dismiss` dismiss
    /// button. React's `space-y-1 px-3 pt-2` on the wrapping div.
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

    /// One toast row: a BookOpen glyph, the text, and the dismiss button.
    /// React's `text-[11px]` renders at the kit's 12pt `text_xsmall`
    /// (the kit type scale has no 11pt step, as in S3).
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

    /// The scrollable message list (`AiChatPanel.tsx:682–758`): the empty
    /// state, one [`ChatBubble`] per message, the streaming bubble or
    /// thinking row, and the `messages-end` anchor. `stick_bottom`
    /// carries React's auto-scroll-while-pinned effect (see module docs).
    fn message_viewport(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut list = layout::flexible_column("ai-chat-message-list-viewport")
            .flex_height()
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .scroll(ScrollSpec { stick_bottom: true });
        if let Some(on_at_bottom) = &self.callbacks.on_at_bottom {
            let report = Rc::clone(on_at_bottom);
            list = list.on_at_bottom(move |state: &mut S, at: bool| report(state, at));
        }
        if state.show_empty() {
            list = list.child(
                typography::caption(k, t("chat.welcome"))
                    .key("ai-chat-empty")
                    .wrap(),
            );
        }
        for index in 0..state.messages().len() {
            list = list.child(self.message_row(dark, index, layer));
        }
        if state.show_streaming_bubble() {
            list = list.child(self.streaming_bubble(dark, layer));
        } else if state.show_thinking_row() {
            list = list.child(self.thinking_row(dark));
        }
        // React's scroll anchor: an empty div the panel scrolls into view.
        list.child(rune::el().key("messages-end"))
    }

    /// One message row: the bubble for the effective message, wrapped so
    /// the panel slice can locate it by index. `isLastAssistant` is
    /// `role == assistant && last && !streaming` (`AiChatPanel.tsx:719–723`).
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

    /// The streaming bubble (`AiChatPanel.tsx:727–740`): no callbacks —
    /// React passes only the message, the dialect and `isStreaming`.
    fn streaming_bubble(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let message = state.streaming_message();
        let bubble_state = state.streaming_bubble_state();
        // No callbacks are attached to the streaming bubble (React passes
        // none), so the state type needs an explicit annotation.
        let mut bubble: ChatBubble<'_, S> = ChatBubble::new(&message, bubble_state).streaming(true);
        if let Some(dialect) = &self.sql_dialect {
            bubble = bubble.sql_dialect(dialect.clone());
        }
        layout::flexible_column("ai-chat-streaming-bubble").child(bubble.build(dark, layer))
    }

    /// The thinking row (`AiChatPanel.tsx:741–755`): an `md` spinner plus
    /// the thinking / calling-tool label. React's `text-xs` renders at
    /// the kit's 12pt `text_xsmall`.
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

    /// The jump-to-bottom pill (`AiChatPanel.tsx:759–775`): an ArrowDown
    /// glyph, the `chat.jumpToBottom` label and the unread-count badge.
    /// Stacked under the viewport instead of absolutely positioned —
    /// see the module docs. The press drives
    /// [`AiChatMessageListState::jump_to_bottom`] plus
    /// `tx.scroll_to_bottom("ai-chat-message-list-viewport")` through
    /// `on_jump_to_bottom`.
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
            // React's pill is a <button>: a Tab stop that fires on Enter.
            // A plain row is not one until `focusable` says so (the
            // filter-chip precedent).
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
