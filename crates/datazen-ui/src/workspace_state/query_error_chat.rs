//! Query error to AI chat draft handoff, scoped to the result's original owner.

use std::sync::atomic::{AtomicU64, Ordering};

use datazen_ui_api::{build_native_query_error_chat_prompt, TabKind};

use crate::{components::ai::AiPendingDraft, i18n::t, types::Section, AppState};

static NEXT_QUERY_ERROR_DRAFT: AtomicU64 = AtomicU64::new(1);

impl AppState {
    pub(crate) fn has_query_error_chat_context(&self, result_id: u32) -> bool {
        self.query_error_chat_context(result_id).is_some()
    }

    pub(crate) fn open_query_error_chat_draft(&mut self, result_id: u32) -> bool {
        let Some(content) = self.query_error_chat_context(result_id) else {
            return false;
        };
        let serial = NEXT_QUERY_ERROR_DRAFT.fetch_add(1, Ordering::Relaxed);
        let request_id = format!("query-error-{}-{serial}", std::process::id());
        self.open_ai_chat_draft(AiPendingDraft::new(request_id, content));
        true
    }

    fn query_error_chat_context(&self, result_id: u32) -> Option<String> {
        let result = self
            .query_result_tabs
            .iter()
            .find(|tab| tab.id == result_id && tab.error_key.is_some())?;
        if self.selected_query_result != Some(result_id) || self.active != Section::Workspace {
            return None;
        }
        let editor_tab = result.owner_editor_tab?;
        if !self
            .tabs
            .selected()
            .is_some_and(|tab| tab.kind == TabKind::Query && tab.id == editor_tab)
        {
            return None;
        }
        let target = result.owner_target.as_ref()?;
        let current_target = self
            .query_database_target()
            .or_else(|| self.desktop.native_from_catalog_target());
        if self.desktop_connection.as_deref() != Some(target.connection_id.as_str())
            || current_target.as_ref() != Some(target)
        {
            return None;
        }
        let profile = self
            .desktop_connections
            .as_ref()?
            .iter()
            .find(|profile| profile.id == target.connection_id)?;
        let error = result
            .error_message
            .as_deref()
            .or_else(|| result.error_key.map(t))?;
        Some(build_native_query_error_chat_prompt(
            &result.executed_sql,
            &error,
            &profile.engine,
            &target.database,
            None,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{ConnectionProfile, NativeQueryDatabase};

    fn failed_query() -> (AppState, u32, u32) {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        let editor = state
            .open_query_tab("Failed query")
            .unwrap_or_else(|| panic!("query tab opens"));
        let target = NativeQueryDatabase {
            connection_id: "fixture-connection".into(),
            database: "datazen_e2e".into(),
        };
        state.desktop_connection = Some(target.connection_id.clone());
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: target.connection_id.clone(),
            name: "Disposable PostgreSQL".into(),
            engine: "postgresql".into(),
            host: Some("127.0.0.1".into()),
        }]);
        state.query_database_targets.insert(editor, target.clone());

        let result = state.add_query_result_tab(None);
        state.selected_query_result = Some(result);
        let tab = state
            .query_result_tabs
            .iter_mut()
            .find(|tab| tab.id == result)
            .unwrap_or_else(|| panic!("result tab exists"));
        tab.executed_sql = "SELECT 'password=fixture-secret' FROM missing_table".into();
        tab.owner_editor_tab = Some(editor);
        tab.owner_target = Some(target);
        tab.error_key = Some("query.nativeStatementRejected");
        (state, editor, result)
    }

    #[test]
    fn current_failed_query_opens_a_redacted_draft_without_sending_it() {
        let (mut state, _, result) = failed_query();

        assert!(state.has_query_error_chat_context(result));
        assert!(state.open_query_error_chat_draft(result));
        assert!(state.ai_chat_open);
        let draft = state
            .ai_pending_draft
            .as_ref()
            .unwrap_or_else(|| panic!("draft is queued for the chat panel"));
        assert!(draft.content.contains("Database type: postgresql"));
        assert!(draft.content.contains("[REDACTED]"));
        assert!(!draft.content.contains("fixture-secret"));
        assert!(draft.content.contains(t("query.nativeStatementRejected")));
    }

    #[test]
    fn failed_query_draft_is_hidden_when_its_editor_or_database_is_stale() {
        let (mut state, _, result) = failed_query();
        state.open_query_tab("Different query");
        assert!(!state.has_query_error_chat_context(result));
        assert!(!state.open_query_error_chat_draft(result));
        assert!(state.ai_pending_draft.is_none());

        let (mut state, editor, result) = failed_query();
        state.query_database_targets.insert(
            editor,
            NativeQueryDatabase {
                connection_id: "fixture-connection".into(),
                database: "other_database".into(),
            },
        );
        assert!(!state.has_query_error_chat_context(result));
        assert!(!state.open_query_error_chat_draft(result));
        assert!(state.ai_pending_draft.is_none());
    }
}
