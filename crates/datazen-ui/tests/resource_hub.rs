mod common;
use datazen_ui::{app_key, app_poll, test_support::*};
use datazen_ui_api::WorkspaceApi;
use rune::{Key, KeyEvent, Mods, TextEdit};

fn connected() -> Runtime<AppState> {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    rt
}
fn settle(rt: &mut Runtime<AppState>) {
    rt.frame(0.);
    rt.settle_all();
    rt.frame(0.);
}
fn click(rt: &mut Runtime<AppState>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}
fn tab_order(rt: &Runtime<AppState>) -> Vec<String> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| !el.exiting && el.key.as_deref().is_some_and(|k| k.starts_with("hub-tab-")))
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().map(|el| el.key.unwrap()).collect()
}

#[test]
fn home_and_library_resume_the_exact_live_tab_in_visit_order() {
    let mut rt = connected();
    let table = rt.state.open_table_tab("customers").unwrap();
    rt.state.table.active.grid.select(0, 1);
    rt.state.table.active.grid.begin_edit();
    rt.state.table.active.grid.editor = TextEdit::new("draft value");
    rt.state.commit_grid_edit();
    let a = rt.state.open_query_tab("Query").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 1");
    let b = rt.state.open_query_tab("Query").unwrap();
    rt.state.query.active_editor.sql.insert("UPDATE notes SET n=1");
    rt.state.select_tab(a);
    settle(&mut rt);
    for id in [a, b, table] {
        assert!(rt.find(&format!("tab-dirty-{id}")).is_some());
    }
    click(&mut rt, "rail-connections");
    assert!(rt.find("rail-home").is_none());
    assert!(rt.find("rail-sql-library").is_none());
    assert!(rt.find("datazen-navigator").is_some());
    assert_eq!(
        tab_order(&rt),
        [a, b, table].map(|id| format!("hub-tab-{id}"))
    );
    click(&mut rt, "home-drafts");
    assert_eq!(tab_order(&rt), [a, b].map(|id| format!("hub-tab-{id}")));
    click(&mut rt, "home-open");
    assert_eq!(
        tab_order(&rt),
        [table, a, b].map(|id| format!("hub-tab-{id}"))
    );
    click(&mut rt, &format!("hub-tab-{table}"));
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "draft value");
    click(&mut rt, "sql-search");
    assert!(rt.find("sql-editor-scroll").is_none());
    click(&mut rt, "library-drafts");
    assert_eq!(tab_order(&rt), [a, b].map(|id| format!("hub-tab-{id}")));
    click(&mut rt, "hub-search");
    rt.key(KeyEvent {
        key: Key::Text("UPDATE".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(tab_order(&rt), [format!("hub-tab-{b}")]);
    click(&mut rt, &format!("hub-tab-{b}"));
    assert_eq!(rt.state.query.active_editor.sql.doc(), "UPDATE notes SET n=1");
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
    click(&mut rt, "rail-connections");
    click(&mut rt, "home-recent");
    assert_eq!(
        tab_order(&rt),
        [b, table, a].map(|id| format!("hub-tab-{id}"))
    );
}

#[test]
fn closed_tables_reopen_and_discarded_queries_stay_discarded() {
    let mut rt = connected();
    let table = rt.state.open_table_tab("customers").unwrap();
    let sql = rt.state.open_query_tab("Query").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 'not retained'");
    click(&mut rt, &format!("tab-close-{table}"));
    click(&mut rt, &format!("tab-close-{sql}"));
    click(&mut rt, "unsaved-query-discard");
    click(&mut rt, "rail-connections");
    click(&mut rt, "home-closed");
    assert!(rt.find(&format!("hub-reopen-{sql}")).is_none());
    click(&mut rt, &format!("hub-reopen-{table}"));
    assert_eq!(rt.state.table.active.grid.table_label(), "customers");
    assert_ne!(rt.state.tabs.selected().unwrap().id, table);
    assert!(rt.state.query.active_editor.sql.doc().is_empty());
}

#[test]
fn save_shortcut_and_toolbar_save_the_document_without_closing_it() {
    let mut rt = connected();
    let tab = rt.state.open_query_tab("Query").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 'file test';");
    click(&mut rt, "sql-editor-scroll");
    rt.key(KeyEvent {
        key: Key::Command('s'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Save);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(rt.find(&format!("tab-dirty-{tab}")).is_some());
    click(&mut rt, "editor-save-button");
    let dir = std::env::temp_dir().join(format!("dz-library-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("test.sql");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    settle(&mut rt);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), rt.state.query.active_editor.sql.doc());
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert!(rt.find(&format!("tab-dirty-{tab}")).is_none());
    assert_eq!(rt.state.query.active_editor.results.notice.as_deref(), Some("SQL 文件已保存"));
    click(&mut rt, "sql-files");
    assert_eq!(tab_order(&rt), [format!("hub-tab-{tab}")]);
    click(&mut rt, &format!("hub-tab-{tab}"));
    click(&mut rt, &format!("tab-close-{tab}"));
    assert!(rt.state.tabs.tabs().is_empty());
    click(&mut rt, "sql-search");
    click(&mut rt, "hub-open-file");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    settle(&mut rt);
    wait_for_file(&mut rt);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 'file test';");
    assert!(rt.state.close_tab(rt.state.tabs.selected().unwrap().id));
    std::fs::write(&path, "SELECT 99;").unwrap();
    click(&mut rt, "sql-files");
    click(&mut rt, "hub-file-0");
    wait_for_file(&mut rt);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 99;");
    assert!(rt.state.close_tab(rt.state.tabs.selected().unwrap().id));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn library_manages_snippets_and_extensions_have_distinct_destinations() {
    let mut rt = connected();
    rt.state.open_query_tab("Query").unwrap();
    click(&mut rt, "sql-search");
    click(&mut rt, "library-snippets");
    click(&mut rt, "snippet-add");
    assert!(rt
        .elements()
        .iter()
        .any(|el| el.role == "dialog" && !el.exiting));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    click(&mut rt, "rail-workspace");
    assert!(rt.find("workspace-view").is_some());
    click(&mut rt, "rail-wapps");
    assert!(rt.find("extension-management-page").is_some());
    click(&mut rt, "rail-connections");
    assert!(rt.find("sql-editor-scroll").is_some());
}

fn wait_for_file(rt: &mut Runtime<AppState>) {
    for _ in 0..100 {
        rt.update(|s, tx| {
            app_poll(s, 0., tx);
        });
        if rt.state.tabs.selected().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(rt.state.tabs.selected().is_some());
}

#[test]
fn rename_is_shared_across_tabs_home_and_library_without_editing_sql() {
    let mut rt = connected();
    let id = rt.state.open_query_tab("Query").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 'secret input'");
    settle(&mut rt);
    assert!(rt.find(&format!("tab-source-{id}")).is_some());
    let [x, y, _, h] = rt.presented(&format!("tab-{id}")).unwrap().0;
    rt.secondary_down(x + 8., y + h / 2.);
    rt.secondary_up(x + 8., y + h / 2.);
    click(&mut rt, "connection-tab-context-item5");
    click(&mut rt, "hub-name");
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.key(KeyEvent {
        key: Key::Text("Orders".into()),
        mods: Mods::default(),
    });
    click(&mut rt, "hub-rename-confirm");
    for key in ["rail-connections", "rail-connections", "sql-search"] {
        click(&mut rt, key);
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref().is_some_and(|s| s.starts_with("Orders"))),
            "{key}"
        );
    }
    click(&mut rt, &format!("hub-tab-{id}"));
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 'secret input'");
    assert!(rt.find(&format!("tab-dirty-{id}")).is_some());
}

#[test]
fn database_landing_filters_connections_and_resumes_an_open_connection() {
    let mut rt = connected();
    rt.state.record_recent_connection("local");
    rt.state.connection.connection_search = TextEdit::new("no connection matches");
    let id = rt.state.open_table_tab("customers").unwrap();
    rt.state.table.active.grid.select(0, 1);
    rt.state.table.active.grid.begin_edit();
    rt.state.table.active.grid.editor = TextEdit::new("keep pending");
    rt.state.commit_grid_edit();
    click(&mut rt, "rail-connections");
    assert!(rt.find("home-connections-filter").is_some());
    assert!(rt.find("connection-local").is_none());
    click(&mut rt, "home-connections-filter-clear");
    assert!(rt.find("connection-local").is_some());
    click(&mut rt, "conn-open-local");
    assert_eq!(rt.state.active, Section::Workspace);
    assert_eq!(rt.state.tabs.selected().unwrap().id, id);
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "keep pending");
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 1);
    click(&mut rt, "sql-search");
    assert!(rt.find("hub-current-target").is_some());
    click(&mut rt, "hub-new-query");
    assert!(rt.find("sql-editor-scroll").is_some());
    assert!(rt.state.query.active_editor.sql.doc().is_empty());
    assert!(rt.find(&format!("tab-dirty-{id}")).is_some());
}

#[test]
fn same_named_queries_show_their_own_database_in_tabs_and_search() {
    let mut rt = connected();
    let ids = ["reporting", "staging"].map(|db| {
        let id = rt.state.open_query_tab("orders").unwrap();
        rt.state.query.query_database_targets.insert(
            id,
            datazen_ui_api::NativeQueryDatabase {
                connection_id: "local".into(),
                database: db.into(),
            },
        );
        id
    });
    settle(&mut rt);
    for (id, db) in ids.into_iter().zip(["reporting", "staging"]) {
        let key = format!("tab-source-{id}");
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some(&key)
            && e.text.as_deref().is_some_and(|s| s.ends_with(db))));
    }
    click(&mut rt, "sql-search");
    click(&mut rt, "hub-search");
    rt.paste("reporting");
    settle(&mut rt);
    assert_eq!(tab_order(&rt), [format!("hub-tab-{}", ids[0])]);
}

#[test]
fn connection_change_retires_bare_tables_and_parks_the_original_sql() {
    let mut rt = connected();
    rt.state.connection.desktop_connections = Some(rt.state.workspace.connections().to_vec());
    rt.state.connection.desktop_connection = Some("local".into());
    let table = rt.state.open_table_tab("customers").unwrap();
    let query = rt.state.open_query_tab("Query").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 42");
    let next = rt
        .state
        .connection.desktop_connections
        .as_ref()
        .unwrap()
        .iter()
        .find(|p| p.id != "local")
        .unwrap()
        .id
        .clone();
    rt.state
        .deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: rt.state.table.read_generation,
            id: next,
            catalog: Ok(Catalog { databases: vec![] }),
        });
    settle(&mut rt);
    assert!(rt.state.tabs.selected().is_none());
    assert!(rt.state.tabs.tabs().iter().all(|tab| tab.id != table));
    assert!(rt.state.select_tab(query));
    settle(&mut rt);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42");
    assert!(rt.find("query-inactive-owner").is_some());
    assert!(rt.find(&format!("tab-dirty-{query}")).is_some());
}

