//! Mount the application with an in-memory host and observe the requests sent
//! by Settings. UI state, event routing and asynchronous delivery use the app.
use std::{cell::RefCell, rc::Rc};

use datazen_ui::{start_shared_app_state, AppState};
use datazen_ui_api::native_query_retention as query;
use datazen_ui_api::{
    native_combined_retention as cleanup, native_legacy_snippets as snippets, ColumnFilter,
    ColumnSort, ConnectionProfile, DesktopAdapter, Snippet, TablePage,
};
use rune::{Env, Runtime};

#[derive(Default)]
pub struct Probe {
    pub query_requests: Vec<(query::Owner, query::Request)>,
    pub query_reply: Option<query::Delivery>,
    pub reject_cancels: bool,
    pub cleanup_requests: Vec<cleanup::Request>,
    pub cleanup_error: Option<cleanup::Error>,
    pub snippets: Vec<Snippet>,
    pub writes: Vec<snippets::Request>,
}

struct Host {
    probe: Rc<RefCell<Probe>>,
    cleanup_reply: Option<cleanup::Delivery>,
    snippet_reply: Option<snippets::Delivery>,
}

datazen_ui_api::default_desktop_ports!(Host, except ApplicationPort, SqlWorkspacePort, WorkflowPort);

impl datazen_ui_api::ports::ApplicationPort for Host {
    fn supports_native_combined_retention(&self) -> bool {
        true
    }

    fn begin_native_combined_retention(
        &mut self,
        owner: cleanup::Owner,
        request: cleanup::Request,
    ) -> Result<(), cleanup::Error> {
        use cleanup::{Choice, Nonce, Outcome, Request, ScopeResult};
        let mut p = self.probe.borrow_mut();
        let nonce = Nonce::from_host_bytes([7; 16]);
        let result = match &request {
            Request::Review { choice } => Ok(Outcome::Reviewed {
                nonce: Some(nonce),
                cutoff_utc: matches!(choice, Choice::Days(_))
                    .then(|| "2026-01-01T00:00:00Z".to_owned()),
                query_count: 3,
                workflow_count: 5,
            }),
            Request::Confirm { nonce: received } => {
                assert_eq!(received, &nonce);
                match p.cleanup_error {
                    Some(error) => Err(error),
                    None => Ok(Outcome::Completed {
                        query: ScopeResult::Committed(3),
                        workflow: ScopeResult::Committed(5),
                    }),
                }
            }
            Request::Cancel { .. } => Ok(Outcome::Canceled),
        };
        p.cleanup_requests.push(request);
        assert!(self
            .cleanup_reply
            .replace(cleanup::Delivery { owner, result })
            .is_none());
        Ok(())
    }

    fn poll_native_combined_retention(&mut self) -> Option<cleanup::Delivery> {
        self.cleanup_reply.take()
    }
}

impl datazen_ui_api::ports::ConnectionPort for Host {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for Host {
    fn supports_native_query_retention(&self) -> bool {
        true
    }

    fn begin_native_query_retention(
        &mut self,
        owner: query::Owner,
        request: query::Request,
    ) -> Result<(), query::Error> {
        assert_eq!(owner.surface, query::Surface::Settings);
        let mut p = self.probe.borrow_mut();
        let reject = p.reject_cancels && matches!(request, query::Request::Cancel { .. });
        p.query_requests.push((owner, request));
        if reject {
            return Err(query::Error::Busy);
        }
        Ok(())
    }

    fn poll_native_query_retention(&mut self, surface: query::Surface) -> Option<query::Delivery> {
        self.probe
            .borrow_mut()
            .query_reply
            .take_if(|d| d.owner.surface == surface)
    }

    fn supports_native_legacy_snippets(&self) -> bool {
        true
    }

    fn snippets(&self) -> Result<Vec<Snippet>, String> {
        Ok(self.probe.borrow().snippets.clone())
    }

    fn begin_native_legacy_snippets(
        &mut self,
        owner: snippets::Owner,
        request: snippets::Request,
    ) -> Result<(), snippets::Error> {
        use snippets::{Delivery, Error, Outcome, Request};
        request.validate()?;
        let mut p = self.probe.borrow_mut();
        let rows = &mut p.snippets;
        match &request {
            Request::AddSettings { prefix, sql, .. } => {
                rows.push(Snippet {
                    name: prefix.clone(),
                    sql: sql.clone(),
                    metadata: None,
                });
            }
            Request::EditSettings {
                expected,
                prefix,
                sql,
                ..
            } => {
                let row = rows
                    .iter_mut()
                    .find(|s| **s == *expected)
                    .ok_or(Error::Stale)?;
                row.name.clone_from(prefix);
                row.sql.clone_from(sql);
            }
            Request::Delete { expected } => {
                let index = rows
                    .iter()
                    .position(|s| s == expected)
                    .ok_or(Error::Stale)?;
                rows.remove(index);
            }
            _ => panic!("unexpected snippet request {request:?}"),
        }
        let result = Ok(Outcome::Applied(rows.clone()));
        p.writes.push(request);
        assert!(self
            .snippet_reply
            .replace(Delivery { owner, result })
            .is_none());
        Ok(())
    }

    fn poll_native_legacy_snippets(&mut self) -> Option<snippets::Delivery> {
        self.snippet_reply.take()
    }
}

impl datazen_ui_api::ports::TablePort for Host {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("settings must not read a table")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("settings must not commit table edits")
    }
}

impl datazen_ui_api::ports::WorkflowPort for Host {
    fn supports_native_workflow_retention(&self) -> bool {
        true
    }
}

impl DesktopAdapter for Host {}

pub fn mount(section: &str, snippets: Vec<Snippet>) -> (Runtime<AppState>, Rc<RefCell<Probe>>) {
    let probe = Rc::new(RefCell::new(Probe {
        snippets,
        ..Probe::default()
    }));
    let host = Host {
        probe: probe.clone(),
        cleanup_reply: None,
        snippet_reply: None,
    };
    let mut state = start_shared_app_state(Some(Box::new(host)));
    state.open_settings(Some(section));
    let mut rt = Runtime::new(
        state,
        datazen_ui::view,
        (1440.0, 2200.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.poll = Some(datazen_ui::app_poll);
    settle(&mut rt);
    (rt, probe)
}

pub fn has(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

pub fn text_of(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("missing text for {key}"))
}

pub fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

pub fn press(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out and pressable"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

pub fn replace(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    press(rt, key);
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('a'),
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    });
    rt.frame(0.0);
    rt.paste(text);
    settle(rt);
}
