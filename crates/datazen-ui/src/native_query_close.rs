//! Bind close confirmation and precise host cancellation to one running query.
use std::rc::Rc;

use datazen_ui_api::TabKind;

use crate::{state_def::AppState, views::RunningExecutionCloseRequest};

struct CloseBatch {
    targets: Vec<u32>,
    session: Rc<()>,
}

pub(crate) struct NativeQuery {
    pub generation: u32,
    tab: u32,
    sql: String,
    stop_requested: bool,
    close_after_stop: bool,
    close_batch: Option<CloseBatch>,
}

impl NativeQuery {
    pub(crate) fn sql(&self) -> &str {
        &self.sql
    }

    pub fn new(generation: u32, tab: u32, sql: String) -> Self {
        Self {
            generation,
            tab,
            sql,
            stop_requested: false,
            close_after_stop: false,
            close_batch: None,
        }
    }
}

impl AppState {
    pub(crate) fn native_query_selected(&self) -> bool {
        self.tabs
            .selected()
            .is_some_and(|tab| self.native_query_running_in(tab.id))
    }

    pub(crate) fn native_query_running_in(&self, id: u32) -> bool {
        self.native_query
            .as_ref()
            .is_some_and(|query| query.tab == id)
    }

    pub(crate) fn tab_is_clean_for_context_close(&self, id: u32) -> bool {
        let Some(tab) = self.tabs.tabs().iter().find(|tab| tab.id == id) else {
            return false;
        };
        match tab.kind {
            TabKind::Query => self.query_tab_draft_is_pristine(id),
            TabKind::Table if self.tabs.selected().is_some_and(|tab| tab.id == id) => {
                !self.grid.editing && self.grid.dirty_cells() == 0 && self.commit_loading.is_none()
            }
            TabKind::Table | TabKind::Object => true,
        }
    }

    pub(crate) fn maybe_confirm_running_tab_close(&mut self, id: u32) -> bool {
        self.ask_before_closing_running_tab(id, None)
    }

    pub(crate) fn ask_before_closing_tab_batch(&mut self, running: u32, targets: Vec<u32>) {
        let batch = CloseBatch {
            targets,
            session: self.query_editor_tabs.tab_session.clone(),
        };
        self.ask_before_closing_running_tab(running, Some(batch));
    }

    fn ask_before_closing_running_tab(&mut self, id: u32, batch: Option<CloseBatch>) -> bool {
        let Some(query) = self.native_query.as_mut().filter(|q| q.tab == id) else {
            return false;
        };
        if self.running_close_request.is_none() && !query.close_after_stop {
            let title = self
                .tabs
                .tabs()
                .iter()
                .find(|tab| tab.id == id)
                .map(|tab| tab.title.clone())
                .unwrap_or_default();
            query.close_batch = batch;
            let request = RunningExecutionCloseRequest {
                panel_id: query.tab.to_string(),
                title,
                pane_id: query.generation.to_string(),
                sql: query.sql.clone(),
                running_panes: 1,
            };
            self.ask_running_execution_close(request);
        }
        true
    }

    pub(crate) fn discard_running_close_batch(&mut self, request: &RunningExecutionCloseRequest) {
        if let Some(query) = self.native_query.as_mut().filter(|query| {
            request.panel_id == query.tab.to_string()
                && request.pane_id == query.generation.to_string()
        }) {
            query.close_batch = None;
        }
    }

    pub(crate) fn stop_confirmed_tab(&mut self, request: &RunningExecutionCloseRequest) {
        let Some(query) = self.native_query.as_ref() else {
            return;
        };
        if request.panel_id == query.tab.to_string()
            && request.pane_id == query.generation.to_string()
        {
            self.request_running_query_stop(query.generation, true);
        }
    }

    pub(crate) fn request_running_query_stop(&mut self, generation: u32, close_after: bool) {
        let Some(query) = self
            .native_query
            .as_mut()
            .filter(|q| q.generation == generation)
        else {
            return;
        };
        if query.stop_requested || self.desktop.request_native_query_stop(generation) {
            query.stop_requested = true;
            query.close_after_stop |= close_after;
        } else {
            query.close_batch = None;
            self.query_action_notice("Unable to request a stop for this query.");
        }
    }