#[test]
fn connection_change_is_blocked_when_another_tab_holds_staged_cells() {
    let mut rt = connected();
    rt.state.connection.desktop_connection = Some("local".into());
    let table = rt.state.open_table_tab("customers").unwrap();
    rt.state.table.active.grid.select(0, 1);
    rt.state.table.active.grid.begin_edit();
    rt.state.table.active.grid.editor = TextEdit::new("pending");
    rt.state.commit_grid_edit();
    rt.state.open_query_tab("Query").unwrap();
    rt.state.open_connection("replica");
    settle(&mut rt);
    assert!(rt
        .elements()
        .iter()
        .any(|node| !node.exiting && node.role == "dialog"));
    assert_eq!(rt.state.workspace.session().unwrap().connection_id, "local");
    assert!(rt.state.select_tab(table));
    assert_eq!(rt.state.table.active.grid.cell(0, 1), "pending");
}

#[test]
fn empty_extension_apps_has_one_action_that_reaches_management() {
    let mut rt = runtime();
    click(&mut rt, "rail-workspace");
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.key.as_deref() == Some("workspace-open-extensions"))
            .count(),
        1
    );
    click(&mut rt, "workspace-open-extensions");
    assert!(rt.find("extension-management-page").is_some());
}

#[test]
fn navigator_inserts_favorites_and_snippets_without_replacing_the_draft() {
    let mut rt = connected();
    let id = rt.state.open_query_tab("Draft").unwrap();
    rt.state.desktop = Box::new(common::FavoritesHostAdapter {
        favorites: vec![datazen_ui_api::FavoriteSpec {
            id: "answer-id".into(),
            connection: "local".into(),
            title: "answer".into(),
            sql: "42".into(),
        }],
    });
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc("SELECT ");
    rt.state.query.active_editor.sql.set_main_caret(7);
    click(&mut rt, "sql-favorites");
    assert!(rt.find("sql-editor-scroll").is_some());
    click(&mut rt, "hub-favorite-0");
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42");
    rt.state
        .workspace
        .save_snippet("suffix", " AS result;")
        .unwrap();
    click(&mut rt, "sql-search");
    click(&mut rt, "library-snippets");
    click(&mut rt, "snippet-insert-0");
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42 AS result;");
    assert_eq!(rt.state.tabs.selected().unwrap().id, id);
    assert_eq!(rt.state.tabs.tabs().len(), 1);
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

#[test]
fn search_shortcut_keeps_editor_and_escape_restores_tree() {
    let mut rt = connected();
    rt.state.open_query_tab("Draft").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 123");
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.find("hub-search").is_some());
    assert!(rt.find("sql-editor-scroll").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.path.contains("hub-search")),
        "shortcut must focus search"
    );
    rt.paste("123");
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.find("hub-search").is_none());
    assert!(rt.find("object-tree").is_some());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 123");
}
