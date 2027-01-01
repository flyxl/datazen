mod common;
use common::*;
use datazen_ui::test_support::*;
#[allow(unused_imports)]
use datazen_ui::{
    query_selected, sql_editor, type_, view, AppState, Section, Setting, APP_FONTS,
    APP_FONT_FAMILIES, NAVIGATOR_WIDTH_DEFAULT, NAVIGATOR_WIDTH_KEY, NAVIGATOR_WIDTH_MAX,
    NAVIGATOR_WIDTH_MIN, RAIL_WIDTH_COLLAPSED, RAIL_WIDTH_EXPANDED, SIDEBAR_RAIL_WIDTH_KEY,
    TABLE_PAGE_SIZE,
};
#[allow(unused_imports)]
use rune::{Env, Runtime};

#[test]
fn a_save_dialog_that_cannot_show_starts_no_job_and_keeps_first_picker() {
    let (adapter, exports) = PathAskingAdapter::new();
    let mut runtime = runtime();
    runtime.state.desktop = Box::new(adapter);
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-settings").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    runtime.state.set_settings_section("dataBrowsing");
    runtime.settle_all();
    runtime.frame(0.0);
    runtime.state.export_range = rune::TextEdit::new("customers");

    // The first press opens the dialog; a second press while it is open
    // is refused without inventing a destination or consuming the first pick.
    let (x, y) = runtime.find("export-start").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(
        runtime.file_dialog().is_some(),
        "the first press opened a dialog"
    );
    let (x, y) = runtime.find("export-start").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    runtime.frame(0.0);
    assert!(
        exports.borrow().is_empty(),
        "no output path, no adapter call"
    );
    assert_eq!(runtime.state.export_job, None);
    assert!(runtime
        .state
        .export_error
        .as_deref()
        .unwrap()
        .contains("nothing was written"));

    // The still-open first dialog answers later with its picked path.
    runtime
        .resolve_file_dialog(Some("/picked/exports/late.csv".into()))
        .unwrap();
    runtime.frame(0.0);
    assert_eq!(
        exports.borrow()[0].3.as_deref(),
        Some("/picked/exports/late.csv")
    );
}

#[test]
fn browsing_picks_the_import_source() {
    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-settings").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    runtime.state.set_settings_section("dataBrowsing");
    runtime.settle_all();
    runtime.frame(0.0);
    assert!(
        runtime.find("import-browse").is_some(),
        "the browse button is on step 1"
    );

    let (x, y) = runtime.find("import-browse").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    let (kind, _) = runtime
        .file_dialog()
        .expect("the browse asked for an open dialog");
    assert_eq!(kind, rune::FileDialogKind::Open);
    runtime
        .resolve_file_dialog(Some("/imports/dump.csv".into()))
        .unwrap();
    runtime.frame(0.0);
    assert_eq!(
        runtime.state.import_source.text, "/imports/dump.csv",
        "the picked path fills the source input"
    );
}

#[test]
fn a_failed_export_shows_its_error_line_from_the_snapshot() {
    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-settings").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    runtime.state.set_settings_section("dataBrowsing");
    runtime.settle_all();
    runtime.frame(0.0);

    // A range naming no table fails on the third snapshot.
    runtime.state.export_range = rune::TextEdit::new("no-such-table");
    let (x, y) = runtime.find("export-start").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    answer_save_dialog(&mut runtime, Some("/picked/exports/none.csv"));
    runtime.frame(1.0);
    let snapshot = runtime.state.export_snapshot.clone().unwrap();
    assert_eq!(snapshot.status, "running");
    assert_eq!(snapshot.percent, 0);
    assert!(runtime.find("export-progress").is_some());
    assert!(runtime.find("export-log-0").is_some());

    let (x, y) = runtime.find("export-refresh").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert_eq!(runtime.state.export_snapshot.as_ref().unwrap().percent, 50);

    runtime.frame(1.0);
    let (x, y) = runtime.find("export-refresh").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    let snapshot = runtime.state.export_snapshot.clone().unwrap();
    assert_eq!(snapshot.status, "failed");
    assert_eq!(
        snapshot.log.last().map(String::as_str),
        Some("no such table no-such-table"),
        "the failure's error sentence is in the snapshot"
    );
    assert!(
        runtime
            .find(&format!("export-log-{}", snapshot.log.len() - 1))
            .is_some(),
        "the error line is drawn"
    );
    assert!(runtime.find("export-status").is_some());
}

