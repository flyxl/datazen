use datazen_ui::{app_key, app_poll, test_support::*};
use rune::{Ime, Key, KeyEvent, Mods};
use std::{cell::RefCell, rc::Rc};

fn connected_query_runtime() -> Runtime<AppState> {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    rt
}

fn tap(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("visible {key}"));
    tap_point(rt, x, y);
}

fn tap_point(rt: &mut Runtime<AppState>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn tap_tab(rt: &mut Runtime<AppState>, id: u32) {
    let [x, y, w, h] = rt.presented(&format!("tab-{id}")).expect("tab mounted").0;
    let count = rt.state.tabs.tabs().len();
    tap_point(rt, x + 8.0_f32.min(w / 4.0), y + h / 2.0);
    assert_eq!(
        rt.state.tabs.tabs().len(),
        count,
        "selecting a tab cannot close it"
    );
    assert_eq!(
        rt.state.tabs.selected().unwrap().id,
        id,
        "clicked tab is selected"
    );
}

fn key(rt: &mut Runtime<AppState>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
}

#[test]
fn tab_changes_keep_native_drafts_ranges_undo_redo_and_ignore_late_ime() {
    let mut rt = connected_query_runtime();

    let a = rt.state.open_query_tab("Query").unwrap();
    assert_eq!(rt.state.query.active_editor.sql.doc(), "", "a new query is blank");
    rt.frame(0.0);
    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Text("SELECT 101".into()), Mods::default());
    rt.state.query.active_editor.sql.set_main_selection(7, 10);
    let a_sel = rt.state.query.active_editor.sql.selection().main();

    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    assert_eq!(rt.state.query.active_editor.sql.composition(), Some("未提交"));
    rt.update(|state, _| {
        state.open_query_tab("Query").unwrap();
    });
    let b = rt.state.tabs.selected().unwrap().id;
    assert_ne!(a, b, "identical titles do not identify the document");
    rt.frame(0.0);
    rt.ime(Ime::Commit("迟到".into()));
    rt.frame(0.0);
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "",
        "a late commit can't hit a newly opened tab"
    );
    assert_eq!(rt.state.query.active_editor.sql.composition(), None);

    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Text("SELECT 1".into()), Mods::default());
    key(&mut rt, Key::Command('z'), Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");

    tap_tab(&mut rt, a);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 101");
    assert_eq!(rt.state.query.active_editor.sql.selection().main(), a_sel);
    assert_eq!(
        rt.state.query.active_editor.sql.composition(),
        None,
        "preedit is not durable draft text"
    );
    assert!(!rt.state.query.active_editor.sql.focused());
    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Command('z'), Mods::default());
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "",
        "undo only visits A's own previous edit"
    );
    key(
        &mut rt,
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 101");

    tap_tab(&mut rt, b);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");
    tap(&mut rt, "sql-editor-scroll");
    key(
        &mut rt,
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "SELECT 1",
        "B's redo survived while parked"
    );
    key(
        &mut rt,
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "1");

    rt.update(|state, _| {
        assert!(!state.close_tab(b), "executing SQL does not save the draft");
    });
    rt.settle_all();
    rt.frame(0.0);
    tap(&mut rt, "unsaved-query-discard");
    assert!(!rt.state.tabs.tabs().iter().any(|tab| tab.id == b));
    assert_eq!(rt.state.tabs.selected().unwrap().id, a);
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "SELECT 101",
        "closing B restores surviving A"
    );
    let c = rt.state.open_query_tab("Query").unwrap();
    assert_ne!(c, b);
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "",
        "a replacement cannot inherit a closed tab's draft"
    );
    rt.state.disconnect();
    assert!(rt.state.tabs.tabs().is_empty());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");
}

fn editor_offset(rt: &Runtime<AppState>) -> [f32; 2] {
    query_editor_input(rt)
        .expect("mounted query input")
        .scrolled
}

#[test]
fn scroll_offsets_follow_the_selected_tab_and_survive_hiding_workspace() {
    fn wheel_editor(rt: &mut Runtime<AppState>, offset: [f32; 2]) {
        let (x, y) = rt
            .find("sql-editor-scroll")
            .expect("editor viewport is visible");
        rt.wheel_xy(x, y, -offset[0], 0.0);
        rt.frame(0.15);
        rt.wheel_xy(x, y, 0.0, -offset[1]);
        rt.frame(0.15);
    }

    let mut rt = runtime();
    rt.poll = Some(app_poll);
    rt.state.workspace.connect("local").unwrap();
    let long = format!(
        "SELECT '{}'\n{}",
        "x".repeat(300),
        "-- scroll\n".repeat(100)
    );
    let open = |rt: &mut Runtime<AppState>| {
        rt.update(|state, _| {
            state.open_query_tab("Query").unwrap();
            state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(&long);
        });
        rt.frame(0.05);
        assert_eq!(editor_offset(rt), [0.0, 0.0]);
        rt.state.tabs.selected().unwrap().id
    };
    let a = open(&mut rt);
    let a_offset = [100.0, 340.0];
    wheel_editor(&mut rt, a_offset);
    assert_eq!(editor_offset(&rt), a_offset, "both wheel axes move A");

    let b = open(&mut rt);
    let b_offset = [45.0, 180.0];
    wheel_editor(&mut rt, b_offset);
    assert_eq!(editor_offset(&rt), b_offset, "B uses its own offset");

    tap_tab(&mut rt, a);
    rt.frame(0.05);
    assert_eq!(editor_offset(&rt), a_offset, "A restores both saved axes");
    tap(&mut rt, "rail-dashboards");
    assert!(
        rt.find("sql-editor-scroll").is_none(),
        "editor actually unmounted"
    );
    tap(&mut rt, "rail-connections");
    rt.frame(0.05);
    assert_eq!(
        editor_offset(&rt),
        a_offset,
        "unmounting the editor cannot reset the draft"
    );
    tap_tab(&mut rt, b);
    rt.frame(0.05);
    assert_eq!(
        editor_offset(&rt),
        b_offset,
        "B restores a different saved viewport"
    );
}

