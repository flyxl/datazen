

use std::rc::Rc;

use crate::ui::prelude::*;
use rune::ScrollSpec;

use super::ai_chat_header::{AiChatHeader, AiChatTab};
use super::ai_chat_input_area::AiChatInputArea;
use super::ai_chat_message_list::AiChatMessageList;
use super::ai_chat_panel_state::AiChatPanelState;
use super::ai_message_content::AiMessageCodeWiring;
use crate::components::ai::ai_code_block_state::SqlDialect;
use crate::icons::{ICON_SETTINGS, ICON_SPARKLES};

pub struct AiChatPanel<'a, S: 'static> {
    state: &'a AiChatPanelState,
    panel: Option<Rc<dyn Fn(&mut S) -> &mut AiChatPanelState>>,
    workflow_content: Option<El>,
    workflow_configured: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiChatPanel<'_, S> {
        on_insert_sql(&mut S, &str);
        on_run_code(&mut S, &str, &str);
        on_new_query(&mut S, &str);
        on_open_ai_help(&mut S);
        on_open_workflow_help(&mut S);
        on_open_settings(&mut S);
    }
}

impl<'a, S: 'static> AiChatPanel<'a, S> {
    pub fn new(state: &'a AiChatPanelState) -> Self {
        Self {
            state,
            panel: None,
            callbacks: Default::default(),
            workflow_content: None,
            workflow_configured: false,
        }
    }

    pub fn panel_mut(mut self, f: impl Fn(&mut S) -> &mut AiChatPanelState + 'static) -> Self {
        self.panel = Some(Rc::new(f));
        self
    }

    crate::ui::setters! {
        pub(crate) workflow_content: Option<El>;
        pub(crate) workflow_configured: bool;
    }

    pub fn build(mut self, dark: bool, layer: &mut Vec<El>) -> El {
        let chat_ready = self.state.is_configured();
        if !chat_ready && !self.workflow_configured {
            return self.unconfigured(dark);
        }
        let mut root = layout::full_column("ai-chat-panel")
            .h_full()
            .min_w(0.0)
            .min_h(0.0);
        root = root.child(self.header(dark, layer));
        if chat_ready
            && self.state.header().tab() == AiChatTab::Chat
            && self.state.header().session_history_open()
        {
            root = root.child(layout::flexible_column("ai-session-history"));
        }
        if self.state.header().tab() == AiChatTab::Workflows {
            root = root.child(Self::workflows(self.workflow_content.take()));
        } else if chat_ready {
            root = root.child(self.message_list(dark, layer));
            root = root.child(self.input_area(dark));
        } else {
            let k = kit(dark);
            root = root.child(
                layout::full_column("ai-chat-transport-unavailable")
                    .grow(1.0)
                    .center()
                    .padding(16.0)
                    .child(typography::caption(k, t("ai.nativeChatUnavailable")).wrap()),
            );
        }
        root
    }

    fn unconfigured(&self, dark: bool) -> El {
        let k = kit(dark);
        let label = t("settings.ai.goToConfigure").to_string();
        let button = button::small(label.clone(), ButtonVariant::Contrast)
            .icon(&ICON_SETTINGS)
            .help(label)
            .build_keyed(k, "ai-not-configured-settings");
        let button = super::chat_actions::wire_button(button, &self.callbacks.on_open_settings);
        layout::full_column("ai-not-configured")
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .center()
            .padding(16.0)
            .gap(8.0)
            .child(
                rune::icon(&ICON_SPARKLES, 20.0)
                    .color(k.c.text_muted)
                    .key("ai-not-configured-icon"),
            )
            .child(
                typography::caption(k, t("common.aiNotConfigured")).key("ai-not-configured-text"),
            )
            .child(button)
    }

    fn workflows(content: Option<El>) -> El {
        layout::flexible_column("ai-chat-workflows")
            .flex_height()
            .px(12.0)
            .py(8.0)
            .scroll(ScrollSpec::default())
            .child(layout::flexible_column("ai-workflows-panel").children(content))
    }

    fn header(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let mut header =
            AiChatHeader::new(self.state.header()).chat_ready(self.state.is_configured());
        if let Some(access) = &self.panel {
            let tab_access = Rc::clone(access);
            header = header.on_select_tab(move |state: &mut S, tab| {
                tab_access(state).header_mut().set_tab(tab);
            });
            let history = Rc::clone(access);
            header = header.on_toggle_session_history(move |state: &mut S| {
                history(state).header_mut().toggle_session_history();
            });
            let clear = Rc::clone(access);
            header = header.on_clear_chat(move |state: &mut S| {
                clear(state).clear_chat();
            });
            let mode_access = Rc::clone(access);
            header = header.on_select_agent_mode(move |state: &mut S, mode| {
                mode_access(state).header_mut().set_agent_mode(mode);
            });
            let toggle_template = Rc::clone(access);
            header = header.on_toggle_template(move |state: &mut S| {
                toggle_template(state).header_mut().toggle_template_open();
            });
            let close_template = Rc::clone(access);
            header = header.on_close_template(move |state: &mut S| {
                close_template(state).header_mut().close_template_select();
            });
            let choose_template = Rc::clone(access);
            header = header.on_choose_template(move |state: &mut S, id: &str, _tx: &mut Tx| {
                choose_template(state).header_mut().choose_template(id);
            });
            let toggle_profile = Rc::clone(access);
            header = header.on_toggle_profile(move |state: &mut S| {
                toggle_profile(state).header_mut().toggle_profile_open();
            });
            let close_profile = Rc::clone(access);
            header = header.on_close_profile(move |state: &mut S| {
                close_profile(state).header_mut().close_profile_select();
            });
            let choose_profile = Rc::clone(access);
            header = header.on_choose_profile(move |state: &mut S, id: &str, _tx: &mut Tx| {
                choose_profile(state).header_mut().choose_profile(id);
            });
            let sharing = Rc::clone(access);
            header = header.on_toggle_sharing(move |state: &mut S| {
                let panel = sharing(state);
                let next = !panel.header().sharing();
                panel.header_mut().set_sharing(next);
            });
        }
        if let Some(action) = &self.callbacks.on_open_ai_help {
            let press = Rc::clone(action);
            header = header.on_open_ai_help(move |state: &mut S| press(state));
        }
        if let Some(action) = &self.callbacks.on_open_workflow_help {
            let press = Rc::clone(action);
            header = header.on_open_workflow_help(move |state: &mut S| press(state));
        }
        header.build(dark, layer)
    }

    fn message_list(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let mut list = AiChatMessageList::new(self.state.list());
        if let Some(dialect) = self.state.sql_dialect() {
            list = list.sql_dialect(dialect.to_string());
        }
        if let Some(action) = &self.callbacks.on_insert_sql {
            let f = Rc::clone(action);
            list = list.on_insert_sql(move |state: &mut S, sql: &str| f(state, sql));
        }
        if let Some(action) = &self.callbacks.on_run_code {
            let f = Rc::clone(action);
            list = list.on_run_code(move |state: &mut S, sql: &str, dialect: &str| {
                f(state, sql, dialect);
            });
        }
        if let Some(action) = &self.callbacks.on_new_query {
            let f = Rc::clone(action);
            list = list.on_new_query(move |state: &mut S, sql: &str| f(state, sql));
        }
        if let Some(access) = &self.panel {
            let reasoning = Rc::clone(access);
            list = list.on_toggle_reasoning(move |state: &mut S, index: usize| {
                reasoning(state)
                    .list_mut()
                    .bubble_state_mut(index)
                    .toggle_reasoning();
            });
            let tool = Rc::clone(access);
            list = list.on_toggle_tool(move |state: &mut S, index: usize| {
                tool(state).list_mut().bubble_state_mut(index).toggle_tool();
            });
            let memory = Rc::clone(access);
            list = list.on_toggle_memory(move |state: &mut S, index: usize| {
                memory(state)
                    .list_mut()
                    .bubble_state_mut(index)
                    .toggle_memory();
            });
            let cite = Rc::clone(access);
            list = list.on_cite_memory(move |state: &mut S, index: usize, reference: &str| {
                cite(state)
                    .list_mut()
                    .bubble_state_mut(index)
                    .open_memory_citation(reference);
            });
            let remember = Rc::clone(access);
            list = list.on_remember(move |state: &mut S, message| {
                remember(state).handle_remember(message);
            });
            let toggle_question = Rc::clone(access);
            list = list.on_toggle_question(
                move |state: &mut S, index: usize, qid: &str, oid: &str, multi: bool| {
                    toggle_question(state)
                        .list_mut()
                        .question_state_mut(index)
                        .toggle(qid, oid, multi);
                },
            );
            let custom_edit = Rc::clone(access);
            list = list.on_custom_edit(move |state: &mut S, index: usize, qid: &str| {
                custom_edit(state)
                    .list_mut()
                    .question_state_mut(index)
                    .custom_edit(qid)
            });
            let submit_questions = Rc::clone(access);
            list = list.on_submit_questions(move |state: &mut S, index: usize| {
                submit_questions(state).send_answers(index);
            });
            let dismiss_candidate = Rc::clone(access);
            list = list.on_dismiss_memory_candidate(move |state: &mut S| {
                dismiss_candidate(state).dismiss_memory_candidate();
            });
            let dismiss_remember = Rc::clone(access);
            list = list.on_dismiss_remember_notice(move |state: &mut S| {
                dismiss_remember(state).dismiss_remember_notice();
            });
            let jump = Rc::clone(access);
            list = list.on_jump_to_bottom(move |state: &mut S, tx: &mut Tx| {
                jump(state).list_mut().jump_to_bottom();
                tx.scroll_to_bottom("ai-chat-message-list-viewport");
            });
            let at_bottom = Rc::clone(access);
            list = list.on_at_bottom(move |state: &mut S, at: bool| {
                at_bottom(state).list_mut().report_viewport(at);
            });
            let access = Rc::clone(access);
            list = list.code_wiring(move |index: usize| {
                let toggle_fullscreen = Rc::clone(&access);
                let set_dialect = Rc::clone(&access);
                let toggle_dialect_open = Rc::clone(&access);
                let close_dialect = Rc::clone(&access);
                let copy_pressed = Rc::clone(&access);
                AiMessageCodeWiring {
                    toggle_fullscreen: Rc::new(move |code_idx: usize, state: &mut S| {
                        if let Some(slot) = toggle_fullscreen(state)
                            .list_mut()
                            .bubble_state_mut(index)
                            .code_blocks_mut()
                            .get_mut(code_idx)
                        {
                            slot.toggle_fullscreen();
                        }
                    }),
                    set_dialect: Rc::new(
                        move |code_idx: usize, state: &mut S, dialect: SqlDialect| {
                            if let Some(slot) = set_dialect(state)
                                .list_mut()
                                .bubble_state_mut(index)
                                .code_blocks_mut()
                                .get_mut(code_idx)
                            {
                                slot.set_dialect(dialect);
                            }
                        },
                    ),
                    toggle_dialect_open: Rc::new(move |code_idx: usize, state: &mut S| {
                        if let Some(slot) = toggle_dialect_open(state)
                            .list_mut()
                            .bubble_state_mut(index)
                            .code_blocks_mut()
                            .get_mut(code_idx)
                        {
                            slot.toggle_dialect_open();
                        }
                    }),
                    close_dialect: Rc::new(move |code_idx: usize, state: &mut S| {
                        if let Some(slot) = close_dialect(state)
                            .list_mut()
                            .bubble_state_mut(index)
                            .code_blocks_mut()
                            .get_mut(code_idx)
                        {
                            slot.close_dialect();
                        }
                    }),
                    copy_pressed: Rc::new(
                        move |code_idx: usize, state: &mut S| match copy_pressed(state)
                            .list_mut()
                            .bubble_state_mut(index)
                            .code_blocks_mut()
                            .get_mut(code_idx)
                        {
                            Some(slot) => slot.copy_pressed(),
                            None => 0,
                        },
                    ),
                }
            });
        }
        list.build(dark, layer)
    }

    fn input_area(&self, dark: bool) -> El {
        let mut area = AiChatInputArea::new(self.state.area());
        if let Some(access) = &self.panel {
            let edit = Rc::clone(access);
            area = area.on_input_edit(move |state: &mut S| edit(state).area_mut().input_edit());
            let submit = Rc::clone(access);
            area = area.on_submit(move |state: &mut S| {
                submit(state).send();
            });
            let stop = Rc::clone(access);
            area = area.on_stop(move |state: &mut S| {
                stop(state).stop();
            });
            let remove = Rc::clone(access);
            area = area.on_remove_snapshot_field(move |state: &mut S, field: &str| {
                remove(state).area_mut().remove_snapshot_field(field);
            });
            let resolve = Rc::clone(access);
            area = area.on_resolve_conflict(move |state: &mut S, strategy| {
                resolve(state).resolve_conflict(strategy);
            });
            let dismiss = Rc::clone(access);
            area = area.on_dismiss_conflict(move |state: &mut S| {
                dismiss(state).dismiss_conflict();
            });
        }
        area.build(dark)
    }
}
