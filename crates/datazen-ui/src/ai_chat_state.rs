
use datazen_ui_api::{
    AiMemoryCreateInput, AiMemoryKind, AiMemoryScopeKind, AiMemorySensitivity, AiMemorySource,
    AiMemoryStatus,
};
use rune::Tx;

use crate::components::ai::{
    has_snapshot_content, AiChatContextSnapshot, AiMemoryCreateRequest,
    AiPendingDraft,
};
use crate::sql_editor::SqlEditor;
use crate::{query_selected, Section};

const SNAPSHOT_MAX_COLUMNS: u32 = 20;
const SNAPSHOT_MAX_ROWS: u32 = 5;
const SNAPSHOT_MAX_CELL_CHARS: usize = 500;

impl crate::AppState {
    pub fn toggle_ai_chat(&mut self) {
        let open = !self.ai_chat_open;
        if open {
            self.ai_draft_last_issue = None;
        }
        self.ai_chat_open = open;
    }

    pub fn open_ai_chat_draft(&mut self, draft: AiPendingDraft) {
        self.ai_pending_draft = Some(draft);
        if !self.ai_chat_open {
            self.ai_chat_open = true;
            self.ai_draft_last_issue = None;
        }
    }

    pub fn insert_ai_sql(&mut self, sql: &str) {
        if query_selected(self) {
            self.sql = SqlEditor::from_doc(sql);
        }
    }

    pub fn open_ai_new_query(&mut self, sql: &str) {
        if self.open_query_tab("Query").is_some() {
            self.sql = SqlEditor::from_doc(sql);
        }
    }

    pub fn sync_ai_chat_panel(&mut self, tx: &mut Tx) -> bool {
        let mounted = self.active == Section::Workspace && self.ai_chat_open;
        let profiles_changed =
            mounted && !self.ai_chat_mounted && self.refresh_native_ai_profiles();
        let editor_retired =
            !self.in_settings_section("ai") && self.retire_native_ai_profile_dialog();
        let history_changed =
            self.sync_compact_workflow_history() || profiles_changed || editor_retired;
        if !mounted {
            if self.ai_chat_mounted {
                self.ai_chat_mounted = false;
                self.ai_chat_panel.cancel_in_flight();
                self.sync_native_ai_chat(tx);
                return true;
            }
            return history_changed;
        }
        self.ai_chat_mounted = true;
        let mut changed = history_changed;
        if self.desktop.supports_native_ai_chat() {
            let configured = self.native_ai_profiles.configured();
            if configured != self.ai_chat_panel.is_configured() {
                self.ai_chat_panel.set_is_configured(configured);
                changed = true;
            }
        }

        let connection_before = self.ai_chat_panel.connection_id().map(str::to_string);
        if connection_before != self.desktop_connection {
            self.ai_chat_panel.cancel_in_flight();
        }
        self.ai_chat_panel
            .set_connection_id(self.desktop_connection.clone());
        if self.ai_chat_panel.connection_id().map(str::to_string) != connection_before {
            changed = true;
        }

        let dialect = self
            .current_desktop_profile()
            .and_then(|profile| {
                crate::components::ai::ai_code_block_state::SqlDialect::from_value(&profile.engine)
            })
            .map(|dialect| dialect.value());
        if self.ai_chat_panel.sql_dialect() != dialect {
            self.ai_chat_panel
                .set_sql_dialect(dialect.map(str::to_owned));
            changed = true;
        }

        let memory_enabled = self.native_ai_profiles.memory_enabled();
        if self.ai_memory_enabled != memory_enabled {
            self.ai_memory_enabled = memory_enabled;
            changed = true;
        }
        if self.ai_chat_panel.memory_enabled() != memory_enabled {
            self.ai_chat_panel.set_memory_enabled(memory_enabled);
            changed = true;
        }

        if self.ai_chat_panel.ensure_session() {
            changed = true;
        }

        let snapshot = self.ai_chat_snapshot();
        changed |= self.ai_chat_panel.sync_auto_context(snapshot.as_ref());

        if let Some(draft) = self.ai_pending_draft.clone() {
            let input_empty = self.ai_chat_panel.area().input_text().trim().is_empty();
            let issue = (
                draft.request_id.clone(),
                input_empty,
                self.ai_chat_panel.is_configured(),
            );
            if self.ai_draft_last_issue.as_ref() != Some(&issue) {
                self.ai_draft_last_issue = Some(issue);
                let input_before = self.ai_chat_panel.area().input_text().to_string();
                let conflict_before = self
                    .ai_chat_panel
                    .area()
                    .pending_conflict()
                    .map(|pending| pending.request_id.clone());
                self.ai_chat_panel.handle_draft_request(Some(&draft));
                let input_after = self.ai_chat_panel.area().input_text().to_string();
                let conflict_after = self
                    .ai_chat_panel
                    .area()
                    .pending_conflict()
                    .map(|pending| pending.request_id.clone());
                if input_after != input_before || conflict_after != conflict_before {
                    changed = true;
                }
            }
        }

        if self.ai_chat_panel.take_focus_input_request() {
            tx.focus("ai-input-text", true);
            changed = true;
        }

        let acks = self.ai_chat_panel.consumed_draft_ids();
        if acks.len() > self.ai_draft_acks_applied {
            let fresh = &acks[self.ai_draft_acks_applied..];
            if let Some(draft) = &self.ai_pending_draft {
                if fresh.iter().any(|id| id == &draft.request_id) {
                    self.ai_pending_draft = None;
                    self.ai_draft_last_issue = None;
                    changed = true;
                }
            }
            self.ai_draft_acks_applied = acks.len();
        }

        let memory_requests = self.ai_chat_panel.take_memory_create_requests();
        for request in memory_requests {
            let Some(input) = Self::native_memory_create_input(request) else {
                self.ai_chat_panel.report_remember_failed();
                changed = true;
                continue;
            };
            if !self.desktop.supports_native_ai_memory_management()
                || self.desktop.create_native_ai_memory(input).is_err()
            {
                self.ai_chat_panel.report_remember_failed();
            }
            changed = true;
        }

        self.sync_native_ai_chat(tx) || changed
    }