#[test]
fn query_paste_reveals_only_the_active_drafts_caret_without_changing_undo_or_ime() {
    let mut rt = connected_query_runtime();
    rt.poll = Some(app_poll);
    let a = rt.state.open_query_tab("Paste A").unwrap();
    let prefix = "-- draft A";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(prefix);
    rt.state.query.active_editor.sql.set_main_caret(prefix.len());
    rt.frame(0.0);
    tap(&mut rt, "sql-editor-scroll");
    let payload = (2..=120)
        .map(|line| format!("\n-- pasted line {line:03}"))
        .collect::<String>();
    let expected = format!("{prefix}{payload}");

    let offset_y = |rt: &Runtime<AppState>| editor_offset(rt)[1];
    assert_eq!(offset_y(&rt), 0.0);
    rt.paste(payload);
    rt.frame(0.05);
    let view = rt.presented("sql-editor-scroll").unwrap().0;
    let input = query_editor_input(&rt).unwrap().path;
    let caret = rt
        .text_line(&input, expected.len())
        .expect("last pasted line")
        .rect;
    assert!(caret[1] >= view[1] && caret[1] + caret[3] <= view[1] + view[3] + 0.1);
    assert_eq!(rt.state.query.active_editor.sql.doc(), expected);
    assert_eq!(rt.state.query.active_editor.sql.selection().main().head, expected.len());
    assert_eq!(rt.state.query.active_editor.sql.undo_stack.len(), 1);
    let bottom = offset_y(&rt);
    assert!(
        bottom > 1000.0,
        "the actual viewport moved, not only the caret model"
    );

    rt.update(|state, _| {
        state.open_query_tab("Paste B").unwrap();
    });
    let b = rt.state.tabs.selected().unwrap().id;
    assert_ne!(a, b);
    rt.frame(0.05);
    assert_eq!(offset_y(&rt), 0.0);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");
    tap_tab(&mut rt, a);
    rt.frame(0.05);
    assert_eq!(
        offset_y(&rt),
        bottom,
        "A's revealed viewport is still its own"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), expected);
    tap(&mut rt, "sql-editor-scroll");

    let (x, y) = rt.find("sql-editor-scroll").unwrap();
    rt.wheel_xy(x, y, 0.0, 3600.0);
    rt.frame(0.15);
    assert_eq!(offset_y(&rt), 0.0);
    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    rt.wheel_xy(x, y, 0.0, 3600.0);
    rt.frame(0.15);
    assert_eq!(offset_y(&rt), 0.0);
    rt.paste("must not reach the composing draft");
    rt.frame(0.0);
    assert_eq!(rt.state.query.active_editor.sql.composition(), Some("未提交"));
    assert_eq!(rt.state.query.active_editor.sql.doc(), expected);
    assert_eq!(offset_y(&rt), 0.0, "a no-op IME paste does not reveal");
    assert_eq!(rt.state.query.active_editor.sql.undo_stack.len(), 1);
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);

    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.wheel_xy(x, y, 0.0, 3600.0);
    rt.frame(0.15);
    assert_eq!(offset_y(&rt), 0.0);
    key(&mut rt, Key::Command('f'), cmd);
    rt.paste("owned by Find");
    rt.frame(0.0);
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "owned by Find");
    assert_eq!(rt.state.query.active_editor.sql.doc(), expected);
    assert_eq!(
        offset_y(&rt),
        0.0,
        "a focused text field never scrolls the Query draft"
    );
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Command('z'), cmd);
    assert_eq!(rt.state.query.active_editor.sql.doc(), prefix);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

#[test]
fn refreshed_catalog_preserves_draft_and_explicit_target_but_new_profile_cannot_run_it() {
    let mut s = AppState::default();
    s.connection.desktop_connection = Some("profile-a".into());
    let a = s.open_query_tab("Query").unwrap();
    s.query.active_editor.sql = sql_editor::SqlEditor::from_doc("SELECT 314");
    s.query.query_database_targets.insert(
        a,
        NativeQueryDatabase {
            connection_id: "profile-a".into(),
            database: "explicit-db".into(),
        },
    );

    for current in ["profile-a", "profile-b"] {
        s.deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: s.table.read_generation,
            id: current.into(),
            catalog: Ok(Catalog { databases: vec![] }),
        });
        assert_eq!(s.tabs.selected().unwrap().id, a);
        assert_eq!(s.query.active_editor.sql.doc(), "SELECT 314");
        assert_eq!(s.query.query_database_targets[&a].database, "explicit-db");
        let generation = s.query.query_generation;
        s.run_query();
        if current == "profile-a" {
            assert_eq!(
                s.query.active_editor.results.notice.as_deref(),
                Some("The selected query database is no longer available.")
            );
        } else {
            assert!(s
                .query.active_editor.results
                .notice
                .as_deref()
                .unwrap()
                .contains("belongs to a different connection"));
            assert_eq!(
                s.query.query_generation, generation,
                "no new execution generation on wrong profile"
            );
        }
        assert!(s.query.active_editor.results.grid.is_none());
    }
    let b = s.open_query_tab("Query").unwrap();
    assert_ne!(a, b);
    assert_eq!(s.query.active_editor.sql.doc(), "");
    assert!(!s.query.query_database_targets.contains_key(&b));
}

