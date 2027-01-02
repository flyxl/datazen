use datazen_ui::{app_key, app_poll, test_support::*};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    TablePage, WorkspaceApi,
};
use rune::{Key, KeyEvent, Mods, TextEdit};
use std::{cell::RefCell, rc::Rc};

fn connected() -> Runtime<AppState> {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    rt.frame(0.0);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

fn stage(state: &mut AppState, name: &str) {
    state.table.active.grid.select(0, 1);
    state.table.active.grid.begin_edit();
    state.table.active.grid.editor = TextEdit::new(name.to_owned());
    state.commit_grid_edit();
    assert_eq!(state.table.active.grid.dirty_cells(), 1);
}

#[test]
fn same_title_pages_keep_their_own_edits_through_repeated_tab_clicks() {
    let mut rt = connected();
    let a = rt.state.open_table_tab("customers").unwrap();
    stage(&mut rt.state, "first");
    let query = rt.state.open_query_tab("SQL").unwrap();
    let b = rt.state.open_table_tab("customers").unwrap();
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "customer-0");
    stage(&mut rt.state, "second");
    for (id, expected) in [(a, "first"), (b, "second"), (a, "first")] {
        click(&mut rt, &format!("tab-{query}"));
        click(&mut rt, &format!("tab-{id}"));
        assert_eq!(rt.state.table.active.grid.cell(0, 1), expected);
        assert_eq!(rt.state.table.active.grid.dirty_cells(), 1);
        assert_eq!(rt.state.table.active.grid.focus(), (0, 1));
    }
    rt.state.commit_staged_edits();
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "first");
    assert!(rt.state.select_tab(b));
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "second");
    rt.state.rollback_staged_edits();
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "first");
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
}

#[test]
fn active_input_and_page_survive_switching_and_closing_drops_only_that_draft() {
    let mut rt = connected();
    let id = rt.state.open_table_tab("customers").unwrap();
    rt.state.table.active.table_page = 1;
    assert!(rt.state.show_table("customers"));
    let before = rt.state.table.active.grid.cell(0, 1);
    rt.state.table.active.grid.select(0, 1);
    rt.state.table.active.grid.begin_edit();
    rt.state.table.active.grid.editor = TextEdit::new("editing");
    let other = rt.state.open_table_tab("catalog").unwrap();
    stage(&mut rt.state, "catalog draft");
    assert!(rt.state.select_tab(id));
    assert_eq!(rt.state.table.active.table_page, 1);
    assert!(rt.state.table.active.grid.is_editing());
    assert_eq!(rt.state.table.active.grid.editor.text, "editing");
    rt.state.commit_grid_edit();
    assert!(rt.state.select_tab(other));
    assert!(rt.state.close_tab(id));
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "catalog draft");
    rt.state.open_table_tab("customers").unwrap();
    rt.state.table.active.table_page = 1;
    assert!(rt.state.show_table("customers"));
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
    assert_eq!(rt.state.table.active.grid.cell(0, 1), before);
}

#[test]
fn commit_receipts_follow_the_original_table_even_when_it_is_in_the_background() {
    for restored in [false, true] {
        for success in [false, true] {
            let mut rt = connected();
            let a = rt.state.open_table_tab("customers").unwrap();
            stage(&mut rt.state, "pending");
            let generation = rt.state.table.read_generation;
            rt.state.table.commit_loading = Some(generation);
            let b = rt.state.open_table_tab("orders").unwrap();
            if restored {
                assert!(rt.state.select_tab(a));
            }
            rt.state.deliver_host_job(AdapterDelivery::CommitCount {
                generation,
                count: if success { Ok(1) } else { Err("failed".into()) },
            });
            assert!(rt.state.table.commit_loading.is_none());
            if !restored {
                assert_eq!(rt.state.tabs.selected().unwrap().id, b);
                assert_eq!(rt.state.table.active.grid.cell(0, 1), "order-0");
                assert!(rt.state.select_tab(a));
            }
            assert_eq!(rt.state.table.active.grid.dirty_cells(), u32::from(!success));
            if !success {
                assert_eq!(rt.state.table.active.grid.cell(0, 1), "pending");
            }
        }
    }
}