    fn native_memory_create_input(request: AiMemoryCreateRequest) -> Option<AiMemoryCreateInput> {
        let scope_type = match request.scope_type {
            "user" => AiMemoryScopeKind::User,
            "connection" => AiMemoryScopeKind::Connection,
            _ => return None,
        };
        let kind = match request.kind {
            "preference" => AiMemoryKind::Preference,
            _ => return None,
        };
        let source = match request.source {
            "explicit" => AiMemorySource::Explicit,
            _ => return None,
        };
        let status = match request.status {
            "candidate" => AiMemoryStatus::Candidate,
            _ => return None,
        };
        let sensitivity = match request.sensitivity {
            "normal" => AiMemorySensitivity::Normal,
            _ => return None,
        };
        Some(AiMemoryCreateInput {
            id: None,
            scope_type,
            scope_id: request
                .connection_id
                .as_ref()
                .map(|id| id.to_owned())
                .or_else(|| Some("datazen-native".to_owned())),
            connection_id: request.connection_id,
            database_name: None,
            schema_name: None,
            table_name: None,
            column_name: None,
            kind,
            subject: request.subject,
            content: request.content,
            structured_json: None,
            source: Some(source),
            source_ref: request.source_ref,
            confidence: Some(f64::from(request.confidence)),
            sensitivity: Some(sensitivity),
            status: Some(status),
            pinned: Some(false),
            expires_at: None,
        })
    }

    fn ai_chat_snapshot(&self) -> Option<AiChatContextSnapshot> {
        if self.active != Section::Workspace || !query_selected(self) {
            return None;
        }
        let editor_sql = self.sql.doc().trim();
        let editor_sql = if editor_sql.is_empty() {
            None
        } else {
            Some(editor_sql.to_string())
        };
        let selection = self.sql.selected_text();
        let selection = selection.trim();
        let selection = if selection.is_empty() {
            None
        } else {
            Some(selection.to_string())
        };
        let owned = self.selected_native_result_owner();
        let demo_grid = self.demo_fallback_allowed()
            && self.results.selected().is_none_or(|tab| {
                tab.owner_editor_tab.is_none() && tab.owner_target.is_none()
            });
        let successful = owned.filter(|tab| tab.error_key.is_none());
        let result_preview = (!self.query_loading_for_editor()
            && (successful.is_some() || demo_grid))
            .then(|| self.results.grid.as_ref())
            .flatten()
            .and_then(|grid| {
                let mut preview = grid.ai_chat_preview_head(
                    SNAPSHOT_MAX_COLUMNS,
                    SNAPSHOT_MAX_ROWS,
                    SNAPSHOT_MAX_CELL_CHARS,
                )?;
                if let Some(result) = successful {
                    preview.row_count = grid.ai_chat_complete_count(
                        result.artifact.as_ref(),
                        result.execution_stats,
                    );
                    preview.elapsed_ms = result.execution_stats
                        .filter(|stats| stats.affected_rows.is_none())
                        .map(|stats| stats.elapsed_ms);
                }
                Some(preview)
            });
        let last_error = owned
            .filter(|tab| tab.error_key.is_some() && !self.query_loading_for_editor()
                && self.query_error_owner(tab.id).is_some())
            .and_then(|tab| tab.error_key)
            .map(crate::i18n::t)
            .map(str::to_owned);
        let snapshot = AiChatContextSnapshot {
            editor_sql,
            selection,
            last_error,
            result_preview,
        };
        if has_snapshot_content(Some(&snapshot)) {
            Some(snapshot)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod snapshot_tests;

#[cfg(test)]
mod memory_create_tests {
    use super::*;

    fn request(scope_type: &'static str, connection_id: Option<&str>) -> AiMemoryCreateRequest {
        AiMemoryCreateRequest {
            scope_type,
            connection_id: connection_id.map(str::to_owned),
            kind: "preference",
            subject: "Prefer explicit SQL".to_owned(),
            content: "Show the generated SQL before applying changes.".to_owned(),
            source: "explicit",
            source_ref: Some("session-1".to_owned()),
            status: "candidate",
            sensitivity: "normal",
            confidence: 0.6,
        }
    }

    #[test]
    fn explicit_user_memory_maps_to_the_private_native_scope() {
        let input = crate::AppState::native_memory_create_input(request("user", None))
            .expect("explicit user memory is supported");

        assert_eq!(input.scope_type, AiMemoryScopeKind::User);
        assert_eq!(input.scope_id.as_deref(), Some("datazen-native"));
        assert_eq!(input.source, Some(AiMemorySource::Explicit));
        assert_eq!(input.status, Some(AiMemoryStatus::Candidate));
        assert_eq!(input.sensitivity, Some(AiMemorySensitivity::Normal));
        assert!((input.confidence.unwrap_or_default() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn explicit_connection_memory_keeps_its_owner_and_rejects_unknown_scope() {
        let input =
            crate::AppState::native_memory_create_input(request("connection", Some("conn-1")))
                .expect("connection memory is supported");

        assert_eq!(input.scope_type, AiMemoryScopeKind::Connection);
        assert_eq!(input.scope_id.as_deref(), Some("conn-1"));
        assert_eq!(input.connection_id.as_deref(), Some("conn-1"));
        assert!(
            crate::AppState::native_memory_create_input(request("organization", None)).is_none()
        );
    }
}