#[test]
fn sql_gutter_numbers_follow_document_rows_and_stay_left_while_scrolling() {
    let mut rt = runtime();
    rt.poll = Some(app_poll);
    rt.state.workspace.connect("local").unwrap();
    rt.state.open_query_tab("Query").unwrap();
    let long = format!("SELECT '{}';\n{}", "x".repeat(300), "-- next\n".repeat(64));
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(long);
    rt.state.query.active_editor.sql.set_main_selection(0, 6);
    rt.frame(0.05);
    assert!(
        rt.find("sql-cursor-count").is_none(),
        "no development status row"
    );
    rt.update(|_, tx| tx.focus("query-code-editor", false));
    rt.frame(0.05);
    assert!(rt.find("sql-find-bar").is_none(), "the dock is opt-in");
    let gutter = rt
        .elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some("gutter-numbers"))
        .expect("native line numbers");
    let numbers = gutter.text.as_deref().unwrap().lines().collect::<Vec<_>>();
    let input = query_editor_input(&rt).expect("mounted SQL field");
    assert_eq!(
        input.edit_range,
        Some([0, 6]),
        "the native field shows the SQL selection"
    );
    let field = input.path;
    let first = rt.text_line(&field, 0).unwrap().rect;
    let starts: Vec<_> = std::iter::once(0)
        .chain(rt.state.query.active_editor.sql.doc().match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    assert_eq!(first[1], gutter.rect[1], "top of the first row aligns");
    let row_height = gutter.rect[3] / starts.len() as f32;
    for index in [0, 1, 9, 11, 31] {
        assert_eq!(numbers[index], (index + 1).to_string());
        let line = rt.text_line(&field, starts[index]).unwrap().rect;
        let number_y = gutter.rect[1] + index as f32 * row_height;
        assert!(
            (line[1] - number_y).abs() < 1.0,
            "gutter row {index} aligns with its SQL line"
        );
    }
    let (x, y) = rt.find("sql-editor-scroll").unwrap();
    rt.wheel_xy(x, y, -100.0, 0.0);
    rt.frame(0.15);
    assert_eq!(rt.presented("gutter-numbers").unwrap().0[0], gutter.rect[0]);
    let moved = rt.text_line(&field, 0).unwrap().rect;
    assert!(
        moved[0] < first[0],
        "code actually scrolled under the gutter"
    );
    rt.wheel_xy(x, y, 0.0, -80.0);
    rt.frame(0.15);
    assert_eq!(moved[1] - rt.text_line(&field, 0).unwrap().rect[1], 80.0);
    assert_eq!(
        gutter.rect[1] - rt.presented("gutter-numbers").unwrap().0[1],
        80.0
    );
}

#[test]
fn find_dock_scopes_real_shortcuts_and_returns_focus_without_editing_the_draft() {
    let mut rt = connected_query_runtime();
    let a = rt.state.open_query_tab("Query").unwrap();
    let sql = "SELECT '中文';\nSELECT '中文';";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sql);
    rt.frame(0.0);
    let doc = |rt: &Runtime<AppState>| rt.presented("sql-editor-scroll").unwrap().0;
    let closed = doc(&rt);
    assert!(rt.find("sql-find-bar").is_none());
    assert!(rt.find("sql-find-open").is_some());

    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Command('f'), command);
    let open = doc(&rt);
    let dock = rt.presented("sql-find-bar").unwrap().0;
    assert_eq!(
        open[1], closed[1],
        "search does not shift the top of the document"
    );
    assert!(
        (open[1] + open[3] - dock[1]).abs() < 0.1,
        "dock immediately below the viewport"
    );
    assert!((dock[3] - 52.0).abs() < 0.1, "compact two-row dock");
    assert!((closed[3] - open[3] - dock[3]).abs() < 0.1);
    for key in [
        "sql-find-prev",
        "sql-find-next",
        "sql-add-cursor",
        "sql-replace-input",
        "sql-replace-all",
        "sql-find-close",
    ] {
        assert!(rt.find(key).is_some(), "{key} still reachable");
    }
    assert!(rt.state.query.active_editor.sql.find_input.focused);
    key(&mut rt, Key::Text("中文".into()), Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "中文");
    key(&mut rt, Key::Enter, command);
    assert!(
        rt.state.query.active_editor.results.tabs.is_empty(),
        "search input does not run SQL"
    );
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 8);
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "中文");
    assert!(
        rt.state.query.active_editor.sql.find_input.focused,
        "Enter retains search focus"
    );
    key(&mut rt, Key::Function(3), Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 25);
    key(
        &mut rt,
        Key::Command('g'),
        Mods {
            shift: true,
            ..command
        },
    );
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 8);
    tap(&mut rt, "sql-find-next");
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 25);
    key(&mut rt, Key::Enter, command);
    assert!(
        rt.state.query.active_editor.results.tabs.is_empty(),
        "search buttons do not run SQL either"
    );
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("sql-find-bar").is_none());
    assert!(
        rt.state.query.active_editor.sql.focused(),
        "Escape returns to the actual editor"
    );
    assert_eq!(doc(&rt), closed, "dock doesn't reserve idle space");
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert!(
        rt.state.query.active_editor.sql.undo_stack.is_empty(),
        "search is not a document edit"
    );

    tap(&mut rt, "sql-find-open");
    assert!(
        rt.state.query.active_editor.sql.find_input.focused,
        "the visible control opens and focuses Find"
    );
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "中文");
    tap(&mut rt, "toolbar-new-query");
    let b = rt.state.tabs.selected().expect("new Query mounted").id;
    assert_ne!(a, b);
    assert!(rt.find("sql-find-bar").is_none());
    assert!(rt.state.query.active_editor.sql.find_input.text.is_empty());
    tap_tab(&mut rt, a);
    assert!(rt.find("sql-find-bar").is_none());
    assert_eq!(
        rt.state.query.active_editor.sql.find_input.text, "中文",
        "needle belongs to its own query draft"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());

    tap(&mut rt, "sql-find-open");
    tap(&mut rt, "sql-find-close");
    assert!(rt.find("sql-find-bar").is_none());
    assert!(
        rt.state.query.active_editor.sql.focused(),
        "explicit close restores the editor focus"
    );
    let match_range = rt.state.query.active_editor.sql.selection().main();
    assert!(
        match_range.from() < match_range.to(),
        "closing preserves the selected match"
    );
    key(&mut rt, Key::Left, Mods::default());
    let caret = rt.state.query.active_editor.sql.selection().main();
    assert_eq!(
        (caret.from(), caret.to()),
        (match_range.from(), match_range.from()),
        "ArrowLeft in the editor collapses the match to its leading edge"
    );
}