#[test]
fn closing_background_sql_can_cancel_escape_or_discard_without_changing_the_foreground() {
    let mut rt = connected();
    let a = rt.state.open_query_tab("same").unwrap();
    rt.state.query.active_editor.sql.insert("select 1");
    let b = rt.state.open_query_tab("same").unwrap();
    rt.state.query.active_editor.sql.insert("select 2");
    for action in ["escape", "unsaved-query-cancel", "unsaved-query-discard"] {
        click(&mut rt, &format!("tab-close-{a}"));
        assert!(rt.find("unsaved-query-dialog").is_some());
        if action == "escape" {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.settle_all();
            rt.frame(0.0);
        } else {
            click(&mut rt, action);
        }
        assert!(rt.find("unsaved-query-dialog").is_none());
        assert_eq!(rt.state.tabs.selected().unwrap().id, b);
        assert_eq!(rt.state.query.active_editor.sql.doc(), "select 2");
        if action != "unsaved-query-discard" {
            assert!(rt.state.select_tab(a));
            assert_eq!(rt.state.query.active_editor.sql.doc(), "select 1");
            assert!(rt.state.select_tab(b));
        }
    }
    assert_eq!(rt.state.tabs.tabs().len(), 1);
}

#[test]
fn file_cancel_and_existing_destination_leave_the_exact_sql_retryable() {
    let mut rt = connected();
    let id = rt.state.open_query_tab("local").unwrap();
    let sql = "  SELECT '测试';\n";
    rt.state.query.active_editor.sql.insert(sql);
    click(&mut rt, &format!("tab-close-{id}"));
    click(&mut rt, "unsaved-query-save");
    rt.resolve_file_dialog(None).unwrap();
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    let dir = std::env::temp_dir().join(format!("datazen-close-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("existing.sql");
    std::fs::write(&file, "original").unwrap();
    click(&mut rt, "unsaved-query-save");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    rt.frame(0.0);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "original");
    assert!(rt.find("unsaved-query-error").is_some());
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    click(&mut rt, "unsaved-query-save");
    rt.resolve_file_dialog(Some(dir.join("draft"))).unwrap();
    rt.frame(0.0);
    assert!(rt.state.tabs.tabs().is_empty());
    assert_eq!(std::fs::read_to_string(dir.join("draft.sql")).unwrap(), sql);
    std::fs::remove_dir_all(dir).unwrap();
}

#[derive(Default)]
struct Jobs {
    saves: Vec<(u64, String)>,
    receipts: Vec<AdapterDelivery>,
}

struct Host(Rc<RefCell<Jobs>>);

datazen_ui_api::default_desktop_ports!(Host, except SqlWorkspacePort);

impl datazen_ui_api::ports::ConnectionPort for Host {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for Host {
    fn supports_history_sql_export(&self) -> bool {
        true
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
        Err("unused".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused".into())
    }
}

impl DesktopAdapter for Host {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if matches!(job, AdapterJob::ReadTable { .. }) {
            return true;
        }
        if let AdapterJob::SaveHistorySql {
            export_id, body, ..
        } = job
        {
            self.0.borrow_mut().saves.push((export_id, body));
            true
        } else {
            false
        }
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        std::mem::take(&mut self.0.borrow_mut().receipts)
    }
}

#[test]
fn native_save_waits_for_exact_success_and_does_not_discard_later_edits() {
    let mut rt = connected();
    let jobs = Rc::new(RefCell::new(Jobs::default()));
    rt.state.desktop = Box::new(Host(jobs.clone()));
    let id = rt.state.open_query_tab("query").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 1");
    click(&mut rt, &format!("tab-close-{id}"));
    for attempt in 0..3 {
        click(&mut rt, "unsaved-query-save");
        rt.resolve_file_dialog(Some("draft.sql".into())).unwrap();
        rt.frame(0.0);
        let (token, body) = jobs.borrow().saves[attempt].clone();
        assert_eq!(body, rt.state.query.active_editor.sql.doc());
        assert_eq!(rt.state.tabs.selected().unwrap().id, id);
        if attempt == 1 {
            rt.state.query.active_editor.sql.insert(" + 2");
        }
        let deliver = |rt: &mut Runtime<AppState>, export_id, result| {
            jobs.borrow_mut()
                .receipts
                .push(AdapterDelivery::HistorySqlSaved { export_id, result });
            rt.update(|s, tx| {
                app_poll(s, 0.0, tx);
            });
            rt.frame(0.0);
        };
        deliver(&mut rt, token - 1, Ok(()));
        assert_eq!(rt.state.tabs.selected().unwrap().id, id);
        deliver(
            &mut rt,
            token,
            if attempt == 0 {
                Err("write error".into())
            } else {
                Ok(())
            },
        );
        if attempt < 2 {
            assert_eq!(rt.state.tabs.selected().unwrap().id, id);
        }
    }
    assert!(rt.state.tabs.tabs().is_empty());
}

#[test]
fn filtered_draft_commits_to_the_original_record_after_switching_tables() {
    let mut rt = connected();
    let table = rt.state.open_table_tab("customers").unwrap();
    rt.state.table.active.filter_column = 1;
    rt.state.table.active.filter_editor = TextEdit::new("customer-7");
    rt.state.apply_filter();
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "customer-7");
    stage(&mut rt.state, "updated");
    rt.state.open_table_tab("catalog").unwrap();
    stage(&mut rt.state, "catalog draft");
    assert!(rt.state.select_tab(table));
    assert_eq!(rt.state.table.active.filter_editor.text, "customer-7");
    assert_eq!(rt.state.table.active.filter_column, 1);
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "updated");
    rt.state.commit_staged_edits();
    rt.state.open_table_tab("customers").unwrap();
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "customer-0");
    assert_eq!(rt.state.table.active.grid.cell(7, 1), "updated");
    rt.state.open_table_tab("catalog").unwrap();
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "c1-0");
}

