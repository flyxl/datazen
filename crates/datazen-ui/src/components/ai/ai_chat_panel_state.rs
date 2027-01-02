

use super::ai_chat_header::{AiChatHeaderState, AiChatTab};
use super::ai_chat_input_area_state::{AiChatInputAreaState, AiPendingDraft, ConflictResolution};
use super::ai_chat_message_list_state::AiChatMessageListState;
use super::ai_chat_panel::{has_snapshot_content, AiChatContextSnapshot};
use super::ai_chat_panel_types::{
    AiMemoryCreateRequest, AiMemoryMode, AiMemoryScope, AiSentMessage,
};
use super::chat_bubble::{AiChatMessage, AiChatRole};
use crate::i18n::t;

#[derive(Clone, Debug)]
pub struct AiChatPanelState {
    db_session_id: String,
    database: Option<String>,
    database_type: Option<String>,
    sql_dialect: Option<String>,
    connection_id: Option<String>,
    editor_session_id: Option<String>,
    memory_mode: Option<AiMemoryMode>,
    memory_scope: AiMemoryScope,
    memory_enabled: bool,
    kv_key_name: Option<String>,
    kv_block: Option<String>,
    is_configured: bool,
    session_key: Option<String>,
    request_id: Option<String>,
    previous_auto_context: Option<AiChatContextSnapshot>,
    last_processed_draft: Option<String>,
    focus_input_requested: bool,
    header: AiChatHeaderState,
    list: AiChatMessageListState,
    area: AiChatInputAreaState,
    sent_messages: Vec<AiSentMessage>,
    consumed_draft_ids: Vec<String>,
    cancelled_request_ids: Vec<String>,
    memory_create_requests: Vec<AiMemoryCreateRequest>,
    clear_chat_presses: u32,
}

impl AiChatPanelState {
    pub fn new(db_session_id: impl Into<String>) -> Self {
        let mut state = Self {
            db_session_id: db_session_id.into(),
            database: None,
            database_type: None,
            sql_dialect: None,
            connection_id: None,
            editor_session_id: None,
            memory_mode: None,
            memory_scope: AiMemoryScope::default(),
            memory_enabled: true,
            kv_key_name: None,
            kv_block: None,
            is_configured: false,
            session_key: None,
            request_id: None,
            previous_auto_context: None,
            last_processed_draft: None,
            focus_input_requested: false,
            header: AiChatHeaderState::default(),
            list: AiChatMessageListState::default(),
            area: AiChatInputAreaState::default(),
            sent_messages: Vec::new(),
            consumed_draft_ids: Vec::new(),
            cancelled_request_ids: Vec::new(),
            memory_create_requests: Vec::new(),
            clear_chat_presses: 0,
        };
        state.list.set_has_session(false);
        state
    }

    crate::state_macros::getters! {
        pub db_session_id: &str => borrow;
        pub database: Option<&str> => as_deref;
        pub database_type: Option<&str> => as_deref;
        pub sql_dialect: Option<&str> => as_deref;
        pub connection_id: Option<&str> => as_deref;
        pub editor_session_id: Option<&str> => as_deref;
        pub memory_scope: AiMemoryScope;
        pub memory_enabled: bool;
        pub kv_key_name: Option<&str> => as_deref;
        pub is_configured: bool;
        pub session_key: Option<&str> => as_deref;
        pub request_id: Option<&str> => as_deref;
        pub header: &AiChatHeaderState => borrow;
        pub list: &AiChatMessageListState => borrow;
        pub area: &AiChatInputAreaState => borrow;
    }

    pub fn header_mut(&mut self) -> &mut AiChatHeaderState {
        &mut self.header
    }

    pub fn list_mut(&mut self) -> &mut AiChatMessageListState {
        &mut self.list
    }

    pub fn area_mut(&mut self) -> &mut AiChatInputAreaState {
        &mut self.area
    }