#[test]
fn tab_accepts_only_a_current_completion_in_the_focused_query_canvas() {
    let mut rt = runtime();
    rt.set_full_keyboard_access(true);
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    let a = rt.state.open_query_tab("A").unwrap();
    rt.frame(0.0);
    let plain = Mods::default();

    tap(&mut rt, "sql-editor-scroll");
    assert!(query_editor_has_focus(&rt));
    key(&mut rt, Key::Tab, plain);
    assert!(
        !query_editor_has_focus(&rt),
        "without a suggestion Rune still moves focus"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");

    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Text("s".into()), plain);
    assert!(rt.find("sql-completion").is_some());
    key(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..plain
        },
    );
    assert!(
        !query_editor_has_focus(&rt),
        "Shift+Tab keeps reverse focus traversal"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), "s");
    key(&mut rt, Key::Tab, plain);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "s", "Tab from outside cannot accept");

    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Down, plain);
    key(&mut rt, Key::Tab, plain);
    assert!(query_editor_has_focus(&rt));
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SET");
    assert!(rt.find("sql-completion").is_none());
    key(&mut rt, Key::Command('z'), plain);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "s", "acceptance is one edit");

    key(&mut rt, Key::Text("e".into()), plain);
    assert!(rt.find("sql-completion").is_some());
    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    key(&mut rt, Key::Tab, plain);
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "se",
        "an IME preedit is not a completion"
    );
    assert_eq!(rt.state.query.active_editor.sql.composition(), Some("未提交"));
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);

    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Text("l".into()), plain);
    assert!(rt.find("sql-completion").is_some());
    let b = rt.state.open_query_tab("B").unwrap();
    rt.frame(0.0);
    key(&mut rt, Key::Tab, plain);
    assert_eq!(rt.state.tabs.selected().unwrap().id, b);
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "",
        "the previous draft's popup cannot write B"
    );
    tap_tab(&mut rt, a);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "sel");
    assert!(rt.find("sql-completion").is_none());
    assert!(
        rt.state.query.active_editor.results.tabs.is_empty(),
        "no key in this journey runs SQL"
    );
}

#[test]
fn native_execute_shortcut_requires_the_focused_tab_and_no_ime_composition() {
    let mut rt = shortcut_runtime(QueryHost::ModR);
    let a = rt.state.open_query_tab("A").unwrap();
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc("SELECT 1");
    rt.frame(0.05);
    tap(&mut rt, "sql-editor-scroll");
    let primary = Mods {
        cmd: true,
        ..Mods::default()
    };
    let unchanged_generation = rt.state.query.query_generation;

    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    key(&mut rt, Key::Command('r'), primary);
    assert_eq!(rt.state.query.active_editor.sql.composition(), Some("未提交"));
    assert_eq!(rt.state.query.query_generation, unchanged_generation);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 1");

    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);
    key(&mut rt, Key::Enter, primary);
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        "SELECT 1",
        "the inactive shortcut must not insert a newline"
    );
    key(
        &mut rt,
        Key::Command('r'),
        Mods {
            shift: true,
            ..primary
        },
    );
    assert_eq!(rt.state.query.query_generation, unchanged_generation);

    let b = rt.state.open_query_tab("B").unwrap();
    rt.frame(0.05);
    key(&mut rt, Key::Command('r'), primary);
    assert_eq!(rt.state.query.query_generation, unchanged_generation);
    assert_eq!(rt.state.tabs.selected().unwrap().id, b);

    tap_tab(&mut rt, a);
    tap(&mut rt, "sql-editor-scroll");
    key(&mut rt, Key::Command('r'), primary);
    assert_ne!(rt.state.query.query_generation, unchanged_generation);
    assert_eq!(rt.state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "1");
}

#[test]
fn dock_replace_seeks_then_edits_through_real_button_and_replacement_enter() {
    let mut rt = connected_query_runtime();
    let a = rt.state.open_query_tab("A").unwrap();
    let sql = "SELECT 'one one';";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sql);
    rt.frame(0.0);

    tap(&mut rt, "sql-find-open");
    key(&mut rt, Key::Text("one".into()), Mods::default());
    tap(&mut rt, "sql-replace-input");
    key(&mut rt, Key::Text("gone".into()), Mods::default());
    tap(&mut rt, "sql-replace-current");
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "one");
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 8);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());

    tap(&mut rt, "sql-replace-input");
    key(
        &mut rt,
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        sql,
        "the replacement field cannot execute SQL"
    );
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 'gone one';");
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 13);
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "one");
    assert!(rt.state.query.active_editor.sql.replace_input.focused);

    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("sql-find-bar").is_none());
    assert!(rt.state.query.active_editor.sql.focused());
    let replaced_range = rt.state.query.active_editor.sql.selection().main();
    tap(&mut rt, "toolbar-new-query");
    let b = rt.state.tabs.selected().unwrap().id;
    assert_ne!(a, b);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");
    assert!(rt.state.query.active_editor.sql.replace_input.text.is_empty());
    tap_tab(&mut rt, a);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 'gone one';");
    assert_eq!(rt.state.query.active_editor.sql.selection().main(), replaced_range);
    assert_eq!(rt.state.query.active_editor.sql.replace_input.text, "gone");

    tap(&mut rt, "sql-editor-scroll");
    key(
        &mut rt,
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
    tap_tab(&mut rt, b);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "", "replacement undo belongs to A only");
}

#[test]
fn dock_find_wraps_the_only_match_and_navigates_overlapping_matches_by_edge() {
    let mut rt = connected_query_runtime();
    let _ = rt.state.open_query_tab("Find").unwrap();
    let sole = "SELECT '猫';";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sole);
    rt.frame(0.0);
    rt.state.query.active_editor.sql.set_main_selection(11, 8);
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "猫");
    for direction in ["sql-find-next", "sql-find-prev"] {
        rt.state.query.active_editor.sql.set_main_selection(11, 8);
        rt.frame(0.0);
        tap(&mut rt, direction);
        let actual = rt.state.query.active_editor.sql.selection().main();
        assert_eq!((actual.anchor, actual.head), (8, 11), "{direction}");
        assert_eq!(rt.state.query.active_editor.sql.selected_text(), "猫");
    }
    assert_eq!(rt.state.query.active_editor.sql.doc(), sole);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());

    let overlap = "SELECT 'aabbbba' AS overlap;";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(overlap);
    rt.frame(0.0);
    rt.state.query.active_editor.sql.set_main_selection(overlap.len(), 0);
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    key(&mut rt, Key::Text("bb".into()), Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "bb");
    key(&mut rt, Key::Enter, Mods::default());
    let first = rt.state.query.active_editor.sql.selection().main();
    assert_eq!((first.anchor, first.head), (10, 12));
    rt.state.query.active_editor.sql.set_main_selection(overlap.len(), 0);
    rt.frame(0.0);
    key(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    let last = rt.state.query.active_editor.sql.selection().main();
    assert_eq!((last.anchor, last.head), (12, 14));
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.query.active_editor.sql.focused());
    assert_eq!(rt.state.query.active_editor.sql.doc(), overlap);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

