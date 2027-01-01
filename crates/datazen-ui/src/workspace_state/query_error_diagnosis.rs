//! Native query-error diagnosis, scoped to the failed result's editor target.
use datazen_ui_api::{
    native_query_diagnosis::{NativeQueryDiagnosisRequest, NativeQueryDiagnosisUpdate},
    NativeQueryDatabase,
};
use rune::Tx;

use crate::{components::ai::DiagnosisPanelState, i18n::t, types::Section, AppState};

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
}

impl FailedQueryOwner<'_> {
    pub(crate) fn can_diagnose(&self) -> bool {
        NativeQueryDiagnosisRequest::can_build(
            self.target,
            self.database_type,
            self.sql,
            self.error,
        )
    }
}

impl AppState {
    pub(crate) fn open_query_error_diagnosis(&mut self, result_id: u32) {
        if self.query_error_owner(result_id).is_none() {
            return;
        }
        if self.query_error_diagnosis.visible_for != Some(result_id) {
            self.close_query_error_diagnosis();
        }
        self.start_query_error_diagnosis(result_id);
    }

    pub(crate) fn start_query_error_diagnosis(&mut self, result_id: u32) {
        let Some(owner) = self.query_error_owner(result_id) else {
            self.close_query_error_diagnosis();
            return;
        };
        let editor_tab = owner.editor_tab;
        let target = owner.target.clone();
        self.query_error_diagnosis.visible_for = Some(result_id);
        self.query_error_diagnosis.owner_editor_tab = Some(editor_tab);
        self.query_error_diagnosis.target = Some(target);
        // A saved model can exist before anyone mounts Settings or chat.
        // Only this explicit action reads the real profile metadata; render
        // and idle refresh never contact a model or a profile file.
        self.refresh_native_ai_profile_snapshot();
        self.query_error_diagnosis.panel.is_configured = self.native_ai_profiles.configured();
        if !self.query_error_diagnosis.panel.is_configured {
            if let Some(id) = self.query_error_diagnosis.request_id.take() {
                self.desktop.cancel_native_query_diagnosis(&id);
            }
            self.clear_query_error_diagnosis();
            return;
        }
        let Some(owner) = self.query_error_owner(result_id) else {
            self.close_query_error_diagnosis();
            return;
        };
        let request = NativeQueryDiagnosisRequest::for_failed_query(
            self.builtin_language(),
            owner.target,
            owner.database_type,
            owner.sql,
            owner.error,
        );
        let Some(request) = request else {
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
        })
    }
}

#[cfg(test)]
mod tests;
