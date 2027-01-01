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
mod tests {
    use super::*;

    fn tabs_with_running_query() -> (AppState, [u32; 4]) {
        let mut state = AppState::default();
        let tabs = std::array::from_fn(|_| state.open_query_tab("Same title").unwrap());
        state.query_generation = 8;
        state.query_loading = Some(8);
        state.native_query = Some(NativeQuery::new(8, tabs[1], "SELECT 1".into()));
        // Model an accepted stop request independently of the UI confirmation.
        state.native_query.as_mut().unwrap().stop_requested = true;
        (state, tabs)
    }

    fn ids(state: &AppState) -> Vec<u32> {
        state.tabs.tabs().iter().map(|tab| tab.id).collect()
    }

    #[test]
    fn stopping_a_query_does_not_authorize_discarding_its_sql() {
        let (mut state, tabs) = tabs_with_running_query();
        let id = tabs[1];
        assert!(state.select_tab(id));
        state.sql.insert("SELECT 1");
        assert!(!state.close_tab(id));
        assert!(state.running_close_request.is_some());
        assert!(!state.unsaved_close_active());
        state.answer_running_execution_close(true);
        assert!(!state.finish_running_query(8, true));
        assert!(state.unsaved_close_active());
        assert_eq!(state.sql.doc(), "SELECT 1");
    }

    #[test]
    fn cancelling_window_close_keeps_the_exact_running_query_and_tabs() {
        let (mut state, tabs) = tabs_with_running_query();
        state.request_main_window_close(&mut Tx::default());
        assert!(state.running_close_targets_window());
        assert_eq!(
            state
                .running_close_request
                .as_ref()
                .map(|ask| ask.pane_id.as_str()),
            Some("8")
        );
        state.answer_running_execution_close(false);
        assert!(!state.running_close_targets_window());
        assert!(state.native_query_running_in(tabs[1]));
        assert_eq!(ids(&state), tabs);
    }

    #[test]
    fn manual_stop_rejection_preserves_a_window_close_awaiting_confirmation() {
        let (mut state, _) = tabs_with_running_query();
        state.request_main_window_close(&mut Tx::default());
        state.note_query_stop_rejected(8);
        assert!(state.running_close_request.is_some());
        assert!(state.running_close_targets_window());
        assert!(!state.native_query.as_ref().unwrap().stop_requested);
    }

    #[test]
    fn late_stop_rejection_only_notifies_its_parked_editor() {
        let (mut state, tabs) = tabs_with_running_query();
        assert!(state.select_tab(tabs[2]));
        state.results.notice = Some("visible notice".into());
        state.note_query_stop_rejected(8);
        assert_eq!(state.results.notice.as_deref(), Some("visible notice"));
        assert!(state.select_tab(tabs[1]));
        assert_eq!(
            state.results.notice.as_deref(),
            Some("The database did not accept the query stop.")
        );
    }

    #[test]
    fn only_the_exact_confirmed_terminal_releases_a_window_close() {
        for (generation, terminal, expected) in
            [(7, true, false), (8, false, false), (8, true, true)]
        {
            let (mut state, tabs) = tabs_with_running_query();
            state.request_main_window_close(&mut Tx::default());
            state.answer_running_execution_close(true);
            assert_eq!(state.finish_running_query(generation, terminal), expected);
            assert_eq!(ids(&state), tabs);
        }
    }

