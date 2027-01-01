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
