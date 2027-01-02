

use rune::TextEdit;

use super::ai_chat_panel::{has_snapshot_content, AiChatContextSnapshot};
use crate::i18n::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiLoadedSkill {
    pub id: Option<String>,
    pub name: String,
}

impl AiLoadedSkill {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: None,
            name: name.into(),
        }
    }

    crate::ui::setters! {
        pub id: impl Into<String> => Into::into => Some;
    }

    pub fn key(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiInjection {
    pub template_name: Option<String>,
    pub has_connection_notes: bool,
    pub has_global_instructions: bool,
}

impl AiInjection {
    pub fn shows_row(&self) -> bool {
        self.template_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty())
            || self.has_connection_notes
            || self.has_global_instructions
    }

    pub fn shows_priority(&self) -> bool {
        self.has_global_instructions
            && self
                .template_name
                .as_deref()
                .is_some_and(|name| !name.trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiPendingDraft {
    pub request_id: String,
    pub content: String,
}

impl AiPendingDraft {
    pub fn new(request_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            request_id: request_id.into(),
            content: content.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictResolution {
    Replace,
    Append,
}

#[derive(Clone, Debug, Default)]
pub struct AiChatInputAreaState {
    input: TextEdit,
    is_streaming: bool,
    snapshot: Option<AiChatContextSnapshot>,
    loaded_skills: Vec<AiLoadedSkill>,
    injection: Option<AiInjection>,
    kv_key_name: Option<String>,
    pending_conflict: Option<AiPendingDraft>,
    egress_summary: Option<String>,
    egress_database: Option<String>,
    egress_relaxed: bool,
    egress_has_context_files: bool,
    context_items_count: usize,
    db_session_id: Option<String>,
    database: Option<String>,
}

impl AiChatInputAreaState {
    pub fn input_text(&self) -> &str {
        &self.input.text
    }

    crate::state_macros::getters! {
        pub input: &TextEdit => borrow;
        pub is_streaming: bool;
        pub snapshot: Option<&AiChatContextSnapshot> => as_ref;
        pub loaded_skills: &[AiLoadedSkill] => borrow;
        pub injection: Option<&AiInjection> => as_ref;
        pub kv_key_name: Option<&str> => as_deref;
        pub pending_conflict: Option<&AiPendingDraft> => as_ref;
        pub egress_summary: Option<&str> => as_deref;
        pub egress_database: Option<&str> => as_deref;
        pub egress_relaxed: bool;
        pub egress_has_context_files: bool;
        pub context_items_count: usize;
        pub db_session_id: Option<&str> => as_deref;
        pub database: Option<&str> => as_deref;
    }

    pub fn can_send(&self) -> bool {
        !self.input.text.trim().is_empty() && !self.is_streaming
    }

    pub fn input_edit(&mut self) -> &mut TextEdit {
        &mut self.input
    }

    pub fn show_loaded_skills(&self) -> bool {
        !self.loaded_skills.is_empty()
    }

    pub fn show_auto_context(&self) -> bool {
        has_snapshot_content(self.snapshot.as_ref())
    }

    pub fn show_injection(&self) -> bool {
        self.injection.as_ref().is_some_and(AiInjection::shows_row)
    }

    pub fn show_kv_chip(&self) -> bool {
        self.kv_key_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty())
    }

    pub fn show_conflict_bar(&self) -> bool {
        self.pending_conflict.is_some()
    }

    pub fn show_egress_notice(&self) -> bool {
        self.egress_relaxed
            || self.egress_has_context_files
            || self
                .egress_summary
                .as_deref()
                .is_some_and(|summary| !summary.trim().is_empty())
    }

    pub fn egress_summary_text(&self) -> Option<&str> {
        self.egress_summary
            .as_deref()
            .map(str::trim)
            .filter(|summary| !summary.is_empty())
    }

    pub fn egress_database_label(&self) -> Option<String> {
        let database = self.egress_database.as_deref().map(str::trim)?;
        if database.is_empty() {
            return None;
        }
        Some(t("chat.egressDatabase").replacen("{database}", database, 1))
    }

    pub fn egress_messages(&self) -> Vec<String> {
        let mut messages = Vec::new();
        if self.egress_relaxed {
            messages.push(t("chat.egressNoticeRelaxed").to_string());
        }
        if self.egress_has_context_files {
            messages.push(t("chat.egressNoticeContext").to_string());
        }
        messages
    }

    pub fn input_placeholder(&self) -> Option<&str> {
        if self.context_items_count == 0 {
            Some(t("chat.placeholder"))
        } else {
            None
        }
    }

    pub fn submit(&mut self) -> Option<String> {
        if !self.can_send() {
            return None;
        }
        let content = self.input.text.trim().to_string();
        let focused = self.input.focused;
        self.input = TextEdit::new(String::new());
        self.input.focused = focused;
        Some(content)
    }

    pub fn resolve_conflict(&mut self, strategy: ConflictResolution) -> Option<String> {
        let draft = self.pending_conflict.take()?;
        match strategy {
            ConflictResolution::Replace => {
                self.input = TextEdit::new(draft.content);
            }
            ConflictResolution::Append => {
                let separator = t("chat.draft.appendSeparator");
                self.input =
                    TextEdit::new(format!("{}{}{}", self.input.text, separator, draft.content));
            }
        }
        Some(draft.request_id)
    }

    pub fn dismiss_conflict(&mut self) {
        self.pending_conflict = None;
    }

    pub fn remove_snapshot_field(&mut self, field: &str) {
        let Some(snapshot) = self.snapshot.as_mut() else {
            return;
        };
        match field {
            "editorSql" => snapshot.editor_sql = None,
            "selection" => snapshot.selection = None,
            "lastError" => snapshot.last_error = None,
            "resultPreview" => snapshot.result_preview = None,
            _ => return,
        }
        if !has_snapshot_content(self.snapshot.as_ref()) {
            self.snapshot = None;
        }
    }


    pub fn set_input(&mut self, input: impl Into<String>) {
        self.input = TextEdit::new(input.into());
    }

    pub fn set_streaming(&mut self, is_streaming: bool) {
        self.is_streaming = is_streaming;
    }

    pub fn set_snapshot(&mut self, snapshot: Option<AiChatContextSnapshot>) {
        self.snapshot = snapshot;
    }

    pub fn set_loaded_skills(&mut self, skills: Vec<AiLoadedSkill>) {
        self.loaded_skills = skills;
    }

    pub fn set_injection(&mut self, injection: Option<AiInjection>) {
        self.injection = injection;
    }

    pub fn set_kv_key_name(&mut self, key_name: Option<String>) {
        self.kv_key_name = key_name;
    }

    pub fn set_pending_conflict(&mut self, draft: Option<AiPendingDraft>) {
        self.pending_conflict = draft;
    }

    pub fn set_egress(
        &mut self,
        summary: Option<String>,
        database: Option<String>,
        relaxed: bool,
        has_context_files: bool,
    ) {
        self.egress_summary = summary;
        self.egress_database = database;
        self.egress_relaxed = relaxed;
        self.egress_has_context_files = has_context_files;
    }

    pub fn set_context_items_count(&mut self, count: usize) {
        self.context_items_count = count;
    }

    pub fn set_db_session_id(&mut self, db_session_id: Option<String>) {
        self.db_session_id = db_session_id;
    }

    pub fn set_database(&mut self, database: Option<String>) {
        self.database = database;
    }
}
