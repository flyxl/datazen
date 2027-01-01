//! Bind close confirmation and precise host cancellation to one running query.
use std::rc::Rc;

use datazen_ui_api::TabKind;
use rune::Tx;

use crate::{state_def::AppState, types::Section, views::RunningExecutionCloseRequest};

pub(crate) enum CloseTarget {
    Tabs(Vec<u32>),
    Window,
}

struct CloseIntent {
    target: CloseTarget,
    unsaved_tabs: Vec<u32>,
    workspace: Rc<()>,
    connection: Option<String>,
    session_generation: Option<u32>,
}

impl CloseIntent {
    fn is_current(&self, state: &AppState) -> bool {
        state.connect_loading.is_none()
            && Rc::ptr_eq(&self.workspace, &state.query_editor_tabs.tab_session)
            && self.connection == state.desktop_connection
            && self.session_generation == state.navigator_value_search_session_generation
    }
}

pub(crate) struct NativeQuery {
    pub generation: u32,
    tab: u32,
    sql: String,
    display_sql: String,
    stop_requested: bool,
    close_after_stop: bool,
    close_intent: Option<CloseIntent>,
}

impl NativeQuery {
    pub(crate) fn display_sql(&self) -> &str {
        &self.display_sql
    }

    pub(crate) fn with_display_sql(mut self, display_sql: String) -> Self {
        self.display_sql = display_sql;
        self
    }

    pub(crate) fn editor_tab(&self) -> u32 {
        self.tab
    }