    pub(crate) fn take_sent_messages(&mut self) -> Vec<AiSentMessage> {
        std::mem::take(&mut self.sent_messages)
    }

    pub(crate) fn take_cancelled_request_ids(&mut self) -> Vec<String> {
        std::mem::take(&mut self.cancelled_request_ids)
    }

    crate::state_macros::getters! {
        pub sent_messages: &[AiSentMessage] => borrow;
        pub consumed_draft_ids: &[String] => borrow;
        pub cancelled_request_ids: &[String] => borrow;
        pub memory_create_requests: &[AiMemoryCreateRequest] => borrow;
    }

    pub fn take_memory_create_requests(&mut self) -> Vec<AiMemoryCreateRequest> {
        std::mem::take(&mut self.memory_create_requests)
    }

    pub fn clear_chat_presses(&self) -> u32 {
        self.clear_chat_presses
    }

    pub fn effective_memory_mode(&self) -> AiMemoryMode {
        match self.memory_mode {
            Some(mode) => mode,
            None => {
                if self.memory_enabled {
                    AiMemoryMode::Auto
                } else {
                    AiMemoryMode::Off
                }
            }
        }
    }


    pub fn set_database(&mut self, database: Option<String>) {
        self.database = database;
    }

    pub fn set_connection_id(&mut self, connection_id: Option<String>) {
        if self.connection_id != connection_id {
            self.connection_id = connection_id;
            self.header.choose_template("");
        } else {
            self.connection_id = connection_id;
        }
    }

    pub fn set_database_type(&mut self, database_type: Option<String>) {
        if self.database_type != database_type {
            self.database_type = database_type;
            self.header.choose_template("");
        } else {
            self.database_type = database_type;
        }
    }

    pub fn set_sql_dialect(&mut self, sql_dialect: Option<String>) {
        let seed = sql_dialect.as_deref().unwrap_or("postgresql").to_string();
        self.list_mut().set_sql_dialect(seed);
        self.sql_dialect = sql_dialect;
    }

    pub fn set_editor_session_id(&mut self, editor_session_id: Option<String>) {
        self.editor_session_id = editor_session_id;
    }

    pub fn set_memory_mode(&mut self, memory_mode: Option<AiMemoryMode>) {
        self.memory_mode = memory_mode;
    }

    pub fn set_memory_scope(&mut self, memory_scope: AiMemoryScope) {
        self.memory_scope = memory_scope;
    }

    pub fn set_memory_enabled(&mut self, memory_enabled: bool) {
        self.memory_enabled = memory_enabled;
    }

    pub fn set_kv_context(&mut self, key_name: Option<String>, block: Option<String>) {
        self.kv_key_name = key_name.clone();
        self.kv_block = block;
        self.area.set_kv_key_name(key_name);
    }

    pub fn set_is_configured(&mut self, is_configured: bool) {
        self.is_configured = is_configured;
    }

    pub fn set_request_id(&mut self, request_id: Option<String>) {
        self.request_id = request_id;
    }

    pub fn set_session_history_open(&mut self, open: bool) {
        self.header.set_session_history_open(open);
    }


    pub fn desired_session_key(&self) -> String {
        let owner = first_non_empty([
            self.connection_id.as_deref(),
            Some(self.db_session_id.as_str()),
        ])
        .unwrap_or("default");
        let database = self.database.as_deref().unwrap_or("");
        format!("{owner}::{database}")
    }

    pub fn ensure_session(&mut self) -> bool {
        let desired = self.desired_session_key();
        if self.session_key.as_deref() == Some(desired.as_str()) {
            return false;
        }
        self.session_key = Some(desired);
        self.list.set_has_session(true);
        self.list.set_messages(Vec::new());
        self.list.set_streaming(false);
        self.list.set_stream_content(String::new());
        self.list.set_stream_reasoning(String::new());
        self.list.set_stream_mcp_tool_name(None);
        self.list.set_stream_memory_used(Vec::new());
        self.list.set_session_memory_used(Vec::new());
        self.list.set_memory_candidate_count(None);
        self.set_session_migration_error(None);
        self.set_session_migration_success(0);
        self.area.set_streaming(false);
        self.area.set_loaded_skills(Vec::new());
        self.area.set_egress(
            None,
            self.area.egress_database().map(str::to_string),
            self.area.egress_relaxed(),
            self.area.egress_has_context_files(),
        );
        self.header.set_has_messages(false);
        self.request_id = None;
        true
    }


