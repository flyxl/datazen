use super::*;
use datazen_ui_api::{
    native_saved_delete::Delivery, ColumnFilter, ColumnSort, ConnectionProfile, TablePage,
};
use rune::{Env, Runtime};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Probe {
    receipt: Option<Delivery>,
    confirms: Vec<String>,
    cancels: usize,
    fail: bool,
    next_inventory: Option<Vec<ConnectionProfile>>,
}

struct Port(Rc<RefCell<Probe>>);
datazen_ui_api::default_desktop_ports!(Port);

impl datazen_ui_api::ports::ConnectionPort for Port {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(self
            .0
            .borrow_mut()
            .next_inventory
            .take()
            .expect("only the explicitly requested synthetic reload may list profiles"))
    }

    fn supports_native_saved_delete(&self) -> bool {
        true
    }

    fn begin_native_saved_delete(&mut self, request: Request) -> Result<(), Outcome> {
        let mut probe = self.0.borrow_mut();
        let owner = request.owner();
        let outcome = match request {
            Request::Prepare {
                id, expected_name, ..
            } => Outcome::Prompt {
                id,
                name: expected_name,
            },
            Request::PrepareConnected { .. } | Request::ConfirmConnected { .. } => {
                panic!("not a live fixture")
            }
            Request::Confirm { id, .. } => {
                probe.confirms.push(id.clone());
                if probe.fail {
                    Outcome::Failed("synthetic store failure".into())
                } else {
                    Outcome::Removed { id }
                }
            }
        };
        probe.receipt = Some(Delivery { owner, outcome });
        Ok(())
    }

    fn poll_native_saved_delete(&mut self) -> Option<Delivery> {
        self.0.borrow_mut().receipt.take()
    }

    fn cancel_native_saved_delete(&mut self, _: Owner) {
        self.0.borrow_mut().cancels += 1;
    }
}

impl datazen_ui_api::ports::TablePort for Port {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("must not read a table")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("must not write a table")
    }
}

impl DesktopAdapter for Port {}

fn render(rt: &mut Runtime<AppState>) {
    for _ in 0..4 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    render(rt);
}

#[test]
fn mounted_saved_delete_requires_current_confirmation_and_actual_success_receipt() {
    for scenario in ["cancel", "owner-changed", "failed", "removed", "reloaded"] {
        let mut app = AppState::default();
        app.desktop_connections = Some(
            ["decoy", "target"]
                .map(|id| ConnectionProfile {
                    id: id.into(),
                    name: "Same name".into(),
                    engine: "sqlite".into(),
                    host: None,
                })
                .into_iter()
                .collect(),
        );
        let mut rt = Runtime::new(
            app,
            crate::view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        render(&mut rt);
        let probe = Rc::new(RefCell::new(Probe {
            fail: scenario == "failed",
            ..Default::default()
        }));
        rt.state.desktop = Box::new(Port(probe.clone()));
        render(&mut rt);
        let (x, y) = rt.find("nav-conn-target").expect("mounted saved target");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.settle_all();
        render(&mut rt);
        press(&mut rt, "navigator-connection-context-item0");
        assert!(tick(&mut rt.state));
        render(&mut rt);
        assert!(rt.find("navigator-delete-saved-confirm").is_some());
        assert!(probe.borrow().confirms.is_empty());
        match scenario {
            "cancel" => press(&mut rt, "navigator-delete-saved-cancel"),
            "owner-changed" => {
                rt.state.active = Section::Settings;
                assert!(tick(&mut rt.state));
            }
            _ => press(&mut rt, "navigator-delete-saved-confirm"),
        }
        // Before an actual terminal response, neither row can disappear.
        assert_eq!(rt.state.desktop_connections.as_ref().unwrap().len(), 2);
        if scenario == "reloaded" {
            // A newer successful list projection can legitimately contain
            // a replacement with the same literal ID and display name.
            let mut rows = rt.state.desktop_connections.clone().unwrap();
            rows[1].host = Some("synthetic-new-projection".into());
            probe.borrow_mut().next_inventory = Some(rows);
            rt.state.sync_desktop_connections();
        }
        tick(&mut rt.state);
        let rows = rt.state.desktop_connections.as_ref().unwrap();
        assert!(rows.iter().any(|row| row.id == "decoy"));
        assert_eq!(
            rows.iter().any(|row| row.id == "target"),
            scenario != "removed"
        );
        assert_eq!(
            probe
                .borrow()
                .confirms
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice(),
            if matches!(scenario, "removed" | "failed" | "reloaded") {
                &["target"] as &[&str]
            } else {
                &[]
            }
        );
        if scenario == "reloaded" {
            assert_eq!(rows[1].host.as_deref(), Some("synthetic-new-projection"));
        }
        if scenario == "failed" {
            assert_eq!(
                rt.state.desktop_error.as_deref(),
                Some("synthetic store failure")
            );
        }
        if matches!(scenario, "cancel" | "owner-changed") {
            assert_eq!(probe.borrow().cancels, 1);
        }
    }
}