#[test]
fn find_close_is_a_fixed_accessible_corner_action_in_both_themes_and_narrow_docks() {
    for (w, h) in [(1440.0, 900.0), (720.0, 640.0)] {
        for dark in [false, true] {
            let mut rt = Runtime::new(
                AppState::default(),
                view,
                (w, h),
                Env {
                    system_dark: dark,
                    scale: 1.0,
                },
            );
            rt.on_key = Some(app_key);
            rt.state.workspace.connect("local").unwrap();
            let tab_id = rt.state.open_query_tab("Native Find").unwrap();
            let sql = "SELECT 'xcat' AS prefix, 'cat' AS standalone;";
            rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sql);
            rt.settle_all();
            rt.frame(0.0);
            tap(&mut rt, "sql-editor-scroll");
            let command = Mods {
                cmd: true,
                ..Mods::default()
            };
            key(&mut rt, Key::Command('f'), command);
            key(&mut rt, Key::Text("cat".into()), Mods::default());

            let info = |rt: &Runtime<AppState>, key: &str| {
                rt.elements()
                    .into_iter()
                    .find(|node| !node.exiting && node.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("visible {key} at {w}x{h}, dark={dark}"))
            };
            let dock = info(&rt, "sql-find-bar").rect;
            let first = info(&rt, "sql-find-conditions-scroll").rect;
            let input = info(&rt, "sql-find-input").rect;
            let replace = info(&rt, "sql-replace-input").rect;
            let close = info(&rt, "sql-find-close");
            let button = close.rect;
            assert_eq!(close.role, "button");
            assert!(close.focusable && !close.inert);
            assert_eq!(close.label.as_deref(), Some(i18n::t("resultFind.close")));
            assert_eq!(close.visible, button);
            assert_eq!((button[2], button[3]), (20.0, 20.0));
            assert!((dock[0] + dock[2] - (button[0] + button[2]) - 6.0).abs() < 0.5);
            assert!(
                first[0] + first[2] + 5.5 <= button[0],
                "scroll clip leaves the corner clear"
            );
            assert!((button[1] + button[3] / 2.0 - (input[1] + input[3] / 2.0)).abs() <= 1.01);
            assert!(button[1] + button[3] < replace[1], "not in the Replace row");
            assert!(rt.elements().iter().any(|n| n.text.as_deref() == Some("×")
                && !n.exiting
                && n.path.starts_with(&format!("{}/", close.path))));
            assert!(rt.find("sql-add-cursor").is_some());
            assert!(rt.find("sql-find-select-all-matches").is_some());

            let (close_x, close_y) = (button[0] + button[2] / 2.0, button[1] + button[3] / 2.0);
            if w < 800.0 {
                let whole_before = info(&rt, "sql-find-whole-word");
                assert!(
                    whole_before.visible[2] < whole_before.rect[2],
                    "narrow row really clips"
                );
                let (x, y) = rt.find("sql-find-conditions-scroll").unwrap();
                rt.wheel_xy(x, y, -500.0, 0.0);
                rt.frame(0.15);
                let whole = info(&rt, "sql-find-whole-word");
                assert!(
                    whole.scrolled[0] > 0.0 && whole.visible[2] > 0.0,
                    "whole word remains reachable"
                );
                assert_eq!(info(&rt, "sql-find-close").rect, button);
                tap_point(
                    &mut rt,
                    whole.visible[0] + whole.visible[2] / 2.0,
                    whole.visible[1] + whole.visible[3] / 2.0,
                );
                key(&mut rt, Key::Function(3), Mods::default());
                assert_eq!(
                    rt.state.query.active_editor.sql.selection().main().from(),
                    sql.rfind("cat").unwrap()
                );
            }
            tap_point(&mut rt, close_x, close_y);
            assert!(rt.find("sql-find-bar").is_none());
            assert!(rt.state.query.active_editor.sql.focused());
            assert_eq!(rt.state.tabs.selected().unwrap().id, tab_id);
            key(&mut rt, Key::Command('f'), command);
            assert!(rt.find("sql-find-bar").is_some());
            key(&mut rt, Key::Escape, Mods::default());
            assert!(rt.find("sql-find-bar").is_none() && rt.state.query.active_editor.sql.focused());
            assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
            assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
            assert!(rt.state.query.active_editor.results.tabs.is_empty());
        }
    }
}

#[test]
fn dock_literal_short_multiline_selection_seeds_the_live_search_field() {
    let mut rt = connected_query_runtime();
    let _a = rt.state.open_query_tab("A").unwrap();
    let sql = "猫 a\n\tb / a\n\tb";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sql);
    rt.frame(0.0);
    tap(&mut rt, "sql-editor-scroll");
    rt.state.query.active_editor.sql.set_main_selection(4, 8);
    rt.frame(0.0);
    key(
        &mut rt,
        Key::Command('f'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "a\\n\tb");
    assert!(rt.state.query.active_editor.sql.find_input.focused);
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 11);
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "a\n\tb");
    key(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 4);
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.query.active_editor.sql.focused());
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

#[test]
fn dock_unicode_literal_match_case_is_real_and_belongs_to_its_query_draft() {
    let mut rt = connected_query_runtime();
    let a = rt.state.open_query_tab("Alpha").unwrap();
    let sql = "FI / ﬃ / fi";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sql);
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    key(&mut rt, Key::Text("fi".into()), Mods::default());
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "FI");
    let case = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("sql-find-match-case"))
        .unwrap();
    assert_eq!(case.role, "checkbox");
    tap(&mut rt, "sql-find-match-case");
    tap(&mut rt, "sql-find-next");
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "ﬃ");
    tap(&mut rt, "sql-find-next");
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "fi");
    tap(&mut rt, "sql-find-next");
    assert_eq!(
        rt.state.query.active_editor.sql.selected_text(),
        "ﬃ",
        "wrap excludes uppercase FI"
    );
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.query.active_editor.sql.focused());
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());

    let b = rt.state.open_query_tab("Beta").unwrap();
    assert_ne!(a, b);
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc("FI");
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    key(&mut rt, Key::Text("fi".into()), Mods::default());
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        rt.state.query.active_editor.sql.selected_text(),
        "FI",
        "a new draft uses the default"
    );
    key(&mut rt, Key::Escape, Mods::default());

    tap_tab(&mut rt, a);
    rt.state.query.active_editor.sql.set_main_selection(0, 0);
    tap(&mut rt, "sql-find-open");
    assert_eq!(rt.state.query.active_editor.sql.find_input.text, "fi");
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "ﬃ", "tab A kept Match Case");
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

