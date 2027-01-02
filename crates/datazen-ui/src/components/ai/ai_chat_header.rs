

use super::chat_actions::{activate, wire_button};
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::Color;
use rune_kit::{IconButton, IconButtonVariant};

use crate::icons::{
    ICON_BOOK_OPEN, ICON_HISTORY, ICON_MESSAGE_SQUARE, ICON_SHIELD, ICON_TRASH, ICON_WAND_SPARKLES,
};
use crate::ui::palette::{
    ai_shield_cloud_strict, ai_shield_enterprise_balanced, ai_shield_local_trust,
};
use crate::ui::select::Select;
use crate::ui::toggle::Switch;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiChatTab {
    #[default]
    Chat,
    Workflows,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiAgentMode {
    #[default]
    Ask,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSafetyGate {
    pub data_egress_level: String,
    pub db_tool_policy: String,
    pub mcp_tool_policy: String,
    pub require_sql_confirm: bool,
}

impl AiSafetyGate {
    pub fn new(
        data_egress_level: impl Into<String>,
        db_tool_policy: impl Into<String>,
        mcp_tool_policy: impl Into<String>,
        require_sql_confirm: bool,
    ) -> Self {
        Self {
            data_egress_level: data_egress_level.into(),
            db_tool_policy: db_tool_policy.into(),
            mcp_tool_policy: mcp_tool_policy.into(),
            require_sql_confirm,
        }
    }

    pub fn cloud_strict() -> Self {
        Self::new("strict", "read_only", "disabled", true)
    }

    pub fn enterprise_balanced() -> Self {
        Self::new("sample_masked", "require_confirm", "require_confirm", true)
    }

    pub fn local_trust() -> Self {
        Self::new("unrestricted", "unrestricted", "unrestricted", false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiSafetyPreset {
    CloudStrict,
    EnterpriseBalanced,
    LocalTrust,
    Custom,
}

pub fn detect_safety_preset(gate: &AiSafetyGate) -> AiSafetyPreset {
    if gate.data_egress_level == "strict"
        && gate.db_tool_policy == "read_only"
        && gate.mcp_tool_policy == "disabled"
        && gate.require_sql_confirm
    {
        AiSafetyPreset::CloudStrict
    } else if gate.data_egress_level == "sample_masked"
        && gate.db_tool_policy == "require_confirm"
        && gate.mcp_tool_policy == "require_confirm"
        && gate.require_sql_confirm
    {
        AiSafetyPreset::EnterpriseBalanced
    } else if gate.data_egress_level == "unrestricted"
        && gate.db_tool_policy == "unrestricted"
        && gate.mcp_tool_policy == "unrestricted"
        && !gate.require_sql_confirm
    {
        AiSafetyPreset::LocalTrust
    } else {
        AiSafetyPreset::Custom
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiPromptTemplate {
    pub id: String,
    pub name: String,
}

impl AiPromptTemplate {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }

    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.id.clone()
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiProfile {
    pub id: String,
    pub name: String,
    pub model: String,
    pub is_default: bool,
    pub safety_gate: AiSafetyGate,
}

impl AiProfile {
    pub fn new(id: impl Into<String>, name: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            model: model.into(),
            is_default: false,
            safety_gate: AiSafetyGate::cloud_strict(),
        }
    }

    crate::ui::setters! {
        pub is_default: bool;
        pub safety_gate: AiSafetyGate;
    }

    pub fn display_name(&self) -> String {
        if self.name.is_empty() {
            self.model.clone()
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AiChatHeaderState {
    tab: AiChatTab,
    session_history_open: bool,
    agent_mode: AiAgentMode,
    template_id: String,
    templates: Vec<AiPromptTemplate>,
    template_open: bool,
    profiles: Vec<AiProfile>,
    active_profile_id: String,
    profile_open: bool,
    sharing: bool,
    can_share: bool,
    share_error: Option<String>,
    session_migration_error: Option<String>,
    session_migration_success: u32,
    has_messages: bool,
}

impl AiChatHeaderState {
    crate::state_macros::getters! {
        pub tab: AiChatTab;
        pub session_history_open: bool;
        pub agent_mode: AiAgentMode;
        pub template_id: &str => borrow;
        pub templates: &[AiPromptTemplate] => borrow;
        pub template_open: bool;
        pub profiles: &[AiProfile] => borrow;
        pub active_profile_id: &str => borrow;
        pub profile_open: bool;
        pub sharing: bool;
        pub can_share: bool;
        pub share_error: Option<&str> => as_deref;
        pub session_migration_error: Option<&str> => as_deref;
        pub session_migration_success: u32;
        pub has_messages: bool;
    }

    pub fn set_tab(&mut self, tab: AiChatTab) {
        self.tab = tab;
    }

    pub fn toggle_session_history(&mut self) {
        self.session_history_open = !self.session_history_open;
    }

    pub fn set_session_history_open(&mut self, open: bool) {
        self.session_history_open = open;
    }

    pub fn set_agent_mode(&mut self, mode: AiAgentMode) {
        self.agent_mode = mode;
    }

    pub fn choose_template(&mut self, template_id: &str) {
        self.template_id = template_id.to_string();
        self.template_open = false;
    }

    pub fn toggle_template_open(&mut self) {
        self.template_open = !self.template_open;
    }

    pub fn close_template_select(&mut self) {
        self.template_open = false;
    }

    pub fn choose_profile(&mut self, profile_id: &str) {
        self.active_profile_id = profile_id.to_string();
        self.profile_open = false;
    }

    pub fn toggle_profile_open(&mut self) {
        self.profile_open = !self.profile_open;
    }

    pub fn close_profile_select(&mut self) {
        self.profile_open = false;
    }

    pub fn set_sharing(&mut self, sharing: bool) {
        if self.can_share {
            self.sharing = sharing;
        }
    }

    pub fn active_profile(&self) -> Option<&AiProfile> {
        self.profiles
            .iter()
            .find(|profile| profile.id == self.active_profile_id)
            .or_else(|| self.profiles.iter().find(|profile| profile.is_default))
            .or_else(|| self.profiles.first())
    }

    pub fn profile_display_label(&self) -> String {
        let name = self
            .active_profile()
            .map(|profile| profile.display_name())
            .unwrap_or_default();
        let name = if name.is_empty() {
            "AI Model".to_string()
        } else {
            name
        };
        format!("{name}:")
    }

    pub fn shield_preset(&self) -> AiSafetyPreset {
        self.active_profile()
            .map(|profile| detect_safety_preset(&profile.safety_gate))
            .unwrap_or(AiSafetyPreset::CloudStrict)
    }

    pub fn show_profile_row(&self) -> bool {
        self.tab == AiChatTab::Chat && !self.profiles.is_empty()
    }


    pub fn set_templates(&mut self, templates: Vec<AiPromptTemplate>) {
        self.templates = templates;
    }

    pub fn set_profiles(&mut self, profiles: Vec<AiProfile>) {
        self.profiles = profiles;
    }

    pub fn set_active_profile_id(&mut self, profile_id: impl Into<String>) {
        self.active_profile_id = profile_id.into();
    }

    pub fn set_can_share(&mut self, can_share: bool) {
        self.can_share = can_share;
    }

    pub fn set_share_error(&mut self, error: Option<String>) {
        self.share_error = error;
    }

    pub fn set_session_migration_error(&mut self, error: Option<String>) {
        self.session_migration_error = error;
    }

    pub fn set_session_migration_success(&mut self, count: u32) {
        self.session_migration_success = count;
    }

    pub fn set_has_messages(&mut self, has_messages: bool) {
        self.has_messages = has_messages;
    }
}

pub struct AiChatHeader<'a, S: 'static> {
    state: &'a AiChatHeaderState,
    chat_ready: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiChatHeader<'_, S> {
        on_select_tab(&mut S, AiChatTab);
        on_toggle_session_history(&mut S);
        on_open_ai_help(&mut S);
        on_open_workflow_help(&mut S);
        on_clear_chat(&mut S);
        on_select_agent_mode(&mut S, AiAgentMode);
        on_toggle_template(&mut S);
        on_close_template(&mut S);
        on_choose_template(&mut S, &str, &mut Tx);
        on_toggle_profile(&mut S);
        on_close_profile(&mut S);
        on_choose_profile(&mut S, &str, &mut Tx);
        on_toggle_sharing(&mut S);
    }
}

impl<'a, S: 'static> AiChatHeader<'a, S> {
    pub fn new(state: &'a AiChatHeaderState) -> Self {
        Self {
            state,
            callbacks: Default::default(),
            chat_ready: true,
        }
    }

    crate::ui::setters! {
        pub(crate) chat_ready: bool;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let edge = k.alpha(k.c.border_base, 0.6);
        let mut header = crate::ui::layout::flexible_column("ai-chat-header");
        header = header.child(self.header_row(dark));
        header = header.child(divider("ai-chat-header-divider", edge));
        if state.tab == AiChatTab::Chat && self.chat_ready {
            if let Some((banner, tint)) = self.migration_banner(dark) {
                header = header.child(banner);
                header = header.child(divider("ai-session-migration-divider", tint));
            }
            header = header.child(self.agent_mode_row(dark, layer));
            header = header.child(divider("ai-agent-mode-divider", edge));
            if state.show_profile_row() {
                header = header.child(self.profile_row(dark, layer));
                header = header.child(divider("ai-profile-divider", edge));
            }
            header = header.child(self.share_editor_row(dark));
            header = header.child(divider("ai-share-editor-divider", edge));
        }
        header
    }

    fn header_row(&self, dark: bool) -> El {
        let state = self.state;
        let mut tabs = row().key("ai-chat-tabs").center_y().gap(4.0);
        tabs = tabs.child(self.tab_button(
            dark,
            AiChatTab::Chat,
            t("common.aiAssistant"),
            &ICON_MESSAGE_SQUARE,
            "ai-tab-chat",
        ));
        tabs = tabs.child(self.tab_button(
            dark,
            AiChatTab::Workflows,
            t("ai.workflows.tab"),
            &ICON_WAND_SPARKLES,
            "ai-tab-workflows",
        ));
        let mut actions = row().key("ai-chat-header-actions").center_y().gap(2.0);
        if state.tab == AiChatTab::Chat && self.chat_ready {
            actions = actions.child(self.history_button(dark));
            actions = actions.child(self.help_button(
                dark,
                t("docs.openAiHelp"),
                "ai-open-ai-help",
                &self.callbacks.on_open_ai_help,
            ));
            actions = actions.child(self.clear_button(dark));
        } else if state.tab == AiChatTab::Workflows {
            actions = actions.child(self.help_button(
                dark,
                t("docs.openWorkflowHelp"),
                "ai-open-workflow-help",
                &self.callbacks.on_open_workflow_help,
            ));
        }
        crate::ui::layout::flexible_row("ai-chat-header-row")
            .center_y()
            .justify_between()
            .px(12.0)
            .py(6.0)
            .child(tabs)
            .child(actions)
    }

    fn tab_button(
        &self,
        dark: bool,
        tab: AiChatTab,
        label: &str,
        icon: &'static rune::Icon,
        key: &str,
    ) -> El {
        let k = kit(dark);
        let active = self.state.tab == tab;
        let accent = k.c.text_accent;
        let muted = k.c.text_muted;
        let label_text = label.to_string();
        let button = button::small(label.to_string(), ButtonVariant::Ghost)
            .icon(icon)
            .label_with(move |font, _ink| {
                text(label_text)
                    .font(font)
                    .color(if active { accent } else { muted })
            })
            .build_keyed(k, key.to_string())
            .focus_selected(active)
            .fill(if active {
                k.alpha(accent, 0.10)
            } else {
                Color::TRANSPARENT
            });
        wire_button_value(button, &self.callbacks.on_select_tab, tab)
    }

    fn history_button(&self, dark: bool) -> El {
        let k = kit(dark);
        let label = t("chat.sessions.open").to_string();
        let button = IconButton::new(&ICON_HISTORY)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(label.clone())
            .help(label)
            .expanded(self.state.session_history_open)
            .build_keyed(k, "ai-session-history-toggle");
        wire_button(button, &self.callbacks.on_toggle_session_history)
    }

    fn help_button(
        &self,
        dark: bool,
        label: &str,
        key: &str,
        action: &Option<Rc<dyn Fn(&mut S)>>,
    ) -> El {
        let k = kit(dark);
        let label = label.to_string();
        let button = IconButton::new(&ICON_BOOK_OPEN)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(label.clone())
            .help(label)
            .build_keyed(k, key.to_string());
        wire_button(button, action)
    }

    fn clear_button(&self, dark: bool) -> El {
        let k = kit(dark);
        let enabled = self.state.has_messages;
        let label = t("chat.clear").to_string();
        let button = IconButton::new(&ICON_TRASH)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(label.clone())
            .help(label)
            .disabled(!enabled)
            .build_keyed(k, "ai-clear-chat");
        if enabled {
            wire_button(button, &self.callbacks.on_clear_chat)
        } else {
            button
        }
    }

    fn migration_banner(&self, dark: bool) -> Option<(El, Color)> {
        let k = kit(dark);
        let state = self.state;
        if let Some(error) = state.session_migration_error() {
            let banner = crate::ui::layout::flexible_row("ai-session-migration-banner")
                .center_y()
                .px(12.0)
                .py(4.0)
                .fill(k.alpha(k.c.danger.fg, 0.05))
                .child(
                    typography::error_caption(k, error.to_string())
                        .key("ai-session-migration-banner-text")
                        .wrap(),
                );
            Some((banner, k.alpha(k.c.danger.fg, 0.30)))
        } else if state.session_migration_success > 0 {
            let message = t("chat.sessions.migrationSuccess").replacen(
                "{count}",
                &state.session_migration_success.to_string(),
                1,
            );
            let banner = crate::ui::layout::flexible_row("ai-session-migration-success-banner")
                .center_y()
                .px(12.0)
                .py(4.0)
                .fill(k.alpha(k.c.success.fg, 0.05))
                .child(
                    k.success_text(message, k.ty.text_xsmall)
                        .key("ai-session-migration-success-banner-text")
                        .wrap(),
                );
            Some((banner, k.alpha(k.c.success.fg, 0.30)))
        } else {
            None
        }
    }

    fn agent_mode_row(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut group = row()
            .key("ai-agent-mode-group")
            .center_y()
            .outlined(k, k.radius.sm);
        group = group.child(self.mode_button(dark, AiAgentMode::Ask));
        group = group.child(self.mode_button(dark, AiAgentMode::Agent));
        let hint_key = if state.agent_mode == AiAgentMode::Ask {
            "chat.mode.askHint"
        } else {
            "chat.mode.agentHint"
        };
        let mut row_el = crate::ui::layout::flexible_row("ai-agent-mode-row")
            .center_y()
            .gap(8.0)
            .px(12.0)
            .py(4.0)
            .child(group)
            .child(
                typography::caption(k, t(hint_key))
                    .key("ai-agent-mode-hint")
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            );
        if !state.templates.is_empty() {
            row_el = row_el.child(el_spacer());
            row_el = row_el.child(self.template_select(dark, layer));
        }
        row_el
    }

    fn mode_button(&self, dark: bool, mode: AiAgentMode) -> El {
        let k = kit(dark);
        let active = self.state.agent_mode == mode;
        let (label_key, hint_key) = match mode {
            AiAgentMode::Ask => ("chat.mode.ask", "chat.mode.askHint"),
            AiAgentMode::Agent => ("chat.mode.agent", "chat.mode.agentHint"),
        };
        let label = t(label_key).to_string();
        let label_text = label.clone();
        let hint = t(hint_key).to_string();
        let accent = k.c.text_accent;
        let muted = k.c.text_muted;
        let key = match mode {
            AiAgentMode::Ask => "ai-agent-mode-ask",
            AiAgentMode::Agent => "ai-agent-mode-agent",
        };
        let button = button::small(label, ButtonVariant::Ghost)
            .help(hint)
            .label_with(move |font, _ink| {
                text(label_text)
                    .font(font)
                    .color(if active { accent } else { muted })
            })
            .build_keyed(k, key.to_string())
            .focus_selected(active)
            .fill(if active {
                k.alpha(accent, 0.15)
            } else {
                Color::TRANSPARENT
            });
        wire_button_value(button, &self.callbacks.on_select_agent_mode, mode)
    }

    fn template_select(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut select = Select::with_default_choice(
            "ai-template-select-field",
            ("", t("chat.template.auto")),
            state
                .templates
                .iter()
                .map(|template| (&template.id, template.label())),
            Some(&state.template_id),
        )
        .label(t("chat.template.label"))
        .width(144.0)
        .open(state.template_open);
        if let Some(toggle) = &self.callbacks.on_toggle_template {
            let toggle = Rc::clone(toggle);
            select = select.on_toggle(move |state: &mut S| toggle(state));
        }
        if let Some(close) = &self.callbacks.on_close_template {
            let close = Rc::clone(close);
            select = select.on_close(move |state: &mut S| close(state));
        }
        if let Some(choose) = &self.callbacks.on_choose_template {
            let choose = Rc::clone(choose);
            select = select
                .on_choose(move |state: &mut S, value: &str, tx: &mut Tx| choose(state, value, tx));
        }
        let field = select.build(k, layer);
        row()
            .key("ai-template-select")
            .w(144.0)
            .min_w(0.0)
            .child(field)
    }

    fn profile_row(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let shield = match state.shield_preset() {
            AiSafetyPreset::LocalTrust => ai_shield_local_trust(dark),
            AiSafetyPreset::EnterpriseBalanced => ai_shield_enterprise_balanced(dark),
            AiSafetyPreset::CloudStrict | AiSafetyPreset::Custom => ai_shield_cloud_strict(dark),
        };
        let left = crate::ui::layout::control_group("ai-profile-label-group", 6.0)
            .child(
                rune::icon(&ICON_SHIELD, 14.0)
                    .color(shield)
                    .key("ai-profile-shield"),
            )
            .child(
                typography::strong_caption(k, state.profile_display_label())
                    .key("ai-profile-label"),
            );
        crate::ui::layout::flexible_row("ai-profile-row")
            .center_y()
            .justify_between()
            .px(12.0)
            .py(4.0)
            .fill(k.alpha(k.c.layer_01, 0.40))
            .child(left)
            .child(self.profile_select(dark, layer))
    }

    fn profile_select(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut select = Select::from_pairs(
            "ai-profile-select-field",
            state.profiles.iter().map(|p| (&p.id, p.display_name())),
        )
        .current(
            state
                .active_profile()
                .map(|profile| profile.display_name())
                .as_deref(),
        )
        .width(176.0)
        .open(state.profile_open);
        if let Some(toggle) = &self.callbacks.on_toggle_profile {
            let toggle = Rc::clone(toggle);
            select = select.on_toggle(move |state: &mut S| toggle(state));
        }
        if let Some(close) = &self.callbacks.on_close_profile {
            let close = Rc::clone(close);
            select = select.on_close(move |state: &mut S| close(state));
        }
        if let Some(choose) = &self.callbacks.on_choose_profile {
            let choose = Rc::clone(choose);
            select = select
                .on_choose(move |state: &mut S, value: &str, tx: &mut Tx| choose(state, value, tx));
        }
        let field = select.build(k, layer);
        row()
            .key("ai-profile-select")
            .w(176.0)
            .min_w(0.0)
            .child(field)
    }

    fn share_editor_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut switch = Switch::new("ai-share-editor-toggle", state.sharing)
            .label(t("chat.shareEditor.label"))
            .disabled(!state.can_share);
        if let Some(on_toggle) = &self.callbacks.on_toggle_sharing {
            let toggle = Rc::clone(on_toggle);
            switch = switch.on_toggle(move |state: &mut S| toggle(state));
        }
        let mut row_el = crate::ui::layout::flexible_row("ai-share-editor-row")
            .center_y()
            .flex_wrap()
            .gap(8.0)
            .px(12.0)
            .py(4.0)
            .child(switch.build(k));
        row_el.push_if(!state.can_share, || {
            text(t("chat.shareEditor.unavailable"))
                .key("ai-share-editor-unavailable")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted.alpha(0.7))
        });
        if let Some(error) = state.share_error() {
            let message = t("chat.shareEditor.error").replacen("{error}", error, 1);
            row_el = row_el.child(
                typography::error_caption(k, message)
                    .key("ai-share-editor-error")
                    .role("alert"),
            );
        }
        row_el
    }
}

fn divider(key: &str, fill: Color) -> El {
    crate::ui::layout::full_row(key.to_string())
        .h(1.0)
        .fill(fill)
}

fn el_spacer() -> El {
    rune::el().key("ai-agent-mode-spacer").flex_width()
}

fn wire_button_value<S: 'static, A: Clone + 'static>(
    el: El,
    action: &Option<Rc<dyn Fn(&mut S, A)>>,
    arg: A,
) -> El {
    let Some(action) = action else {
        return el;
    };
    let action = Rc::clone(action);
    activate(el, move |s, _| action(s, arg.clone()))
}
