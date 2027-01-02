
use crate::components::ai::AiChatPanel;
use crate::constants::*;
use crate::splitter;
use crate::state_def::AppState;
use rune::tok;
use rune::{col, row, El};

pub fn ai_chat_aside(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let width =
        splitter::splitter_size(state, AI_SIDEBAR_WIDTH_KEY, AI_SIDEBAR_WIDTH_DEFAULT) as f32;
    let handle = splitter::splitter_handle_reversed(
        state,
        AI_SIDEBAR_WIDTH_KEY,
        splitter::SplitAxis::Vertical,
        AI_SIDEBAR_WIDTH_MIN,
        AI_SIDEBAR_WIDTH_MAX,
        AI_SIDEBAR_WIDTH_DEFAULT,
    );
    let panel = AiChatPanel::new(&state.ai.ai_chat_panel)
        .panel_mut(|state: &mut AppState| &mut state.ai.ai_chat_panel)
        .workflow_configured(state.ai.native_ai_profiles.configured())
        .workflow_content(super::workflow::compact_history::mount(state, dark, layer))
        .on_insert_sql(AppState::insert_ai_sql)
        .on_new_query(AppState::open_ai_new_query)
        .on_open_settings(|state: &mut AppState| state.open_settings(Some("ai")))
        .build(dark, layer);
    row().key("ai-chat-aside").h_full().child(handle).child(
        col()
            .key("ai-chat-aside-body")
            .w(width)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(theme.bg)
            .child(panel),
    )
}