#[test]
fn dock_unicode_literal_reports_invalid_selection_without_changing_the_editor() {
    let mut rt = connected_query_runtime();
    let _ = rt.state.open_query_tab("Query").unwrap();
    let sql = "SELECT 'x\u{1d15e}y';";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(sql);
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    key(&mut rt, Key::Text("\u{1d165}".into()), Mods::default());
    key(&mut rt, Key::Enter, Mods::default());
    assert!(rt.find("sql-find-unsafe-unicode").is_some());
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "");
    tap(&mut rt, "sql-replace-input");
    key(&mut rt, Key::Text("Z".into()), Mods::default());
    tap(&mut rt, "sql-replace-all");
    assert!(rt.find("sql-find-unsafe-unicode").is_some());
    assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("sql-find-unsafe-unicode").is_none());
}

#[test]
fn find_whole_word_and_case_are_live_per_query_draft_options() {
    let mut rt = connected_query_runtime();
    rt.poll = Some(app_poll);
    let a = rt.state.open_query_tab("whole word draft").unwrap();
    let text = "xcat CAT cat_ cat";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(text);
    rt.settle_all();
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    rt.paste("cat");
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|n| !n.exiting
        && n.key.as_deref() == Some("sql-find-whole-word")
        && n.role == "checkbox"));
    tap(&mut rt, "sql-find-whole-word");
    tap(&mut rt, "sql-find-next");
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "CAT");
    tap(&mut rt, "sql-find-match-case");
    tap(&mut rt, "sql-find-next");
    assert_eq!(rt.state.query.active_editor.sql.selection().main().from(), 14);
    assert_eq!(rt.state.query.active_editor.sql.selected_text(), "cat");
    assert_eq!(rt.state.query.active_editor.sql.doc(), text);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());

    let b = rt.state.open_query_tab("untouched options").unwrap();
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(text);
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    rt.paste("cat");
    rt.frame(0.0);
    tap(&mut rt, "sql-find-next");
    assert_eq!(
        rt.state.query.active_editor.sql.selection().main().from(),
        1,
        "new tab defaults to substring mode"
    );
    assert_eq!(rt.state.tabs.selected().unwrap().id, b);

    assert!(rt.state.select_tab(a));
    rt.state.query.active_editor.sql.set_main_caret(0);
    rt.frame(0.0);
    tap(&mut rt, "sql-find-open");
    tap(&mut rt, "sql-find-next");
    assert_eq!(
        rt.state.query.active_editor.sql.selection().main().from(),
        14,
        "A kept both checked options"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), text);
    assert!(rt.state.query.active_editor.sql.undo_stack.is_empty());
}

#[test]
fn manual_completion_opens_only_in_a_focused_query_not_dock_or_composition() {
    let mut rt = connected_query_runtime();
    let query = rt.state.open_query_tab("Explicit").unwrap();
    rt.frame(0.05);
    tap(&mut rt, "sql-editor-scroll");
    let plain = Mods::default();
    let ctrl = Mods {
        ctrl: true,
        ..plain
    };
    key(
        &mut rt,
        Key::Text(" ".into()),
        Mods {
            ctrl: true,
            shift: true,
            ..plain
        },
    );
    assert!(!rt.state.query.active_editor.sql.has_completion(), "not a fuzzy chord");

    key(&mut rt, Key::Text(" ".into()), plain);
    assert_eq!(rt.state.query.active_editor.sql.doc(), " ");
    assert!(
        !rt.state.query.active_editor.sql.has_completion(),
        "ordinary Space does not start empty-prefix completion"
    );
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(rt.find("sql-completion").is_some());
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        " ",
        "manual invocation cannot insert a Space"
    );
    key(&mut rt, Key::Escape, plain);
    assert!(!rt.state.query.active_editor.sql.has_completion());

    rt.ime(Ime::Preedit("输入".into(), None, Vec::new()));
    rt.frame(0.0);
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(!rt.state.query.active_editor.sql.has_completion());
    assert_eq!(rt.state.query.active_editor.sql.composition(), Some("输入"));
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);

    key(&mut rt, Key::Command('f'), Mods { cmd: true, ..plain });
    assert!(rt.find("sql-find-input").is_some());
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(
        !rt.state.query.active_editor.sql.has_completion(),
        "Find cannot start Query completion"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), " ");
    key(&mut rt, Key::Escape, plain);
    rt.state.query.active_editor.results.focused = true;
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(
        rt.state.query.active_editor.results.focused,
        "the chord must not transfer Results focus"
    );
    assert!(!rt.state.query.active_editor.sql.has_completion());

    let other = rt.state.open_query_tab("Other").unwrap();
    rt.frame(0.05);
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert_eq!(rt.state.tabs.selected().unwrap().id, other);
    assert!(
        !rt.state.query.active_editor.sql.has_completion(),
        "a parked draft's focus is not inherited"
    );
    tap_tab(&mut rt, query);
    assert_eq!(rt.state.query.active_editor.sql.doc(), " ");
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