#[test]
fn the_import_wizard_needs_a_target_to_move_on() {
    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-settings").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    runtime.state.set_settings_section("dataBrowsing");
    runtime.settle_all();
    runtime.frame(0.0);
    assert!(runtime.find("import-step-1").is_some());
    assert!(runtime.find("import-step-2").is_none());

    // Step 1 needs a source.
    let (x, y) = runtime.find("import-next").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(runtime.find("import-step-1").is_some(), "still on step 1");
    assert!(runtime.find("import-error").is_some());

    runtime.state.import_source = rune::TextEdit::new("dump.csv");
    let (x, y) = runtime.find("import-next").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    assert!(runtime.find("import-step-2").is_some(), "step 2 arrived");
    assert!(runtime.find("import-step-1").is_none());

    // Step 2 needs a target table: no target, no next step.
    let (x, y) = runtime.find("import-finish").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(runtime.find("import-step-2").is_some(), "still on step 2");
    assert!(runtime.find("import-ready").is_none());
    assert!(
        runtime.find("import-error").is_some(),
        "the refusal is visible"
    );

    runtime.state.import_target = rune::TextEdit::new("customers");
    let (x, y) = runtime.find("import-finish").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(runtime.find("import-ready").is_some(), "both steps done");
}

struct BackupAdapter {
    source: std::rc::Rc<std::cell::RefCell<datazen_ui_api::NativeBackupSource>>,
    started: std::rc::Rc<std::cell::RefCell<Vec<std::path::PathBuf>>>,
    terminal: std::cell::Cell<bool>,
}

datazen_ui_api::default_desktop_ports!(BackupAdapter, except BackupPort, TransferPort);

impl datazen_ui_api::ports::BackupPort for BackupAdapter {
    fn supports_native_backup(&self) -> bool {
        true
    }

    fn native_backup_source(&self) -> Option<datazen_ui_api::NativeBackupSource> {
        Some(self.source.borrow().clone())
    }

    fn start_native_backup(
        &mut self,
        source: &datazen_ui_api::NativeBackupSource,
        path: &std::path::Path,
    ) -> Result<u64, String> {
        if source != &*self.source.borrow() {
            return Err("stale source".into());
        }
        self.started.borrow_mut().push(path.into());
        self.terminal.set(false);
        Ok(88)
    }
}

impl datazen_ui_api::ports::ConnectionPort for BackupAdapter {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(vec![datazen_ui_api::ConnectionProfile {
            id: self.source.borrow().connection_id.clone(),
            name: "Synthetic backup source".into(),
            engine: "postgresql".into(),
            host: None,
        }])
    }
}

impl datazen_ui_api::ports::TablePort for BackupAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        Err("not part of this test port".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("not part of this test port".into())
    }
}

impl datazen_ui_api::ports::TransferPort for BackupAdapter {
    fn supports_native_transfer(&self) -> bool {
        true
    }
}

impl datazen_ui_api::DesktopAdapter for BackupAdapter {
    fn host_job_progress(&self, job: u64) -> Option<datazen_ui_api::ProgressSnapshot> {
        (job == 88).then(|| datazen_ui_api::ProgressSnapshot {
            job,
            status: if self.terminal.get() {
                "stopped"
            } else {
                "running"
            }
            .into(),
            percent: 40,
            log: vec![if self.terminal.get() {
                "stopped by the user"
            } else {
                "dumping"
            }
            .into()],
            backup_progress: None,
        })
    }

