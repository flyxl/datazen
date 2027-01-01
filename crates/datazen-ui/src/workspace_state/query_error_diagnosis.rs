//! Native query-error diagnosis, scoped to the failed result's editor target.
use datazen_ui_api::{
    native_query_diagnosis::{NativeQueryDiagnosisRequest, NativeQueryDiagnosisUpdate},
    NativeQueryDatabase, QueryActionBuildResult, QueryDiagnosisContext,
};
use rune::Tx;

use crate::{
    components::ai::{diagnose_request, DiagnoseRequest, DiagnosisPanelState},
    i18n::t,
    types::Section,
    AppState,
};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) visible_for: Option<u32>,
    pub(crate) panel: DiagnosisPanelState,
    request_id: Option<String>,
    owner_editor_tab: Option<u32>,
    target: Option<NativeQueryDatabase>,
}

/// One borrowed authority for the failed result, its editor and live target.
pub(crate) struct FailedQueryOwner<'a> {
    pub(crate) editor_tab: u32,
    pub(crate) target: &'a NativeQueryDatabase,
    pub(crate) sql: &'a str,
    pub(crate) error: &'a str,
    pub(crate) database_type: &'a str,
    connection_name: &'a str,
}

impl FailedQueryOwner<'_> {
    pub(crate) fn can_diagnose(&self) -> bool {
        [
            self.sql,
            self.error,
            &self.target.connection_id,
            self.database_type,
            &self.target.database,
        ]
        .iter()
        .all(|field| !field.trim().is_empty())
    }
}

impl AppState {
    pub(crate) fn query_error_diagnosis_context(
        &self,
        result_id: u32,
    ) -> Option<QueryActionBuildResult<QueryDiagnosisContext>> {
        let owner = self.query_error_owner(result_id)?;
        let input = serde_json::json!({
            "sql": owner.sql,
            "errorMessage": owner.error,
            "connectionId": owner.target.connection_id,
            // The native request carries a target token and derives the real
            // live session id in the host. This local id only satisfies the
            // shared React-compatible action-context contract.
            "dbSessionId": owner.target.connection_id,
            "databaseType": owner.database_type,
            "database": owner.target.database,
            "connectionContext": {
                "connectionId": owner.target.connection_id,
                "dbSessionId": owner.target.connection_id,
                "databaseType": owner.database_type,
                "name": owner.connection_name,
            },
            "schemaContext": {"tables": [], "views": [], "columns": {}}
        });
        Some(datazen_ui_api::build_query_diagnosis_context(Some(&input)))
    }

    pub(crate) fn open_query_error_diagnosis(&mut self, result_id: u32) {
        let Some(owner) = self.query_error_owner(result_id) else {
            return;
        };
        let editor_tab = owner.editor_tab;
        let target = owner.target.clone();
        if self.query_error_diagnosis.visible_for != Some(result_id) {
            self.close_query_error_diagnosis();
            self.query_error_diagnosis.visible_for = Some(result_id);
        }
        self.query_error_diagnosis.owner_editor_tab = Some(editor_tab);
        self.query_error_diagnosis.target = Some(target);
        self.query_error_diagnosis.panel.is_configured = self.native_ai_profiles.configured();
        if !self.query_error_diagnosis.panel.is_configured {
            return;
        }
        self.start_query_error_diagnosis(result_id);
    }

    pub(crate) fn start_query_error_diagnosis(&mut self, result_id: u32) {
        if !self.native_ai_profiles.configured() {
            self.query_error_diagnosis.panel.is_configured = false;
            self.query_error_diagnosis.visible_for = Some(result_id);
            return;
        }
        let Some(owner) = self.query_error_owner(result_id) else {
            self.close_query_error_diagnosis();
            return;
        };
        let editor_tab = owner.editor_tab;
        let target = owner.target.clone();
        self.query_error_diagnosis.owner_editor_tab = Some(editor_tab);
        self.query_error_diagnosis.target = Some(target.clone());
        let Some(context) = self.query_error_diagnosis_context(result_id) else {
            self.query_error_diagnosis.panel.diagnosis_error =
                Some(t("ai.nativeChatFailed").to_owned());
            return;
        };
        let Some(DiagnoseRequest {
            sql, error_message, ..
        }) = diagnose_request(&context)
        else {
            self.query_error_diagnosis.panel.diagnosis_error =
                Some(t("ai.nativeChatFailed").to_owned());
            return;
        };
        if let Some(id) = self.query_error_diagnosis.request_id.take() {
            self.desktop.cancel_native_query_diagnosis(&id);
        }
        self.query_error_diagnosis.panel.is_diagnosing = true;
        self.query_error_diagnosis.panel.diagnosis = None;
        self.query_error_diagnosis.panel.diagnosis_error = None;
        self.query_error_diagnosis.panel.is_configured = self.native_ai_profiles.configured();
        self.query_error_diagnosis.visible_for = Some(result_id);
        let request = NativeQueryDiagnosisRequest {
            language: self.builtin_language(),
            target,
            sql,
            error_message,
        };
        match self.desktop.begin_native_query_diagnosis(request) {
            Some(id) => {
                self.query_error_diagnosis.request_id = Some(id);
            }
            None => {
                self.query_error_diagnosis.panel.is_diagnosing = false;
                self.query_error_diagnosis.panel.diagnosis_error =
                    Some(t("ai.nativeChatFailed").to_owned());
            }
        }
    }

