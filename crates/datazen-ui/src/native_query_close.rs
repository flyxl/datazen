//! Bind close confirmation and precise host cancellation to one running query.
use crate::{state_def::AppState, views::RunningExecutionCloseRequest};

pub(crate) struct NativeQuery {
    pub generation: u32,
    tab: u32,
    sql: String,
    stop_requested: bool,
    close_after_stop: bool,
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
        }
    }
}

impl AppState {
    pub(crate) fn native_query_selected(&self) -> bool {
        self.native_query
            .as_ref()
            .is_some_and(|query| self.tabs.selected().is_some_and(|tab| tab.id == query.tab))
    }

    pub(crate) fn maybe_confirm_running_tab_close(&mut self, id: u32, return_focus: Option<String>) -> bool {
        let Some(query) = self.native_query.as_ref().filter(|q| q.tab == id) else {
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
            self.ask_running_execution_close(RunningExecutionCloseRequest {
                panel_id: query.tab.to_string(),
                title,
                pane_id: query.generation.to_string(),
                sql: query.sql.clone(),
                running_panes: 1,
                return_focus,
            });
        }
        true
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
        if self.native_query.as_ref().is_some_and(|query| query.generation == generation) {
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
            self.query_action_notice("The database did not accept the query stop.");
        }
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
        }
        if query.close_after_stop {
            if terminal {
                self.next_query_generation();
                self.query_loading = None;
                self.close_tab_now(query.tab);
            } else {
                self.query_action_notice(
                    "Unable to confirm the query stopped. The tab is still open.",
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Section;
    use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TabKind, TablePage};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    struct NeverStop;
    impl DesktopAdapter for NeverStop {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> { Ok(vec![]) }
        fn read_table_page(&mut self, _: &str, _: u32, _: u32,
            _: Option<&ColumnSort>, _: Option<&ColumnFilter>) -> Result<TablePage, String> {
            panic!("declining close cannot read a table")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("declining close cannot write cells")
        }
        fn request_native_query_stop(&mut self, generation: u32) -> bool {
            panic!("declining the prompt must not cancel generation {generation}")
        }
    }

    #[test]
    fn mounted_running_tab_dismissals_restore_its_own_close_button_without_stopping() {
        fn press(rt: &mut Runtime<AppState>, key: Key) {
            rt.key(KeyEvent { key, mods: Mods::default() });
            rt.settle_all(); rt.frame(0.0);
        }
        fn click(rt: &mut Runtime<AppState>, key: &str) {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y); rt.pointer_up(x, y);
            rt.settle_all(); rt.frame(0.0);
        }
        fn focused(rt: &Runtime<AppState>, key: &str) -> bool {
            rt.elements().iter().any(|e| e.focused && !e.exiting && e.key.as_deref() == Some(key))
        }
        for (system_dark, size) in [(false, (1440.0, 900.0)), (true, (960.0, 640.0))] {
            let mut s = AppState::default();
            s.active = Section::Workspace;
            s.desktop_connection = Some("fixture".into());
            s.desktop_connections = Some(vec![ConnectionProfile {
                id: "fixture".into(), name: "Fixture".into(), engine: "sqlite".into(), host: None,
            }]);
            let sibling = s.tabs.open(TabKind::Query, "Sibling").unwrap();
            let running = s.tabs.open(TabKind::Query, "Running").unwrap();
            s.desktop = Box::new(NeverStop);
            let generation = 4;
            s.query_loading = Some(generation);
            s.native_query = Some(NativeQuery::new(generation, running, "SELECT 1".into()));
            let mut rt = Runtime::new(s, crate::view, size, Env { system_dark, scale: 1.0 });
            rt.frame(0.0);
            let opener = format!("tab-close-{running}");
            // First use the actual pointer entry; subsequent asks use the same
            // now-focused control via Return, not direct state injection.
            click(&mut rt, &opener);
            for dismiss in ["escape", "footer", "header"] {
                assert!(rt.find("running-close-dialog").is_some());
                assert_eq!(rt.state.running_close_request.as_ref().unwrap().pane_id, "4");
                match dismiss {
                    "escape" => press(&mut rt, Key::Escape),
                    "footer" => {
                        for _ in 0..16 {
                            if focused(&rt, "confirm-dialog-cancel") { break; }
                            press(&mut rt, Key::Tab);
                        }
                        assert!(focused(&rt, "confirm-dialog-cancel"));
                        press(&mut rt, Key::Enter);
                    }
                    _ => click(&mut rt, "running-close-dialog-close"),
                }
                assert!(rt.state.running_close_request.is_none());
                assert!(focused(&rt, &opener), "{dismiss} must return to the invoking close button");
                assert!(rt.state.tabs.tabs().iter().any(|tab| tab.id == sibling));
                assert!(rt.state.tabs.tabs().iter().any(|tab| tab.id == running));
                assert_eq!(rt.state.query_loading, Some(generation));
                assert_eq!(rt.state.native_query.as_ref().unwrap().generation, generation);
                if dismiss != "header" { press(&mut rt, Key::Enter); }
            }
        }
    }
}