    #[test]
    fn cancelling_batch_keeps_neighbors_and_a_later_single_close_stays_single() {
        let (mut state, tabs) = tabs_with_running_query();
        state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
        assert_eq!(ids(&state), tabs);
        state.answer_running_execution_close(false);
        assert_eq!(ids(&state), tabs);
        assert!(state.native_query.as_ref().unwrap().close_intent.is_none());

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

    #[test]
    fn pending_connection_switch_survives_a_confirmed_close_receipt() {
        let (mut state, tabs) = tabs_with_running_query();
        state.desktop_connection = Some("first".into());
        state.navigator_value_search_session_generation = Some(3);
        state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
        state.answer_running_execution_close(true);
        state.connect_loading = Some(23);
        state.read_generation = 23;

        state.finish_running_query(8, true);
        assert_eq!(ids(&state), tabs);
        assert_eq!(state.query_generation, 8);
        assert_eq!(state.read_generation, 23);
        assert_eq!(state.connect_loading, Some(23));

        state.deliver_host_job(datazen_ui_api::AdapterDelivery::ConnectionOpened {
            generation: 23,
            id: "second".into(),
            catalog: Ok(datazen_ui_api::Catalog {
                databases: Vec::new(),
            }),
        });
        assert_eq!(state.desktop_connection.as_deref(), Some("second"));
        assert_eq!(state.navigator_value_search_session_generation, Some(23));
    }

    #[test]
    fn old_stop_cannot_close_tabs_after_a_completed_switch_or_reconnect() {
        for next_connection in ["second", "first"] {
            let (mut state, tabs) = tabs_with_running_query();
            state.desktop_connection = Some("first".into());
            state.navigator_value_search_session_generation = Some(3);
            state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
            state.answer_running_execution_close(true);
            state.read_generation = 23;
            state.deliver_host_job(datazen_ui_api::AdapterDelivery::ConnectionOpened {
                generation: 23,
                id: next_connection.into(),
                catalog: Ok(datazen_ui_api::Catalog {
                    databases: Vec::new(),
                }),
            });

            state.finish_running_query(8, true);
            assert_eq!(ids(&state), tabs);
            assert_eq!(state.desktop_connection.as_deref(), Some(next_connection));
            assert_eq!(state.navigator_value_search_session_generation, Some(23));
            assert_eq!(state.read_generation, 23);
        }
    }

    #[test]
    fn terminal_stop_restores_focus_only_when_it_removed_the_focused_tab() {
        for use_tab_focus in [true, false] {
            let (mut state, tabs) = tabs_with_running_query();
            state.select_tab(tabs[1]);
            let mut rt = rune::Runtime::new(
                state,
                crate::app::view,
                (1440.0, 900.0),
                rune::Env::new(false, 1.0),
            );
            rt.frame(0.0);
            let close = format!("tab-close-{}", tabs[1]);
            let old_focus = if use_tab_focus {
                close.as_str()
            } else {
                "theme-toggle-button"
            };
            rt.update(|state, tx| {
                state.close_tab(tabs[1]);
                state.answer_running_execution_close(true);
                tx.focus(old_focus, true);
            });
            rt.frame(0.0);
            let focused = |rt: &rune::Runtime<AppState>| {
                rt.elements()
                    .into_iter()
                    .find(|node| node.focused && !node.exiting)
                    .and_then(|node| node.key)
            };
            assert_eq!(focused(&rt).as_deref(), Some(old_focus));

            rt.update(|state, tx| state.finish_running_query_in_window(8, tx));
            rt.frame(0.0);
            assert!(!ids(&rt.state).contains(&tabs[1]));
            let survivor = format!("tab-{}", tabs[0]);
            let expected = if use_tab_focus {
                survivor.as_str()
            } else {
                old_focus
            };
            assert_eq!(focused(&rt).as_deref(), Some(expected));
        }
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;
    use crate::types::Section;
    use datazen_ui_api::{
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TabKind, TablePage,
    };
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    struct NeverStop;
    datazen_ui_api::default_desktop_ports!(NeverStop, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for NeverStop {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::QueryPort for NeverStop {
        fn request_native_query_stop(&mut self, generation: u32) -> bool {
            panic!("declining the prompt must not cancel generation {generation}")
        }
    }

    impl datazen_ui_api::ports::TablePort for NeverStop {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("declining close cannot read a table")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("declining close cannot write cells")
        }
    }

    impl DesktopAdapter for NeverStop {}

    #[test]
    fn mounted_running_tab_dismissals_restore_its_own_close_button_without_stopping() {
        fn press(rt: &mut Runtime<AppState>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.settle_all();
            rt.frame(0.0);
        }
        fn click(rt: &mut Runtime<AppState>, key: &str) {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.settle_all();
            rt.frame(0.0);
        }
        fn focused(rt: &Runtime<AppState>, key: &str) -> bool {
            rt.elements()
                .iter()
                .any(|e| e.focused && !e.exiting && e.key.as_deref() == Some(key))
        }
        for (system_dark, size) in [(false, (1440.0, 900.0)), (true, (960.0, 640.0))] {
            let mut s = AppState::default();
            s.active = Section::Workspace;
            s.desktop_connection = Some("fixture".into());
            s.desktop_connections = Some(vec![ConnectionProfile {
                id: "fixture".into(),
                name: "Fixture".into(),
                engine: "sqlite".into(),
                host: None,
            }]);
            let sibling = s.tabs.open(TabKind::Query, "Sibling").unwrap();
            let running = s.tabs.open(TabKind::Query, "Running").unwrap();
            s.desktop = Box::new(NeverStop);
            let generation = 4;
            s.query_loading = Some(generation);
            s.native_query = Some(NativeQuery::new(generation, running, "SELECT 1".into()));
            let mut rt = Runtime::new(
                s,
                crate::view,
                size,
                Env {
                    system_dark,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            let opener = format!("tab-close-{running}");
            // First use the actual pointer entry; subsequent asks use the same
            // now-focused control via Return, not direct state injection.
            click(&mut rt, &opener);
            for dismiss in ["escape", "footer", "header"] {
                assert!(rt.find("running-close-dialog").is_some());
                assert_eq!(
                    rt.state.running_close_request.as_ref().unwrap().pane_id,
                    "4"
                );
                match dismiss {
                    "escape" => press(&mut rt, Key::Escape),
                    "footer" => {
                        for _ in 0..16 {
                            if focused(&rt, "confirm-dialog-cancel") {
                                break;
                            }
                            press(&mut rt, Key::Tab);
                        }
                        assert!(focused(&rt, "confirm-dialog-cancel"));
                        press(&mut rt, Key::Enter);
                    }
                    _ => click(&mut rt, "running-close-dialog-close"),
                }
                assert!(rt.state.running_close_request.is_none());
                assert!(
                    focused(&rt, &opener),
                    "{dismiss} must return to the invoking close button"
                );
                assert!(rt.state.tabs.tabs().iter().any(|tab| tab.id == sibling));
                assert!(rt.state.tabs.tabs().iter().any(|tab| tab.id == running));
                assert_eq!(rt.state.query_loading, Some(generation));
                assert_eq!(
                    rt.state.native_query.as_ref().unwrap().generation,
                    generation
                );
                if dismiss != "header" {
                    press(&mut rt, Key::Enter);
                }
            }
        }
    }
}