    pub fn new(generation: u32, tab: u32, sql: String) -> Self {
        Self {
            generation,
            tab,
            display_sql: sql.clone(),
            sql,
            stop_requested: false,
            close_after_stop: false,
            close_intent: None,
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

    pub(crate) fn can_request_context_close(&self, id: u32) -> bool {
        let Some(tab) = self.tabs.get(id) else {
            return false;
        };
        match tab.kind {
            TabKind::Query => {
                let host_default = self.desktop.native_query_database_context();
                let target = self
                    .query_database_targets
                    .get(&id)
                    .or_else(|| host_default.as_ref().map(|ctx| &ctx.current));
                (self.query_tab_draft_is_pristine(id)
                    || self.query_has_saved_baseline(id)
                    || self.unsaved_query(id))
                    && !target.is_some_and(|db| self.desktop.native_query_transaction_open(id, db))
            }
            TabKind::Table if self.tabs.selected().is_some_and(|tab| tab.id == id) => {
                !self.grid.editing && self.grid.dirty_cells() == 0 && self.commit_loading.is_none()
            }
            TabKind::Table => !self.table_drafts.contains(id),
            TabKind::Object => true,
        }
    }

    pub(crate) fn maybe_confirm_tab_close(
        &mut self,
        id: u32,
        return_focus: Option<String>,
    ) -> bool {
        self.ask_before_closing_running_query(id, CloseTarget::Tabs(vec![id]), return_focus.clone())
            || self.ask_before_discard(CloseTarget::Tabs(vec![id]), return_focus)
            || self.ask_before_closing_create_table(id)
    }

    /// A create-table tab with draft content asks before its draft is lost —
    /// the same guard the editor's own Cancel button applies. A pending
    /// request owns the close (one decision at a time, like the unsaved
    /// queries), so repeats defer instead of falling through to a force close.
    fn ask_before_closing_create_table(&mut self, id: u32) -> bool {
        if self.create_table.tab != Some(id) {
            return false;
        }
        if self.create_table.confirm.is_open() {
            return true;
        }
        if !crate::native_create_table::tab_draft_has_content(self, id) {
            return false;
        }
        crate::native_create_table::open_discard_confirmation(&mut self.create_table.confirm);
        true
    }

    pub(crate) fn ask_before_closing_tab_batch(&mut self, running: u32, targets: Vec<u32>) {
        self.ask_before_closing_running_query(running, CloseTarget::Tabs(targets), None);
    }

    pub(crate) fn request_main_window_close(&mut self, tx: &mut Tx) {
        if self.native_close_request(tx) == rune::CloseResponse::Close {
            tx.close_window();
        }
    }

    pub(crate) fn native_close_request(&mut self, _: &mut Tx) -> rune::CloseResponse {
        if self.unsaved_close_active() {
            return rune::CloseResponse::Defer;
        }
        let Some(tab) = self.native_query.as_ref().map(|query| query.tab) else {
            return if self.ask_before_discard(CloseTarget::Window, None) {
                rune::CloseResponse::Defer
            } else {
                rune::CloseResponse::Close
            };
        };
        self.ask_before_closing_running_query(tab, CloseTarget::Window, None);
        rune::CloseResponse::Defer
    }

    pub(crate) fn running_close_targets_window(&self) -> bool {
        self.native_query
            .as_ref()
            .and_then(|query| query.close_intent.as_ref())
            .is_some_and(|intent| matches!(intent.target, CloseTarget::Window))
    }

    fn ask_before_closing_running_query(
        &mut self,
        id: u32,
        target: CloseTarget,
        return_focus: Option<String>,
    ) -> bool {
        let unsaved_tabs = match &target {
            CloseTarget::Window => Vec::new(),
            CloseTarget::Tabs(ids) => ids
                .iter()
                .copied()
                .filter(|id| self.unsaved_query(*id))
                .collect(),
        };
        let Some(query) = self.native_query.as_mut().filter(|q| q.tab == id) else {
            return false;
        };
        if self.running_close_request.is_none() && !query.close_after_stop {
            let title = self
                .tabs
                .get(id)
                .map(|tab| tab.title.clone())
                .unwrap_or_default();
            query.close_intent = Some(CloseIntent {
                target,
                unsaved_tabs,
                workspace: self.query_editor_tabs.tab_session.clone(),
                connection: self.desktop_connection.clone(),
                session_generation: self.navigator_value_search_session_generation,
            });
            let request = RunningExecutionCloseRequest {
                panel_id: query.tab.to_string(),
                title,
                pane_id: query.generation.to_string(),
                sql: query.sql.clone(),
                running_panes: 1,
                return_focus,
            };
            self.ask_running_execution_close(request);
        }
        true
    }

    pub(crate) fn discard_running_close_intent(&mut self, request: &RunningExecutionCloseRequest) {
        if let Some(query) = self.native_query.as_mut().filter(|query| {
            request.panel_id == query.tab.to_string()
                && request.pane_id == query.generation.to_string()
        }) {
            query.close_intent = None;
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
        if self
            .native_query
            .as_ref()
            .is_some_and(|query| query.generation == generation)
        {
            self.retire_query_read_only_flight();
        }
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
            let window = query
                .close_intent
                .take()
                .is_some_and(|intent| matches!(intent.target, CloseTarget::Window));
            if window {
                self.shell_feedback.stop_failed();
            } else {
                let editor = query.tab;
                self.editor_result_notice(editor, "Unable to request a stop for this query.");
            }
        }
    }

    pub(crate) fn note_query_stop_rejected(&mut self, generation: u32) {
        if let Some(query) = self
            .native_query
            .as_mut()
            .filter(|q| q.generation == generation)
        {
            query.stop_requested = false;
            // A previously requested manual stop can fail while the user is
            // still reading the close confirmation. Keep that unconfirmed
            // target so accepting the dialog can request the stop again.
            let window = std::mem::take(&mut query.close_after_stop)
                && query
                    .close_intent
                    .take()
                    .is_some_and(|intent| matches!(intent.target, CloseTarget::Window));
            if window {
                self.shell_feedback.stop_failed();
            } else {
                let editor = query.tab;
                self.editor_result_notice(editor, "The database did not accept the query stop.");
            }
        }
    }

    pub(crate) fn expire_running_close_copy(&mut self, now: f64) -> bool {
        if self
            .running_close_sql_copied_until
            .is_some_and(|deadline| deadline <= now)
        {
            self.running_close_sql_copied_until = None;
            return true;
        }
        false
    }

    pub(crate) fn finish_running_query_in_window(&mut self, generation: u32, tx: &mut Tx) {
        let focus_owner = self.workspace_focus_owner(tx);
        if self.finish_running_query(generation, true) {
            tx.close_window();
            return;
        }
        if self.active == Section::Workspace
            && self.connect_loading.is_none()
            && focus_owner.is_some_and(|id| !self.tabs.get(id).is_some())
        {
            let ring = tx.focus_visible();
            crate::views::focus_after_tab_close(self, tx, ring);
        }
    }

    fn workspace_focus_owner(&self, tx: &Tx) -> Option<u32> {
        if self.active != Section::Workspace || self.native_kv.is_some() {
            return None;
        }
        let key = tx.focused()?;
        if let Some(id) = key
            .strip_prefix("tab-close-")
            .or_else(|| key.strip_prefix("tab-"))
        {
            return id
                .parse()
                .ok()
                .filter(|id| self.tabs.tabs().iter().any(|tab| tab.id == *id));
        }
        if key == "result-data-grid-scroll" || crate::sql_editor::query_canvas_focused(tx) {
            return self.tabs.selected_query().map(|tab| tab.id);
        }
        None
    }

    pub(crate) fn finish_running_query(&mut self, generation: u32, terminal: bool) -> bool {
        let Some(current) = self
            .native_query
            .as_ref()
            .filter(|query| query.generation == generation)
        else {
            return false;
        };
        // The host sends QueryTerminal before the result delivery. Keep the
        // exact editor owner until that delivery so query failures can be
        // attributed to a pinned transaction; a confirmed close still settles
        // immediately at the terminal receipt.
        if terminal && !current.close_after_stop {
            return false;
        }
        let Some(query) = self.native_query.take() else {
            return false;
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
                if self.query_loading == Some(generation) {
                    self.query_loading = None;
                }
                if let Some(intent) = query.close_intent.filter(|intent| intent.is_current(self)) {
                    if self.query_generation == generation {
                        self.next_query_generation();
                    }
                    match intent.target {
                        CloseTarget::Tabs(targets) => self.complete_running_tab_close(
                            query.tab,
                            targets,
                            &intent.unsaved_tabs,
                        ),
                        CloseTarget::Window => {
                            return !self.ask_before_discard(CloseTarget::Window, None)
                        }
                    }
                }
            } else if query
                .close_intent
                .is_some_and(|intent| matches!(intent.target, CloseTarget::Window))
            {
                self.shell_feedback.stop_failed();
            } else {
                self.editor_result_notice(
                    query.tab,
                    "Unable to confirm the query stopped. The tab is still open.",
                );
            }
        }
        false
    }

    fn complete_running_tab_close(&mut self, running: u32, targets: Vec<u32>, unsaved: &[u32]) {
        // Revalidate the original targets before changing selection. New
        // tabs and text edited while the stop was in flight must survive.
        let clean: Vec<_> = targets
            .into_iter()
            .filter(|id| {
                *id == running
                    || (self.can_request_context_close(*id)
                        && (unsaved.contains(id) || !self.unsaved_query(*id)))
            })
            .collect();
        if self.ask_before_discard(CloseTarget::Tabs(clean.clone()), None) {
            return;
        }
        let route = self.active;
        for id in clean {
            self.close_tab_now(id);
        }
        self.active = route;
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod focus_tests;