#[test]
fn manual_completion_from_catalog_requires_current_tab_target_and_session_generation() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.desktop = Box::new(QueryHost::Catalog);
    rt.state.connection.desktop_connection = Some("fixture".into());
    rt.state.connection.desktop_catalog = Some(Catalog {
        databases: vec![
            DatabaseNode {
                name: "decoy".into(),
                schemas: vec![SchemaNode {
                    name: "public".into(),
                    tables: vec!["wrong_customer".into()],
                    views: Vec::new(),
                }],
            },
            DatabaseNode {
                name: "main".into(),
                schemas: vec![SchemaNode {
                    name: "main".into(),
                    tables: vec!["customers".into()],
                    views: Vec::new(),
                }],
            },
        ],
    });
    rt.state.connection.navigator_value_search_session_generation = Some(17);
    let tab = rt.state.open_query_tab("Explicit catalog").unwrap();
    let prefix = "SELECT * FROM ";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(prefix);
    rt.state.query.active_editor.sql.set_main_caret(prefix.len());
    rt.frame(0.05);
    tap(&mut rt, "sql-editor-scroll");
    rt.state.query.active_editor.sql.set_main_caret(prefix.len());
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert_eq!(rt.state.query.active_editor.sql.completion_items(), &["\"main\".\"customers\""]);
    assert_eq!(rt.state.query.active_editor.sql.doc(), prefix);

    rt.state.connection.navigator_value_search_session_generation = Some(18);
    key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        prefix,
        "a stale same-target generation cannot accept"
    );
    tap(&mut rt, "sql-editor-scroll");
    rt.state.query.active_editor.sql.set_main_caret(prefix.len());
    rt.state.query.query_database_targets.insert(
        tab,
        NativeQueryDatabase {
            connection_id: "other-profile".into(),
            database: "main".into(),
        },
    );
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(
        !rt.state.query.active_editor.sql.has_completion(),
        "a stale override cannot fall back to the default DB"
    );

    rt.state.query.query_database_targets.remove(&tab);
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(rt.state.query.active_editor.sql.has_completion());
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        format!("{prefix}\"main\".\"customers\"")
    );
    assert!(!rt.state.query.active_editor.sql.has_completion());
    key(&mut rt, Key::Command('z'), Mods::default());
    assert_eq!(rt.state.query.active_editor.sql.doc(), prefix);
    assert!(rt.state.query.active_editor.results.tabs.is_empty());
}

enum QueryHost {
    ModR,
    Catalog,
    RecordRuns(Rc<RefCell<Vec<(u32, String)>>>),
    DefaultKeymap,
}

datazen_ui_api::default_desktop_ports!(QueryHost, except PreferencesPort, QueryPort);

impl datazen_ui_api::ports::ConnectionPort for QueryHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::PreferencesPort for QueryHost {
    fn native_execute_shortcut(&self) -> Option<NativeExecuteShortcut> {
        matches!(self, Self::ModR).then_some(NativeExecuteShortcut::ModR)
    }

    fn native_keymap_settings(&self) -> Option<NativeKeymapSettings> {
        matches!(self, Self::DefaultKeymap).then(NativeKeymapSettings::default)
    }
}

impl datazen_ui_api::ports::QueryPort for QueryHost {
    fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase> {
        matches!(self, Self::Catalog).then(|| NativeQueryDatabase {
            connection_id: "fixture".into(),
            database: "main".into(),
        })
    }
}

impl datazen_ui_api::ports::TablePort for QueryHost {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("Query shortcut regression does not read a database")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("Query shortcut regression does not write a database")
    }
}

impl DesktopAdapter for QueryHost {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if let (Self::RecordRuns(sent), AdapterJob::RunQuery { generation, sql }) = (self, job) {
            sent.borrow_mut().push((generation, sql));
            return true;
        }
        false
    }
}

fn shortcut_runtime(host: QueryHost) -> Runtime<AppState> {
    let mut rt = connected_query_runtime();
    rt.state.desktop = Box::new(host);
    rt
}

fn focus_query_editor(rt: &mut Runtime<AppState>) {
    tap(rt, "sql-editor-scroll");
    assert!(query_editor_has_focus(rt));
}

#[test]
fn stock_execute_key_only_dispatches_from_the_mounted_query_editor() {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut rt = shortcut_runtime(QueryHost::RecordRuns(Rc::clone(&sent)));
    rt.state.open_query_tab("Query").unwrap();
    let doc = "SELECT 1;\nSELECT 2";
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc(doc);
    rt.frame(0.05);
    let primary = Mods {
        cmd: true,
        ..Mods::default()
    };

    focus_query_editor(&mut rt);
    rt.state.query.active_editor.sql.set_main_selection(doc.len(), 10);
    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    key(&mut rt, Key::Enter, primary);
    assert!(
        sent.borrow().is_empty(),
        "an in-progress composition must never execute"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), doc);
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);
    rt.state.query.active_editor.sql.set_main_selection(doc.len(), 10);
    key(&mut rt, Key::Enter, primary);
    let generation = {
        let sent = sent.borrow();
        let [(generation, sql)] = sent.as_slice() else {
            panic!("exactly one editor-owned run")
        };
        assert_eq!(
            sql, "SELECT 2",
            "only the selected statement reaches the adapter"
        );
        *generation
    };
    let deliver = |rt: &mut Runtime<AppState>, generation| {
        let delivery = AdapterDelivery::QueryPage {
            generation,
            page: Ok(TablePage {
                table: "synthetic result".into(),
                columns: vec!["value".into()],
                rows: vec![vec!["2".into()]],
                page: 0,
                page_size: 1,
                total_rows: 1,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: Some("test result".into()),
            }
            .into()),
            execution_stats: None,
            artifact: None,
            published: None,
            native_block_reason: None,
        };
        rt.update(|state, _| state.deliver_host_job(delivery));
        rt.frame(0.05);
    };
    deliver(&mut rt, generation);
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: primary,
    });
    rt.frame(0.0);
    assert_eq!(
        sent.borrow().len(),
        1,
        "holding the key cannot rerun after a result lands"
    );

    tap(&mut rt, "result-cell-0-0");
    assert!(
        rt.state.query.active_editor.results.focused,
        "actual result cell now owns the keyboard"
    );
    assert!(
        rt.elements().iter().any(
            |node| node.key.as_deref() == Some("result-data-grid-scroll")
                && node.focused
                && !node.exiting
        ),
        "the actual Rune Result grid owns focus, not just an app flag"
    );
    key(&mut rt, Key::Enter, primary);
    assert_eq!(
        sent.borrow().len(),
        1,
        "Results cannot borrow the SQL execution shortcut"
    );
    assert_eq!(
        rt.state.query.active_editor.sql.doc(),
        doc,
        "reserved Enter cannot insert a newline"
    );

    let rerun = Mods {
        shift: true,
        ..primary
    };
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: rerun,
    });
    rt.frame(0.0);
    key(&mut rt, Key::Enter, Mods { alt: true, ..rerun });
    assert_eq!(
        sent.borrow().len(),
        1,
        "repeat or an additional modifier cannot rerun"
    );
    tap(&mut rt, "sql-find-open");
    assert!(rt.state.query.active_editor.sql.find_input.focused);
    key(&mut rt, Key::Enter, rerun);
    assert_eq!(sent.borrow().len(), 1, "focused Find cannot rerun Results");
    key(&mut rt, Key::Escape, Mods::default());
    tap(&mut rt, "result-cell-0-0");
    key(&mut rt, Key::Enter, rerun);
    let second = {
        let sent = sent.borrow();
        assert_eq!(
            sent.len(),
            2,
            "Native explicit Shift+primary Enter reruns from the focused Result grid"
        );
        assert_eq!(sent[1].1, "SELECT 2");
        sent[1].0
    };
    deliver(&mut rt, second);
    tap(&mut rt, "sql-run");
    assert_eq!(
        sent.borrow().len(),
        3,
        "the explicit toolbar action remains available"
    );
}

