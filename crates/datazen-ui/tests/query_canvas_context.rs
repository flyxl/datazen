//! Real secondary pointer and menu item dispatch on the mounted native Query page.
use datazen_ui::{app_key, test_support::*};
use rune::{Key, KeyEvent, Mods};

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
}
fn menu(rt: &mut Runtime<AppState>) {
    let (x, y) = rt.find("sql-editor-scroll").expect("mounted query canvas");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_some());
}

#[test]
fn actual_secondary_press_edits_only_the_current_query_and_dismisses_without_writes() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    let a = rt.state.open_query_tab("Query").unwrap();
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    let sql = "SELECT 1;\nSELECT 2;";
    rt.key(KeyEvent {
        key: Key::Text(sql.into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    menu(&mut rt);
    click(&mut rt, "query-document-context-item3"); // Select All
    assert_eq!(rt.state.sql.selected_text(), sql);
    menu(&mut rt);
    assert_eq!(
        rt.state.sql.selected_text(),
        sql,
        "right-click must preserve the selection"
    );
    click(&mut rt, "query-document-context-item8"); // Toggle Comment
    assert_eq!(rt.state.sql.doc(), "-- SELECT 1;\n-- SELECT 2;");
    assert!(rt.find("query-document-context-menu").is_none());
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.sql.doc(), sql, "a single undo restores both lines");
    menu(&mut rt);
    rt.key(KeyEvent {
        key: Key::Text("oops".into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.sql.doc(),
        sql,
        "open menu must not leak typing to the query"
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_none());
    assert_eq!(rt.state.sql.doc(), sql);
    menu(&mut rt);
    let b = rt.state.open_query_tab("Query").unwrap();
    assert_ne!(a, b);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_none());
    assert!(rt.state.sql.doc().is_empty());
    assert!(rt.state.close_tab(b));
    assert_eq!(rt.state.sql.doc(), sql);
}

#[test]
fn selection_action_runs_only_the_selected_statement() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    rt.state.open_query_tab("Query").unwrap();
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    let sql = "SELECT 1;\nSELECT missing;";
    rt.key(KeyEvent {
        key: Key::Text(sql.into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    rt.state.sql.set_main_selection(0, "SELECT 1".len());
    menu(&mut rt);
    click(&mut rt, "query-document-context-item6"); // Run Selection
    assert_eq!(
        rt.state
            .results
            .grid
            .as_ref()
            .expect("actual query result")
            .cell(0, 0),
        "1"
    );
    assert_eq!(rt.state.sql.doc(), sql);
}

/// Exercise the mounted entry, not just the chooser or SQL text resolver.
/// This adapter attests one SQLite attachment and records dispatch; no real DB.
#[test]
fn context_run_respects_ask_before_dispatch_and_preserves_selection_precedence() {
    use datazen_ui_api::native_navigator_objects::Attachment;
    use std::{cell::RefCell, ops::Range, rc::Rc};

    const SQL: &str = "SELECT 1;\nSELECT 2;";
    struct Host(Rc<RefCell<Vec<String>>>);
    datazen_ui_api::default_desktop_ports!(Host, except PreferencesPort, QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for Host {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(Attachment {
                connection: "local".into(),
                generation: 1,
                attachment_token: "synthetic".into(),
                engine: "sqlite".into(),
                quote_char: '"',
                default_database: Some("main".into()),
                object_kinds: vec![],
                object_databases: vec![],
                database_counts: false,
                relation_reads: false,
                batch_export: false,
                file_csv_import: false,
                server_status: false,
                process_list: false,
                terminate_process: false,
                privileges: false,
                grant_options: Vec::new(),
                revoke_table_privilege: false,
                drop_privilege_role: false,
                document_reads: false,
                document_writes: false,
            })
        }
    }

    impl datazen_ui_api::ports::PreferencesPort for Host {
        fn read_native_safe_mode(&self) -> Result<bool, String> {
            Ok(true)
        }
    }

    impl datazen_ui_api::ports::QueryPort for Host {
        fn supports_native_query_script(&self) -> bool {
            true
        }

        fn supports_native_query_stop(&self) -> bool {
            true
        }

        fn editor_statement_ranges(&self, text: &str) -> Option<Result<Vec<Range<usize>>, String>> {
            Some(match text {
                "" => Ok(vec![]),
                SQL => Ok(vec![0..8, 10..18]),
                "SELECT 2" => Ok(vec![0..8]),
                _ => Err("unexpected synthetic statement".into()),
            })
        }

        fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase> {
            Some(NativeQueryDatabase {
                connection_id: "local".into(),
                database: "main".into(),
            })
        }

        fn begin_owned_native_query(
            &mut self,
            _: u32,
            _: u32,
            sql: String,
            target: NativeQueryDatabase,
            attachment: Option<Attachment>,
            script: bool,
        ) -> bool {
            assert_eq!(target.database, "main");
            assert_eq!(attachment.unwrap().attachment_token, "synthetic");
            assert!(!script);
            self.0.borrow_mut().push(sql);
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
            panic!("unexpected table read")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("unexpected write")
        }
    }

    impl DesktopAdapter for Host {}

    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.desktop = Box::new(Host(calls.clone()));
    state.desktop_connection = Some("local".into());
    state.open_query_tab("Query").unwrap();
    let mut rt = Runtime::new(
        state,
        view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.on_key = Some(app_key);
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    rt.key(KeyEvent {
        key: Key::Text(SQL.into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    click(&mut rt, "editor-execution-strategy-button"); // Current → Ask
    menu(&mut rt);
    click(&mut rt, "query-document-context-item5"); // Run
    assert!(rt.find("execution-strategy-ask-modal-close").is_some());
    assert!(calls.borrow().is_empty(), "no SQL before a choice");
    click(&mut rt, "execution-strategy-ask-modal-close");
    assert!(calls.borrow().is_empty(), "cancel must not dispatch");

    rt.state.sql.set_main_selection(9, 10); // newline only, caret at statement two
    menu(&mut rt);
    click(&mut rt, "query-document-context-item5"); // Ordinary Run
    assert!(rt.find("execution-strategy-ask-modal-close").is_some());
    assert!(
        calls.borrow().is_empty(),
        "blank selection must still honor Ask"
    );
    click(&mut rt, "execution-strategy-ask-modal-close");

    rt.state.sql.set_main_selection(10, 18);
    menu(&mut rt);
    click(&mut rt, "query-document-context-item6"); // Run Selection
    assert!(rt.find("execution-strategy-ask-modal-close").is_none());
    assert_eq!(&*calls.borrow(), &["SELECT 2"]);
    assert_eq!(rt.state.sql.doc(), SQL);
}

#[test]
fn whitespace_only_selection_uses_the_current_caret_statement_in_current_mode() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    rt.state.open_query_tab("Query").unwrap();
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    // MemoryWorkspace accepts SELECT 1 but not SELECT 101. Only the
    // second statement can produce the expected result.
    let sql = "SELECT 101;\n  SELECT 1;";
    rt.key(KeyEvent {
        key: Key::Text(sql.into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    let start = sql.find('\n').unwrap();
    rt.state.sql.set_main_selection(start, start + 3);
    menu(&mut rt);
    click(&mut rt, "query-document-context-item5"); // Ordinary Run, default Current
    assert_eq!(
        rt.state
            .results
            .grid
            .as_ref()
            .expect("actual query result")
            .cell(0, 0),
        "1"
    );
    assert_eq!(rt.state.sql.doc(), sql);
}