    pub(crate) fn note_query_stop_rejected(&mut self, generation: u32) {
        if let Some(query) = self
            .native_query
            .as_mut()
            .filter(|q| q.generation == generation)
        {
            query.stop_requested = false;
            query.close_after_stop = false;
            query.close_batch = None;
            self.query_action_notice("The database did not accept the query stop.");
        }
    }

    pub(crate) fn expire_running_close_copy(&mut self, now: f64) -> bool {
        if self.running_close_sql_copied_until.is_some_and(|deadline| deadline <= now) {
            self.running_close_sql_copied_until = None;
            return true;
        }
        false
    }

    pub(crate) fn finish_running_query(&mut self, generation: u32, terminal: bool) {
        if self
            .native_query
            .as_ref()
            .is_none_or(|q| q.generation != generation)
        {
            return;
        }
        let Some(query) = self.native_query.take() else {
            return;
        };
        if self
            .running_close_request
            .as_ref()
            .is_some_and(|request| request.pane_id == generation.to_string())
        {
            self.running_close_request = None;
            self.running_close_sql_copied_until = None;
        }
        if query.close_after_stop {
            if terminal {
                self.next_query_generation();
                self.query_loading = None;
                self.complete_running_tab_close(query);
            } else {
                self.query_action_notice(
                    "Unable to confirm the query stopped. The tab is still open.",
                );
            }
        }
    }

    fn complete_running_tab_close(&mut self, query: NativeQuery) {
        let route = self.active;
        if let Some(batch) = query.close_batch {
            // Tab IDs can be reused only after replacing the workspace.
            // Revalidate the exact original targets before changing selection;
            // edits or newly opened tabs must survive the asynchronous stop.
            if Rc::ptr_eq(&batch.session, &self.query_editor_tabs.tab_session) {
                let clean: Vec<_> = batch
                    .targets
                    .into_iter()
                    .filter(|id| *id == query.tab || self.tab_is_clean_for_context_close(*id))
                    .collect();
                for id in clean {
                    self.close_tab_now(id);
                }
            }
        } else {
            self.close_tab_now(query.tab);
        }
        self.active = route;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Section;

    fn tabs_with_running_query() -> (AppState, [u32; 4]) {
        let mut state = AppState::default();
        let tabs = std::array::from_fn(|_| state.open_query_tab("Same title").unwrap());
        state.native_query = Some(NativeQuery::new(8, tabs[1], "SELECT 1".into()));
        // Model an accepted stop request independently of the UI confirmation.
        state.native_query.as_mut().unwrap().stop_requested = true;
        (state, tabs)
    }

    fn ids(state: &AppState) -> Vec<u32> {
        state.tabs.tabs().iter().map(|tab| tab.id).collect()
    }

    #[test]
    fn cancelling_batch_keeps_neighbors_and_a_later_single_close_stays_single() {
        let (mut state, tabs) = tabs_with_running_query();
        state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
        assert_eq!(ids(&state), tabs);
        state.answer_running_execution_close(false);
        assert_eq!(ids(&state), tabs);
        assert!(state.native_query.as_ref().unwrap().close_batch.is_none());

        assert!(!state.close_tab(tabs[1]));
        state.answer_running_execution_close(true);
        assert_eq!(ids(&state), tabs);
        state.finish_running_query(8, true);
        assert_eq!(ids(&state), [tabs[0], tabs[2], tabs[3]]);
    }

    #[test]
    fn accepted_batch_waits_for_exact_stop_and_keeps_new_or_edited_tabs() {
        let (mut state, tabs) = tabs_with_running_query();
        state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
        state.answer_running_execution_close(true);
        state.finish_running_query(7, true);
        assert_eq!(ids(&state), tabs);
        assert!(state.select_tab(tabs[2]));
        state.sql.insert("Edited while the stop was pending");
        let new = state.open_query_tab("Same title").unwrap();
        state.active = Section::Dashboards;

        state.finish_running_query(8, true);
        assert_eq!(ids(&state), [tabs[2], new]);
        assert_eq!(state.active, Section::Dashboards);
        assert!(state.select_tab(tabs[2]));
        assert_eq!(state.sql.doc(), "Edited while the stop was pending");
    }

    #[test]
    fn retired_workspace_lease_prevents_old_batch_closing_reused_tab_ids() {
        let (mut state, tabs) = tabs_with_running_query();
        state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
        state.answer_running_execution_close(true);
        state.query_editor_tabs.tab_session = Rc::new(());
        state.finish_running_query(8, true);
        assert_eq!(ids(&state), tabs);
    }
}