#[test]
fn live_workspace_toolbar_new_query_keeps_the_current_postgres_database_without_running_sql() {
    struct CatalogOnly(&'static str);
    datazen_ui_api::default_desktop_ports!(CatalogOnly, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for CatalogOnly {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            panic!("the toolbar must not fetch saved profiles")
        }
    }

    impl datazen_ui_api::ports::QueryPort for CatalogOnly {
        fn native_query_database_context(&self) -> Option<QueryDatabaseContext> {
            Some(QueryDatabaseContext {
                current: NativeQueryDatabase {
                    connection_id: self.0.into(),
                    database: "default".into(),
                },
                choices: vec!["default".into(), "selected".into()],
            })
        }
    }

    impl datazen_ui_api::ports::TablePort for CatalogOnly {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("creating a draft must not read rows")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("creating a draft must not write rows")
        }
    }

    impl DesktopAdapter for CatalogOnly {
        fn begin_job(&mut self, _: AdapterJob) -> bool {
            panic!("creating a draft must not open a connection or execute SQL")
        }
    }

    let mut rt = runtime();
    rt.state.connection.desktop_connection = Some("saved-pg".into());
    rt.state.connection.desktop_catalog = Some(Catalog {
        databases: Vec::new(),
    });
    let original = rt.state.open_query_tab("Original").unwrap();
    let target = NativeQueryDatabase {
        connection_id: "saved-pg".into(),
        database: "selected".into(),
    };
    rt.state
        .query.query_database_targets
        .insert(original, target.clone());
    rt.state.query.active_editor.sql = sql_editor::SqlEditor::from_doc("SELECT 123;");
    rt.frame(0.0);
    rt.state.desktop = Box::new(CatalogOnly("stale-other-profile"));

    tap(&mut rt, "conn-toolbar-new-query");
    assert_eq!(
        rt.state.tabs.selected().map(|tab| tab.id),
        Some(original),
        "a foreign adapter scope must not fall back to a blank unscoped draft"
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 123;");

    rt.state.desktop = Box::new(CatalogOnly("saved-pg"));
    tap(&mut rt, "conn-toolbar-new-query");
    let new_tab = rt
        .state
        .tabs
        .selected()
        .expect("mounted toolbar opens a real Query tab");
    assert_ne!(new_tab.id, original);
    assert_eq!(new_tab.kind, TabKind::Query);
    assert_eq!(
        rt.state.query.query_database_targets.get(&new_tab.id),
        Some(&target)
    );
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");
    tap_tab(&mut rt, original);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 123;");
}

#[test]
fn primary_w_closes_clean_queries_and_prompts_for_unsaved_sql() {
    let mut rt = shortcut_runtime(QueryHost::DefaultKeymap);
    let a = rt.state.open_query_tab("A").unwrap();
    rt.frame(0.0);
    focus_query_editor(&mut rt);
    key(
        &mut rt,
        Key::Text("keep this draft".into()),
        Mods::default(),
    );
    rt.update(|state, _| {
        state.open_query_tab("B").unwrap();
    });
    let b = rt.state.tabs.selected().unwrap().id;
    assert_ne!(a, b);
    rt.frame(0.05);
    focus_query_editor(&mut rt);
    let primary = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        ..Mods::default()
    };
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    key(&mut rt, Key::Text(" ".into()), ctrl);
    assert!(rt.find("sql-completion").is_some());
    key(&mut rt, Key::Command('w'), primary);
    assert_eq!(rt.state.tabs.selected().unwrap().id, b);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "");
    assert!(rt.state.query.active_editor.sql.has_completion());
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Command('w'), primary);
    assert!(!rt.state.tabs.tabs().iter().any(|tab| tab.id == b));
    assert_eq!(rt.state.tabs.selected().unwrap().id, a);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "keep this draft");
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key),
        Some(format!("tab-{a}"))
    );
    focus_query_editor(&mut rt);
    key(&mut rt, Key::Command('w'), primary);
    assert_eq!(rt.state.tabs.selected().unwrap().id, a);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "keep this draft");
    rt.settle_all();
    assert!(rt.find("unsaved-query-save").is_some());
    tap(&mut rt, "unsaved-query-cancel");
    assert_eq!(rt.state.query.active_editor.sql.doc(), "keep this draft");
}

#[test]
fn primary_w_on_last_pristine_query_focuses_the_connected_home_new_query() {
    let mut rt = shortcut_runtime(QueryHost::DefaultKeymap);
    rt.state.connection.desktop_connection = Some("local".into());
    rt.state.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: "local".into(),
        name: "Local fixture".into(),
        engine: "sqlite".into(),
        host: None,
    }]);
    rt.state.connection.desktop_catalog = Some(Catalog { databases: vec![] });
    rt.state.connection.navigator_value_search_session_generation = Some(17);
    rt.state.open_query_tab("Only Query").unwrap();
    rt.frame(0.05);
    assert!(rt.find("home-quick-new-query").is_none());
    focus_query_editor(&mut rt);
    let primary = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        ..Mods::default()
    };
    key(&mut rt, Key::Command('w'), primary);
    assert!(rt.state.tabs.tabs().is_empty());
    assert!(rt.find("home-quick-new-query").is_some());
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
            .as_deref(),
        Some("home-quick-new-query")
    );
}