    pub fn sync_auto_context(&mut self, next: Option<&AiChatContextSnapshot>) -> bool {
        let previous = self.previous_auto_context.as_ref();
        if previous == next {
            return false;
        }
        let mut current = self.area.snapshot().cloned().unwrap_or_default();
        let sync_text = |field: &mut Option<String>, before: Option<&str>, after: Option<&str>| {
            if before != after {
                *field = after.filter(|value| !value.is_empty()).map(str::to_owned);
            }
        };
        sync_text(
            &mut current.editor_sql,
            previous.and_then(|s| s.editor_sql.as_deref()),
            next.and_then(|s| s.editor_sql.as_deref()),
        );
        sync_text(
            &mut current.selection,
            previous.and_then(|s| s.selection.as_deref()),
            next.and_then(|s| s.selection.as_deref()),
        );
        sync_text(
            &mut current.last_error,
            previous.and_then(|s| s.last_error.as_deref()),
            next.and_then(|s| s.last_error.as_deref()),
        );
        if previous.and_then(|s| s.result_preview.as_ref())
            != next.and_then(|s| s.result_preview.as_ref())
        {
            current.result_preview = next.and_then(|s| s.result_preview.clone());
        }
        let snapshot = has_snapshot_content(Some(&current)).then_some(current);
        let changed = self.area.snapshot() != snapshot.as_ref();
        self.previous_auto_context = next.cloned();
        if changed {
            self.area.set_snapshot(snapshot);
        }
        changed
    }


    pub fn handle_draft_request(&mut self, draft: Option<&AiPendingDraft>) {
        let Some(draft) = draft else {
            return;
        };
        if !self.is_configured {
            return;
        }
        if self.last_processed_draft.as_deref() == Some(draft.request_id.as_str()) {
            return;
        }
        if !self.area.input_text().trim().is_empty() {
            self.area.set_pending_conflict(Some(draft.clone()));
            return;
        }
        self.last_processed_draft = Some(draft.request_id.clone());
        self.area.set_input(draft.content.clone());
        self.header.set_tab(AiChatTab::Chat);
        self.focus_input_requested = true;
        if !self.list.is_streaming() {
            self.consumed_draft_ids.push(draft.request_id.clone());
        }
    }

    pub fn take_focus_input_request(&mut self) -> bool {
        std::mem::take(&mut self.focus_input_requested)
    }

    pub fn resolve_conflict(&mut self, strategy: ConflictResolution) -> Option<String> {
        let request_id = self.area.resolve_conflict(strategy)?;
        self.header.set_tab(AiChatTab::Chat);
        self.focus_input_requested = true;
        self.consumed_draft_ids.push(request_id.clone());
        Some(request_id)
    }

    pub fn dismiss_conflict(&mut self) {
        self.area.dismiss_conflict();
    }


    pub fn send(&mut self) -> Option<AiSentMessage> {
        let raw = self.area.submit()?;
        let composed = match (
            self.kv_key_name
                .as_deref()
                .filter(|name| !name.trim().is_empty()),
            self.kv_block.as_deref(),
        ) {
            (Some(_), Some(block)) => format!("{raw}\n\n{block}"),
            _ => raw.clone(),
        };
        let template_id = {
            let id = self.header.template_id();
            if id.is_empty() {
                None
            } else {
                Some(id.to_string())
            }
        };
        let record = AiSentMessage {
            content: composed,
            raw_content: raw.clone(),
            agent_mode: self.header.agent_mode(),
            template_id,
            memory_mode: self.effective_memory_mode(),
            memory_scope: self.memory_scope,
            auto_context: self
                .area
                .snapshot()
                .filter(|snapshot| has_snapshot_content(Some(*snapshot)))
                .cloned(),
            context_items: self.area.context_items_count(),
            target_claim: None,
        };
        self.sent_messages.push(record.clone());
        self.append_user_message(raw);
        self.area.set_snapshot(None);
        self.area.set_context_items_count(0);
        self.header.set_has_messages(true);
        Some(record)
    }

