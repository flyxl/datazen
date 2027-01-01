//! Retry a failed Native query only while its editor and database context stay current.
use datazen_ui_api::NativeQueryDatabase;

use super::query_error_diagnosis::FailedQueryOwner;
use rune::Tx;

use crate::{types::Section, AppState};

#[derive(Default)]
pub(crate) struct State {
    pending: Option<Pending>,
    confirm_open: bool,
}

struct Pending {
    result_id: u32,
    editor_tab: u32,
    target: NativeQueryDatabase,
    database_type: String,
    sql: String,
}

impl AppState {
    fn query_error_retry_available(&self, result_id: u32) -> Option<FailedQueryOwner<'_>> {
        if self.active != Section::Workspace
            || self.connect_loading.is_some()
            || self.query_loading.is_some()
            || self.native_query.is_some()
            || self.sql.composition().is_some()
            || self.app_approval_active()
            || self.query_review_pending()
            || self.query_database_switch.busy()
            || self.results.selected != Some(result_id)
            || !self.desktop.supports_native_query_stop()
            || !self.tabs.selected_query().is_some()
        {
            return None;
        }
        let owner = self.query_error_owner(result_id)?;
        if !owner.can_diagnose() {
            return None;
        }
        let sql = self
            .sql
            .query_execution_text(|source| self.desktop.editor_statement_ranges(source))
            .ok()??;
        (sql == owner.sql).then_some(owner)
    }

    pub(crate) fn can_retry_query_error(&self, result_id: u32) -> bool {
        self.query_error_retry_available(result_id).is_some()
    }

    pub(crate) fn open_query_error_retry(&mut self, result_id: u32) {
        let Some(owner) = self.query_error_retry_available(result_id) else {
            return;
        };
        // Capture the exact original owner/statement only on opening the
        // confirmation, rather than constructing a hypothetical session ID
        // and a JSON fingerprint on every render.
        self.query_error_retry.pending = Some(Pending {
            result_id,
            editor_tab: owner.editor_tab,
            target: owner.target.clone(),
            database_type: owner.database_type.trim().to_owned(),
            sql: owner.sql.to_owned(),
        });
        self.query_error_retry.confirm_open = true;
    }

    fn query_error_retry_confirmation_valid(&self) -> bool {
        let Some(pending) = self.query_error_retry.pending.as_ref() else {
            return false;
        };
        self.query_error_retry_confirmation_valid_for(pending)
    }

    pub(crate) fn query_error_retry_confirmation_open(&self) -> bool {
        self.query_error_retry.confirm_open
    }

    pub(crate) fn retire_query_error_retry(&mut self) {
        self.query_error_retry = State::default();
    }

    pub(crate) fn confirm_query_error_retry(&mut self, tx: &mut Tx) {
        let Some(pending) = self.query_error_retry.pending.take() else {
            self.query_error_retry.confirm_open = false;
            return;
        };
        self.query_error_retry.confirm_open = false;
        if self.query_error_retry_confirmation_valid_for(&pending) {
            self.run_query_from(
                tx,
                crate::query_editor_tabs::execution_ask::Opener::Results(pending.result_id),
            );
        }
    }

    fn query_error_retry_confirmation_valid_for(&self, pending: &Pending) -> bool {
        self.query_error_retry_available(pending.result_id)
            .is_some_and(|owner| {
                owner.editor_tab == pending.editor_tab
                    && owner.target == &pending.target
                    && owner.database_type.trim() == pending.database_type
                    && owner.sql == pending.sql
            })
    }

    pub(crate) fn cancel_query_error_retry(&mut self, tx: &mut Tx) {
        self.retire_query_error_retry();
        tx.focus("query-error-retry-open", true);
    }

    pub(crate) fn sync_query_error_retry(&mut self) -> bool {
        if !self.query_error_retry.confirm_open {
            return false;
        }
        if self.query_error_retry_confirmation_valid() {
            return false;
        }
        self.retire_query_error_retry();
        true
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<rune::El>) {
    use crate::{
        i18n::t,
        ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    };

    if !state.query_error_retry_confirmation_open() {
        return;
    }
    ConfirmDialog::new(
        "query-error-retry-confirm",
        t("query.retry"),
        t("query.retryConfirm"),
    )
    .kind(ConfirmKind::Info)
    .confirm_label(t("query.retry"))
    .desktop_layout()
    .on_cancel_tx(AppState::cancel_query_error_retry)
    .on_confirm_tx(AppState::confirm_query_error_retry)
    .build(dark, layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{ConnectionProfile, DesktopAdapter};

    struct NativeAdapter;

    datazen_ui_api::default_desktop_ports!(NativeAdapter, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for NativeAdapter {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            Err("test adapter does not list connections".into())
        }
    }

    impl datazen_ui_api::ports::QueryPort for NativeAdapter {
        fn supports_native_query_stop(&self) -> bool {
            true
        }
    }

    impl datazen_ui_api::ports::TablePort for NativeAdapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&datazen_ui_api::ColumnSort>,
            _: Option<&datazen_ui_api::ColumnFilter>,
        ) -> Result<datazen_ui_api::TablePage, String> {
            Err("test adapter does not read tables".into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("test adapter does not commit cells".into())
        }
    }

    impl DesktopAdapter for NativeAdapter {}

    fn failed_query() -> (AppState, u32) {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.desktop = Box::new(NativeAdapter);
        let editor = state
            .open_query_tab("Failed query")
            .unwrap_or_else(|| panic!("query tab opens"));
        let sql = "SELECT * FROM missing_table";
        state.sql = crate::sql_editor::SqlEditor::from_doc(sql);
        state.sql.set_main_caret(sql.len());
        let target = NativeQueryDatabase {
            connection_id: "fixture-connection".into(),
            database: "datazen_e2e".into(),
        };
        state.desktop_connection = Some(target.connection_id.clone());
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: target.connection_id.clone(),
            name: "Disposable SQLite".into(),
            engine: "sqlite".into(),
            host: None,
        }]);
        state.query_database_targets.insert(editor, target.clone());
        let result = state.add_query_result_tab(None);
        state.results.selected = Some(result);
        if let Some(tab) = state.results.tabs.iter_mut().find(|tab| tab.id == result) {
            tab.executed_sql = "SELECT * FROM missing_table".into();
            tab.owner_editor_tab = Some(editor);
            tab.owner_target = Some(target);
            tab.error_key = Some("query.nativeStatementRejected");
        }
        (state, result)
    }

    #[test]
    fn retry_confirmation_opens_only_for_the_same_failed_sql() {
        let (mut state, result) = failed_query();
        state.open_query_error_retry(result);
        assert!(state.query_error_retry_confirmation_open());
        state
            .sql
            .replace_range(0, state.sql.doc().len(), "SELECT 2");
        assert!(state.sync_query_error_retry());
        assert!(!state.query_error_retry_confirmation_open());
    }

    #[test]
    fn retry_confirmation_is_not_available_after_switching_result() {
        let (mut state, result) = failed_query();
        state.open_query_error_retry(result);
        state.results.selected = None;
        assert!(state.sync_query_error_retry());
        assert!(!state.query_error_retry_confirmation_open());
    }

    #[test]
    fn retry_confirmation_rejects_rebound_result_target_even_with_the_same_sql() {
        let (mut state, result) = failed_query();
        state.open_query_error_retry(result);
        assert!(state.query_error_retry_confirmation_open());
        let tab = state
            .results
            .tabs
            .iter_mut()
            .find(|tab| tab.id == result)
            .unwrap();
        let editor = tab.owner_editor_tab.unwrap();
        let mut replacement = tab.owner_target.clone().unwrap();
        replacement.database = "other_database".into();
        tab.owner_target = Some(replacement.clone());
        state.query_database_targets.insert(editor, replacement);
        // The owner is current again, and the statement is unchanged, but
        // the previous confirmation was not granted for this database.
        assert!(state.can_retry_query_error(result));
        assert!(state.sync_query_error_retry());
        assert!(!state.query_error_retry_confirmation_open());
    }

    #[test]
    fn retry_confirmation_rejects_changed_engine_and_empty_error() {
        let (mut state, result) = failed_query();
        state.open_query_error_retry(result);
        assert!(state.query_error_retry_confirmation_open());
        state.desktop_connections.as_mut().unwrap()[0].engine = "postgresql".into();
        assert!(state.can_retry_query_error(result));
        assert!(state.sync_query_error_retry());
        assert!(!state.query_error_retry_confirmation_open());
        state
            .results
            .tabs
            .iter_mut()
            .find(|tab| tab.id == result)
            .unwrap()
            .error_message = Some("  ".into());
        assert!(!state.can_retry_query_error(result));
        state.open_query_error_retry(result);
        assert!(!state.query_error_retry_confirmation_open());
    }
}
