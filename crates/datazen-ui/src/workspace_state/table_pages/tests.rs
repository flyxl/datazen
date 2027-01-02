use super::*;
use datazen_ui_api::{
    ports::{ConnectionPort, TablePort},
    ConnectionProfile, DesktopAdapter, TablePage,
};
use rune::{Env, Runtime, TextEdit};
use std::{cell::RefCell, rc::Rc};

const TABLE: &str = "fixture";
const READ_ERROR: &str = "The saved session cannot read this table.";
const WRITE_ERROR: &str = "The saved session rejected the staged write.";

struct TableServer {
    value: String,
    read_error: Option<&'static str>,
    write_error: Option<&'static str>,
    reads: usize,
    writes: Vec<(String, String)>,
}

struct LegacyTablePort(Rc<RefCell<TableServer>>);

datazen_ui_api::default_desktop_ports!(LegacyTablePort);

impl ConnectionPort for LegacyTablePort {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl TablePort for LegacyTablePort {
    fn read_table_page(
        &mut self,
        table: &str,
        page: u32,
        page_size: u32,
        sort: Option<&ColumnSort>,
        filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        let mut server = self.0.borrow_mut();
        server.reads += 1;
        if let Some(error) = server.read_error {
            return Err(error.into());
        }
        assert_eq!(table, TABLE);
        Ok(TablePage {
            table: table.into(),
            columns: vec!["id".into(), "name".into()],
            rows: vec![vec!["1".into(), server.value.clone()]],
            page,
            page_size,
            total_rows: 1,
            sort: sort.cloned(),
            filter: filter.cloned(),
            primary_key: vec!["id".into()],
            read_only: None,
        })
    }

    fn commit_cells(
        &mut self,
        table: &str,
        edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        assert_eq!(table, TABLE);
        let [(row, column, value)] = edits else {
            panic!("expected the active grid edit, got {edits:?}");
        };
        assert_eq!((*row, column.as_str()), (0, "name"));
        let mut server = self.0.borrow_mut();
        server.writes.push((column.clone(), value.clone()));
        if let Some(error) = server.write_error {
            return Err(error.into());
        }
        server.value.clone_from(value);
        Ok(1)
    }
}

impl DesktopAdapter for LegacyTablePort {}

fn hosted() -> (AppState, Rc<RefCell<TableServer>>) {
    let server = Rc::new(RefCell::new(TableServer {
        value: "stored".into(),
        read_error: None,
        write_error: None,
        reads: 0,
        writes: Vec::new(),
    }));
    let mut state = AppState::without_demo_data();
    state.desktop = Box::new(LegacyTablePort(server.clone()));
    state.open_table_tab(TABLE).unwrap();
    assert_eq!(state.table.active.grid.cell(0, 1), "stored");
    (state, server)
}

fn stage(state: &mut AppState, value: &str) {
    state.table.active.grid.select(0, 1);
    state.table.active.grid.begin_edit();
    state.table.active.grid.editor = TextEdit::new(value);
    state.commit_grid_edit();
    assert_eq!(state.table.active.grid.dirty_cells(), 1);
}

#[test]
fn hosted_read_preserves_the_real_error_and_never_borrows_another_grid() {
    let (mut state, server) = hosted();
    server.borrow_mut().read_error = Some(READ_ERROR);
    assert!(!state.show_table(TABLE));
    assert_eq!(state.table.table_read_error.as_deref(), Some(READ_ERROR));
    assert_eq!(state.table.active.grid.cell(0, 1), "stored");
    assert!(!state.table.active.grid.is_editable());

    server.borrow_mut().read_error = Some(DESKTOP_NOT_IMPLEMENTED);
    state.open_table_tab("another").unwrap();
    assert_eq!(
        state.table.table_read_error.as_deref(),
        Some("The table page could not be loaded.")
    );
    assert!(state.table.table_loading.is_none());
    assert!(!state.table.active.grid.has_page());

    server.borrow_mut().read_error = None;
    state.open_table_tab(TABLE).unwrap();
    assert!(state.table.table_read_error.is_none());
    assert!(state.table.active.grid.is_editable());
    assert_eq!(state.table.active.grid.cell(0, 1), "stored");
    assert_eq!(server.borrow().reads, 4);
}

#[test]
fn hosted_missing_write_port_keeps_the_real_draft_without_a_mock_reload() {
    let (mut state, server) = hosted();
    stage(&mut state, "pending");
    server.borrow_mut().write_error = Some(DESKTOP_NOT_IMPLEMENTED);
    state.commit_staged_edits();
    assert_eq!(
        state.table.active.table_commit_error.as_deref(),
        Some("The table write could not be started.")
    );
    assert_eq!(state.table.active.grid.dirty_cells(), 1);
    assert_eq!(state.table.active.grid.cell(0, 1), "pending");
    assert_eq!(server.borrow().value, "stored");
    assert_eq!(server.borrow().reads, 1);
    assert_eq!(
        server.borrow().writes,
        [(String::from("name"), String::from("pending"))]
    );
}

#[test]
fn hosted_synchronous_write_error_and_retry_use_the_actual_grid_banner() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let (state, server) = hosted();
            let mut runtime = Runtime::new(
                state,
                crate::view,
                (1440.0, 900.0),
                Env {
                    system_dark: false,
                    scale: 1.0,
                },
            );
            stage(&mut runtime.state, "retry this value");
            server.borrow_mut().write_error = Some(WRITE_ERROR);
            runtime.state.commit_staged_edits();
            runtime.frame(0.0);
            runtime.settle_all();
            runtime.frame(0.0);
            assert_eq!(
                runtime.state.table.active.table_commit_error.as_deref(),
                Some(WRITE_ERROR)
            );
            assert!(runtime.elements().iter().any(|element| {
                !element.exiting && element.text.as_deref() == Some(WRITE_ERROR)
            }));
            assert!(runtime.find("table-status-pending-hint").is_some());
            assert_eq!(server.borrow().value, "stored");
            assert_eq!(server.borrow().reads, 1);

            server.borrow_mut().write_error = None;
            let (x, y) = runtime.find("table-status-retry").unwrap();
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
            runtime.frame(0.0);
            assert_eq!(server.borrow().value, "retry this value");
            assert_eq!(server.borrow().writes.len(), 2);
            assert_eq!(server.borrow().reads, 2);
            assert!(runtime.state.table.active.table_commit_error.is_none());
            assert_eq!(runtime.state.table.active.grid.dirty_cells(), 0);
            assert_eq!(runtime.state.table.active.grid.cell(0, 1), "retry this value");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn explicit_demo_table_uses_memory_for_rollback_and_commit() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.open_table_tab("customers").unwrap();
    assert_eq!(state.table.active.grid.cell(0, 1), "customer-0");
    stage(&mut state, "demo scratch");
    state.rollback_staged_edits();
    assert_eq!(state.table.active.grid.dirty_cells(), 0);
    assert_eq!(state.table.active.grid.cell(0, 1), "customer-0");
    stage(&mut state, "demo saved");
    state.commit_staged_edits();
    assert_eq!(state.table.active.grid.dirty_cells(), 0);
    assert_eq!(state.table.active.grid.cell(0, 1), "demo saved");
    assert_eq!(
        state
            .workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap()
            .rows[0][1],
        "demo saved"
    );
}