    pub fn send_answers(&mut self, index: usize) -> Option<AiSentMessage> {
        let questions = self.list.messages().get(index)?.questions.clone();
        let payload = self
            .list_mut()
            .question_state_mut(index)
            .submit(&questions)?;
        let record = AiSentMessage {
            content: payload.clone(),
            raw_content: payload.clone(),
            agent_mode: self.header.agent_mode(),
            template_id: None,
            memory_mode: self.effective_memory_mode(),
            memory_scope: self.memory_scope,
            auto_context: None,
            context_items: 0,
            target_claim: None,
        };
        self.sent_messages.push(record.clone());
        self.append_user_message(payload);
        Some(record)
    }

    pub fn stop(&mut self) {
        self.cancel_in_flight();
    }

    pub fn cancel_in_flight(&mut self) {
        if let Some(request_id) = self.request_id.clone() {
            self.cancelled_request_ids.push(request_id);
        }
    }

    pub fn clear_chat(&mut self) {
        self.clear_chat_presses += 1;
        self.cancel_in_flight();
        self.list.set_messages(Vec::new());
        self.list.set_streaming(false);
        self.list.set_stream_content(String::new());
        self.list.set_stream_reasoning(String::new());
        self.list.set_stream_mcp_tool_name(None);
        self.list.set_stream_memory_used(Vec::new());
        self.list.set_session_memory_used(Vec::new());
        self.list.set_memory_candidate_count(None);
        self.area.set_streaming(false);
        self.area.set_loaded_skills(Vec::new());
        self.area.set_egress(
            None,
            self.area.egress_database().map(str::to_string),
            self.area.egress_relaxed(),
            self.area.egress_has_context_files(),
        );
        self.header.set_has_messages(false);
        self.request_id = None;
    }

    pub fn handle_remember(&mut self, message: &AiChatMessage) -> bool {
        let content = message.content.trim();
        if content.is_empty() {
            return false;
        }
        if !self.memory_enabled {
            self.list
                .set_remember_notice(Some(t("chat.memoryDisabled").to_string()));
            return false;
        }
        let first_line = content
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or(content);
        let subject: String = first_line.trim().chars().take(80).collect();
        let has_connection = self
            .connection_id
            .as_deref()
            .is_some_and(|id| !id.is_empty());
        self.memory_create_requests.push(AiMemoryCreateRequest {
            scope_type: if has_connection { "connection" } else { "user" },
            connection_id: if has_connection {
                self.connection_id.clone()
            } else {
                None
            },
            kind: "preference",
            subject,
            content: content.to_string(),
            source: "explicit",
            source_ref: self.session_key.clone(),
            status: "candidate",
            sensitivity: "normal",
            confidence: 0.6,
        });
        self.list
            .set_remember_notice(Some(t("chat.remembered").to_string()));
        true
    }

    pub fn report_remember_failed(&mut self) {
        self.list
            .set_remember_notice(Some(t("chat.rememberFailed").to_string()));
    }

    fn append_user_message(&mut self, content: String) {
        let mut messages = self.list.messages().to_vec();
        messages.push(AiChatMessage::new(AiChatRole::User, content));
        self.set_messages(messages);
    }
}

fn first_non_empty<'a>(candidates: impl IntoIterator<Item = Option<&'a str>>) -> Option<&'a str> {
    candidates
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())
}