    fn stop_host_job(&self, _: u64) -> Result<(), String> {
        if self.terminal.replace(true) {
            Err("already stopped".into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn native_backup_ignores_a_cancelled_or_stale_picker_and_dispatches_selected_path_once() {
    let source = std::rc::Rc::new(std::cell::RefCell::new(
        datazen_ui_api::NativeBackupSource {
            connection_id: "synthetic".into(),
            database: "main".into(),
            session_generation: 1,
        },
    ));
    let started = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut runtime = runtime();
    runtime.state.desktop = Box::new(BackupAdapter {
        source: source.clone(),
        started: started.clone(),
        terminal: std::cell::Cell::new(false),
    });
    runtime.state.desktop_connection = Some("synthetic".into());
    runtime.state.select(Section::Tools);
    runtime.frame(0.0);
    runtime.settle_all();
    let press = |rt: &mut Runtime<AppState>, key: &str| {
        rt.frame(1.0);
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("missing backup control {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
    };
    press(&mut runtime, "native-tool-backup");
    press(&mut runtime, "backup-start");
    answer_save_dialog(&mut runtime, None);
    runtime.settle_all();
    assert!(started.borrow().is_empty());
    assert!(runtime.state.backup_snapshot.is_none());

    press(&mut runtime, "backup-start");
    source.borrow_mut().session_generation = 2;
    answer_save_dialog(&mut runtime, Some("/picked/backups/backup.sql"));
    runtime.settle_all();
    assert!(
        started.borrow().is_empty(),
        "a stale source cannot start a write"
    );
    assert!(runtime
        .state
        .backup_error
        .as_deref()
        .unwrap()
        .contains("source connection changed"));

    press(&mut runtime, "backup-start");
    answer_save_dialog(&mut runtime, Some("/picked/backups/backup.sql"));
    runtime.settle_all();
    assert_eq!(
        &*started.borrow(),
        &[std::path::PathBuf::from("/picked/backups/backup.sql")]
    );
    assert_eq!(
        runtime.state.backup_snapshot.as_ref().unwrap().status,
        "running"
    );
    assert!(
        runtime.find("backup-start").is_none(),
        "one running owned job at a time"
    );
    assert!(runtime.find("backup-progress").is_some());
    press(&mut runtime, "backup-stop");
    assert_eq!(
        runtime.state.backup_snapshot.as_ref().unwrap().status,
        "stopped"
    );
    press(&mut runtime, "backup-stop");
    assert!(runtime
        .state
        .backup_error
        .as_deref()
        .unwrap()
        .contains("already stopped"));
}

#[test]
fn a_value_search_lists_hits_and_a_hit_locates_the_table_with_a_filter() {
    use datazen_ui::app_poll;

    let mut runtime = runtime();
    runtime.poll = Some(app_poll);
    runtime.state.desktop = Box::new(JobAdapter::new());
    runtime.frame(0.0);

    // A live session: the adapter's catalog delivery is what the search
    // gates on (the JobAdapter lists no connections to press).
    let generation = runtime.state.next_read_generation();
    runtime
        .state
        .deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation,
            id: "live".into(),
            catalog: Ok(datazen_ui_api::Catalog {
                databases: vec![datazen_ui_api::DatabaseNode {
                    name: "main".into(),
                    schemas: vec![datazen_ui_api::SchemaNode {
                        name: "main".into(),
                        tables: vec!["events".into(), "users".into()],
                        views: Vec::new(),
                    }],
                }],
            }),
        });

    // An adapter with a live session but no migration port still supplies
    // the genuine ValueSearch surface, never the memory migration tools.
    runtime.state.select(datazen_ui::types::Section::Tools);
    runtime.invalidate();
    runtime.frame(1.0);
    assert!(runtime.find("value-search-tool").is_some());
    assert!(runtime.find("migration-host-unavailable").is_some());
    assert!(runtime.find("sync-tool").is_none());
    assert!(runtime.find("transfer-tool").is_none());

    // No value: the honest refusal.
    let (x, y) = runtime.find("value-search-start").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(
        runtime.find("value-search-error").is_some(),
        "a value is required"
    );

    runtime.state.value_search_value = rune::TextEdit::new("hello");
    runtime.invalidate();
    let (x, y) = runtime.find("value-search-start").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(
        runtime.state.value_search_loading.is_some(),
        "the job is in flight"
    );
    runtime.frame(1.0);
    runtime.frame(1.0);
    assert!(
        runtime.state.value_search_loading.is_none(),
        "the delivery landed"
    );
    assert!(
        runtime.find("value-hit-0").is_some(),
        "the first hit is listed"
    );
    assert!(
        runtime.find("value-hit-1").is_some(),
        "the second hit is listed"
    );

    // A hit locates: the workspace opens the table with the filter.
    let (x, y) = runtime.find("value-hit-1").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    assert_eq!(
        runtime.state.active,
        Section::Workspace,
        "locate leaves the tools page"
    );
    let filter = runtime
        .state
        .filter
        .clone()
        .expect("the locate set a filter");
    assert_eq!(filter.column, "name");
    assert_eq!(
        filter.contains, "hello",
        "the filter carries the searched value"
    );

    // Cancel while in flight: the delivery lands nowhere.
    runtime.state.value_search_value = rune::TextEdit::new("again");
    runtime.state.select(datazen_ui::types::Section::Tools);
    runtime.invalidate();
    runtime.frame(0.0);
    runtime.frame(1.0);
    runtime.frame(0.0);
    let (x, y) = runtime.find("value-search-start").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(
        runtime.state.value_search_loading.is_some(),
        "the second search runs"
    );
    // Keep the mock delivery pending until the cancel press has run.
    runtime.poll = None;
    let (x, y) = runtime.find("value-search-cancel").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(
        runtime.state.value_search_loading.is_none(),
        "the cancel cleared the marker"
    );
    assert!(
        runtime.find("value-search-error").is_some(),
        "the cancel says so"
    );
    runtime.poll = Some(app_poll);
    runtime.frame(1.0);
    runtime.frame(1.0);
    assert!(
        runtime.find("value-search-hits").is_none(),
        "the cancelled scan's delivery landed nowhere"
    );
}

#[test]
fn a_foreign_key_cell_navigates_to_the_referenced_row() {
    use datazen_ui_api::WorkspaceApi;

    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("connection-local").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    runtime.update(|state, _| {
        state.open_table_tab("orders").unwrap();
    });
    runtime.frame(1.0);
    assert!(runtime.state.grid.has_page(), "the orders page loaded");

    // The focused cell's column (id) carries the demo's outbound key.
    runtime.update(|state, _| state.grid.select(0, 0));
    runtime.frame(0.0);
    assert!(
        runtime.find("fk-go-to").is_some(),
        "the go-to chip is on the bar"
    );

    let (x, y) = runtime.find("fk-go-to").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    let selected = runtime.state.tabs.selected().map(|tab| tab.title.clone());
    assert_eq!(
        selected,
        Some("customers".into()),
        "the referenced table opened"
    );
    let filter = runtime
        .state
        .filter
        .clone()
        .expect("the navigation set a filter");
    assert_eq!(filter.column, "id");
    assert_eq!(
        filter.contains, "1",
        "the focused cell's value is the filter"
    );

    // A table without outbound keys shows no chip.
    runtime.update(|state, _| {
        state.open_table_tab("catalog").unwrap();
    });
    runtime.frame(1.0);
    runtime.update(|state, _| state.grid.select(0, 0));
    runtime.frame(0.0);
    assert!(
        runtime.find("fk-go-to").is_none(),
        "the catalog table carries no outbound key"
    );
}

/// A host adapter that answers the inbound references (T5).

#[test]
fn the_referenced_by_list_opens_the_referencing_table_filtered() {
    use datazen_ui_api::WorkspaceApi;

    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("connection-local").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    runtime.update(|state, _| {
        state.open_table_tab("customers").unwrap();
    });
    runtime.frame(1.0);
    runtime.update(|state, _| state.grid.select(0, 0));
    runtime.frame(0.0);

    // The unwired adapter refuses honestly: the demo world has no scan.
    let (x, y) = runtime.find("fk-referenced-by").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(
        runtime.find("fk-error").is_some(),
        "the demo world refuses honestly"
    );
    runtime.state.close_inbound_refs();
    runtime.settle_all();
    runtime.frame(0.0);

    // With the host answering: the list shows, and a row opens the
    // referencing table filtered on the focused row's value. A direct
    // state call needs the settle to land in the view.
    runtime.state.desktop = Box::new(InboundAdapter);
    runtime.state.load_inbound_refs();
    runtime.settle_all();
    runtime.frame(0.0);

    assert!(
        runtime.find("fk-inbound-0").is_some(),
        "the inbound list is up"
    );
    let (x, y) = runtime.find("fk-inbound-0").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    let selected = runtime.state.tabs.selected().map(|tab| tab.title.clone());
    assert_eq!(
        selected,
        Some("orders".into()),
        "the referencing table opened"
    );
    let filter = runtime
        .state
        .filter
        .clone()
        .expect("the reference set a filter");
    assert_eq!(filter.column, "id");
    assert_eq!(
        filter.contains, "0",
        "the focused row's id value is the filter"
    );
}

#[test]
fn the_mounted_query_library_saves_opens_and_deletes() {
    use datazen_ui_api::WorkspaceApi;

    fn tap(rt: &mut Runtime<AppState>, key: &str) {
        rt.settle_all();
        rt.frame(0.0);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is mounted"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
    }
    fn save(rt: &mut Runtime<AppState>, title: &str) {
        tap(rt, "editor-favorite-button");
        assert!(rt.find("query-favorite-dialog").is_some());
        tap(rt, "query-favorite-title-input");
        rt.paste(title);
        rt.frame(0.0);
        tap(rt, "query-favorite-save");
    }
    let mut rt = runtime();
    rt.on_key = Some(datazen_ui::app_key);
    rt.poll = Some(datazen_ui::app_poll);
    rt.state.workspace.connect("local").unwrap();
    let first = rt.state.open_query_tab("Draft").unwrap();
    let sql = "SELECT * FROM users";
    rt.state.sql = sql_editor::SqlEditor::from_doc(sql);
    rt.frame(0.0);
    tap(&mut rt, "query-library-favorites-toggle");
    assert!(rt.find("query-favorites-empty").is_some());
    assert!(
        rt.find("editor-favorite-button").is_none(),
        "demo has no real favorites writer"
    );

    // A connected adapter may decline the port. The real Star's review
    // reports that refusal and must never manufacture an in-memory favorite.
    rt.state.desktop_connection = Some("local".into());
    rt.state.desktop_catalog = Some(rt.state.workspace.catalog());
    rt.state.navigator_value_search_session_generation = Some(7);
    rt.invalidate();
    rt.frame(0.0);
    save(&mut rt, "unavailable");
    assert!(rt.find("query-favorite-save-error").is_some());
    assert!(rt.state.host_favorites().is_empty());
    tap(&mut rt, "query-favorite-cancel");
    assert!(rt.find("query-favorite-dialog").is_none());

    // Exercise the real toolbar and Query Library against an existing
    // synchronous port (not the scoped Linux file read-only menu).
    rt.state.desktop = Box::new(FavoritesHostAdapter {
        favorites: Vec::new(),
    });
    rt.invalidate();
    rt.frame(0.0);
    save(&mut rt, "top spenders");
    assert!(rt.find("query-favorite-dialog").is_none());
    let favorites = rt.state.host_favorites();
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].connection, "local");
    assert_eq!(favorites[0].title, "top spenders");
    assert_eq!(favorites[0].sql, sql);
    assert!(rt.find("query-favorite-id-1").is_some());
    assert!(rt.state.results.tabs.is_empty());
    tap(&mut rt, "favorite-row-0");
    assert_eq!(rt.state.active, Section::Workspace);
    assert_ne!(rt.state.tabs.selected().unwrap().id, first);
    assert_eq!(rt.state.tabs.selected().unwrap().title, "top spenders");
    assert_eq!(rt.state.sql.doc(), sql);
    assert!(rt.state.results.tabs.is_empty());
    if rt.find("query-favorites-panel").is_none() {
        tap(&mut rt, "query-library-favorites-toggle");
    }
    // The synchronous port still exposes Rename. It is not an action on
    // this mounted row, so exercise its contract directly and prove that
    // the real row shows the changed title with the same identity and SQL.
    rt.state
        .desktop
        .rename_favorite(&favorites[0].id, "renamed")
        .unwrap();
    rt.invalidate();
    rt.frame(0.0);
    let listed = rt.state.host_favorites();
    assert_eq!(listed[0].id, favorites[0].id);
    assert_eq!(listed[0].title, "renamed");
    assert_eq!(listed[0].sql, sql);
    assert!(rt.elements().iter().any(|node| !node.exiting
        && node.key.as_deref() == Some("favorite-title-0")
        && node.text.as_deref() == Some("renamed")));
    tap(&mut rt, "favorite-delete-0");
    assert!(rt.state.host_favorites().is_empty());
    assert!(rt.find("query-favorites-empty").is_some());
    assert_eq!(rt.state.sql.doc(), sql);
    assert!(rt.state.results.tabs.is_empty());
    // Rename's actual retained contract is FileFavorites's round-trip test;
    // neither the mounted scoped menu nor this legacy row has a Rename action.
}

#[test]
fn the_share_dialog_imports_only_on_submit_and_returns_focus_after_results() {
    use rune::{Key, KeyEvent, Mods};

    let paths = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut rt = runtime();
    rt.state.desktop = Box::new(ImportHostAdapter {
        paths: paths.clone(),
        reply: None,
    });
    rt.poll = Some(datazen_ui::app_poll);
    rt.frame(0.0);
    let tap = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is mounted"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0);
    };
    let focus_key = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|node| node.focused)
            .and_then(|node| node.key)
    };
    let until_focus = |rt: &mut Runtime<AppState>, key: &str| {
        for _ in 0..64 {
            if focus_key(rt).as_deref() == Some(key) {
                return;
            }
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
            rt.frame(0.0);
        }
        panic!("{key} is reachable by Tab");
    };
    let enter = |rt: &mut Runtime<AppState>| {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(1.0);
    };

    const OPENER: &str = "import-connections";
    const PRIMARY: &str = "connection-share-dialog-primary";
    const PASSWORD: &str = "import-password-input";
    let fixture = std::path::PathBuf::from("/exports/connections.tableplusconnection");

    tap(&mut rt, OPENER);
    assert!(rt.find("connection-share-dialog").is_some());
    assert!(rt.find(PASSWORD).is_none());
    until_focus(&mut rt, PRIMARY);
    enter(&mut rt);
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Open);
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(1.0);
    assert_eq!(focus_key(&rt).as_deref(), Some(PRIMARY));
    assert!(paths.borrow().is_empty());

    for password in ["wrong", "import-password"] {
        if rt.find("connection-share-dialog").is_none() {
            // Keyboard Return must activate the restored home trigger too.
            enter(&mut rt);
        }
        tap(&mut rt, PRIMARY);
        rt.resolve_file_dialog(Some(fixture.clone())).unwrap();
        rt.frame(1.0);
        assert!(rt.find("import-selected-file").is_some());
        assert!(rt.find(PASSWORD).is_some());
        assert!(rt.find("result-message-dialog").is_none());

        tap(&mut rt, PRIMARY);
        assert!(rt.find("connection-import-error").is_some());
        assert!(rt.file_dialog().is_none());
        assert_eq!(paths.borrow().len(), usize::from(password != "wrong"));

        tap(&mut rt, PASSWORD);
        rt.paste(password);
        rt.frame(0.0);
        until_focus(&mut rt, PRIMARY);
        enter(&mut rt);
        rt.frame(1.0);
        assert!(rt.find("connection-share-dialog").is_none());
        assert!(rt.find("result-message-dialog").is_some());
        assert_eq!(
            rt.find("result-message-copy").is_some(),
            password == "wrong"
        );
        until_focus(&mut rt, "result-message-ok");
        enter(&mut rt);
        assert_eq!(focus_key(&rt).as_deref(), Some(OPENER));
    }
    assert_eq!(paths.borrow().as_slice(), [fixture.clone(), fixture]);
}