    pub(crate) fn apply_query_error_diagnosis_sql(&mut self, result_id: u32, sql: &str) {
        if self.query_error_owner(result_id).is_some() && !sql.trim().is_empty() {
            self.insert_ai_sql(sql);
        }
        self.close_query_error_diagnosis();
    }

    pub(crate) fn clear_query_error_diagnosis(&mut self) {
        self.query_error_diagnosis.panel.diagnosis = None;
        self.query_error_diagnosis.panel.is_diagnosing = false;
        self.query_error_diagnosis.panel.diagnosis_error = None;
    }

    pub(crate) fn close_query_error_diagnosis(&mut self) {
        if let Some(id) = self.query_error_diagnosis.request_id.take() {
            self.desktop.cancel_native_query_diagnosis(&id);
        }
        self.query_error_diagnosis = State::default();
    }

    pub(crate) fn sync_query_error_diagnosis(&mut self, tx: &mut Tx) -> bool {
        self.query_error_diagnosis.panel.is_configured = self.native_ai_profiles.configured();
        let Some(result_id) = self.query_error_diagnosis.visible_for else {
            return false;
        };
        let still_owned = self.query_error_owner(result_id).is_some_and(|owner| {
            Some(owner.editor_tab) == self.query_error_diagnosis.owner_editor_tab
                && Some(owner.target) == self.query_error_diagnosis.target.as_ref()
        });
        if !still_owned {
            self.close_query_error_diagnosis();
            return true;
        }
        let mut changed = false;
        for update in self.desktop.poll_native_query_diagnosis() {
            match update {
                NativeQueryDiagnosisUpdate::Finished { id, result }
                    if self.query_error_diagnosis.request_id.as_deref() == Some(&id) =>
                {
                    self.query_error_diagnosis.request_id = None;
                    self.query_error_diagnosis.panel.is_diagnosing = false;
                    match result {
                        Ok(result) => {
                            self.query_error_diagnosis.panel.diagnosis = Some(result);
                            self.query_error_diagnosis.panel.diagnosis_error = None;
                        }
                        Err(error) => {
                            self.query_error_diagnosis.panel.diagnosis = None;
                            self.query_error_diagnosis.panel.diagnosis_error = Some(error);
                        }
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        if self.query_error_diagnosis.request_id.is_some() {
            tx.wake_after(std::time::Duration::from_millis(35));
        }
        changed
    }

    pub(crate) fn query_error_owner(&self, result_id: u32) -> Option<FailedQueryOwner<'_>> {
        let result = self
            .results
            .tabs
            .iter()
            .find(|tab| tab.id == result_id && tab.error_key.is_some())?;
        if self.results.selected != Some(result_id) || self.active != Section::Workspace {
            return None;
        }
        let editor_tab = result.owner_editor_tab?;
        if !self
            .tabs
            .selected_query()
            .is_some_and(|tab| tab.id == editor_tab)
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
        let profile = self.desktop_profile(&target.connection_id)?;
        let error = result
            .error_message
            .as_deref()
            .or_else(|| result.error_key.map(t))?;
        Some(FailedQueryOwner {
            editor_tab,
            target,
            sql: &result.executed_sql,
            error,
            database_type: &profile.engine,
            connection_name: &profile.name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{ConnectionProfile, QueryActionBuildResult};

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
        state.results.selected = Some(result);
        let tab = state
            .results
            .tabs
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
    fn diagnosis_context_redacts_text_and_is_bound_to_the_selected_target() {
        let (state, _, result) = failed_query();
        let context = state
            .query_error_diagnosis_context(result)
            .unwrap_or_else(|| panic!("current failed query has diagnosis context"));
        let QueryActionBuildResult::Success(success) = context else {
            panic!("the selected target provides a valid diagnosis context");
        };
        assert!(success.context.safe_sql.contains("[REDACTED]"));
        assert!(!success.context.safe_sql.contains("fixture-secret"));
        assert_eq!(success.context.database, "datazen_e2e");
        assert_eq!(success.context.database_type, "postgresql");
    }

    #[test]
    fn stale_editor_cannot_reuse_a_failed_query_diagnosis_context() {
        let (mut state, _, result) = failed_query();
        state.open_query_tab("Different query");
        assert!(state.query_error_diagnosis_context(result).is_none());
    }

    #[test]
    fn stale_result_cannot_replace_the_active_editor_with_suggested_sql() {
        let (mut state, _, result) = failed_query();
        state.open_query_tab("Different query");
        state.apply_query_error_diagnosis_sql(result, "SELECT 2");
        assert_ne!(state.sql.doc(), "SELECT 2");
    }
}