#[test]
fn close_all_waits_for_each_dirty_query_and_cancellation_keeps_every_tab() {
    let mut rt = connected();
    let a = rt.state.open_query_tab("same").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 1");
    rt.state.open_query_tab("empty").unwrap();
    let b = rt.state.open_query_tab("same").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 2");
    for last_action in ["unsaved-query-cancel", "unsaved-query-discard"] {
        rt.frame(0.0);
        let (x, y) = rt.find(&format!("tab-{a}")).unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        click(&mut rt, "connection-tab-context-item4");
        click(&mut rt, "unsaved-query-discard");
        assert_eq!(rt.state.tabs.tabs().len(), 3);
        click(&mut rt, last_action);
        if last_action == "unsaved-query-cancel" {
            assert_eq!(rt.state.tabs.tabs().len(), 3);
            assert!(rt.state.select_tab(a));
            assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 1");
            assert!(rt.state.select_tab(b));
            assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 2");
        }
    }
    assert!(rt.state.tabs.tabs().is_empty());
}

#[test]
fn switching_while_the_post_commit_read_is_pending_cannot_resurrect_committed_edits() {
    let mut rt = connected();
    let id = rt.state.open_table_tab("customers").unwrap();
    stage(&mut rt.state, "committed");
    rt.state.desktop = Box::new(Host(Rc::default()));
    let generation = rt.state.table.read_generation;
    rt.state.table.commit_loading = Some(generation);
    rt.state.deliver_host_job(AdapterDelivery::CommitCount {
        generation,
        count: Ok(1),
    });
    let old_read = rt.state.table.table_loading.unwrap();
    rt.state.open_query_tab("new").unwrap();
    assert!(rt.state.select_tab(id));
    assert_ne!(rt.state.table.table_loading.unwrap(), old_read);
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
}
