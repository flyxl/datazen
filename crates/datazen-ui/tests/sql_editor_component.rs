//! Exercise the Rune Kit field through the same application view as native Query.
//! Handle-specific contract tests below remain independent of its presentation.
#[path = "query_panel/workspace.rs"]
mod workspace;

use datazen_ui::components::sql_editor::{on_key, EditorEvent, ExecutionStatus, SqlEditorState};
use datazen_ui::sql_editor::SqlEditor;
use rune::{Key, KeyEvent, Mods, Tx};
use workspace::{click, rect, settle, with_query};

fn text_key(s: &str) -> KeyEvent {
    KeyEvent {
        key: Key::Text(s.to_string()),
        mods: Mods::default(),
    }
}

fn cmd_enter() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    }
}

fn cmd_shift_enter() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    }
}

fn cmd(ch: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(ch),
        mods: Mods::default(),
    }
}

#[derive(Default)]
struct Harness {
    state: SqlEditorState,
    events: Vec<EditorEvent>,
}

fn record(h: &mut Harness, ev: KeyEvent) {
    let (_, events) = on_key(&mut h.state, &ev, &mut Tx::default());
    h.events.extend(events);
}

#[test]
fn renders_expected_keys_with_content() {
    let sql = "SELECT 1;\nFROM x";
    with_query(sql, (960.0, 640.0), true, move |rt| {
        for key in [
            "sql-editor",
            "sql-editor-scroll",
            "query-code-editor-layout",
            "query-code-editor",
        ] {
            assert!(rt.presented(key).is_some(), "{key} is laid out");
        }
        assert_eq!(rt.state.sql.doc(), sql);
        assert!(rt.find("query-loading").is_none());
        assert!(rt.find("query-execution-status").is_none());
        assert!(rt.find("query-idle-hint").is_some());
    });
}

#[test]
fn empty_document_accepts_the_first_character_without_running() {
    with_query("", (960.0, 640.0), true, |rt| {
        assert_eq!(rt.state.sql.doc(), "");
        assert!(rt.find("query-idle-hint").is_some());
        click(rt, "query-code-editor");
        rt.key(text_key("S"));
        settle(rt);
        assert_eq!(rt.state.sql.doc(), "S");
        assert_eq!(rt.state.sql.main_head(), 1);
        assert!(rt.state.query_result_tabs.is_empty());
        assert!(rt.find("query-idle-hint").is_some());
    });
}

#[test]
fn executing_badge_appears_only_while_running() {
    with_query("SELECT 1;", (1440.0, 816.0), true, |rt| {
        rt.update(|s, _| s.query_loading = Some(s.query_generation));
        settle(rt);
        for key in [
            "query-execution-status",
            "query-execution-status-spinner",
            "query-loading",
            "query-loading-spinner",
        ] {
            assert!(rt.presented(key).is_some(), "running: {key}");
        }
        assert!(rt.find("sql-run").is_none());
        rt.update(|s, _| s.query_loading = None);
        settle(rt);
        assert!(rt.find("query-execution-status").is_none());
        assert!(rt.find("query-loading").is_none());
        assert!(rt.presented("sql-run").is_some());
    });
}

#[test]
fn geometry_two_sizes_two_appearances() {
    for size @ (width, height) in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            with_query("SELECT 1;\n-- two short lines", size, dark, move |rt| {
                for key in [
                    "query-editor-pane",
                    "sql-editor",
                    "sql-editor-scroll",
                    "query-code-editor-layout",
                    "query-code-editor",
                ] {
                    let [x, y, w, h] = rect(rt, key);
                    assert!(
                        x >= -0.5 && w > 0.0 && x + w <= width + 0.5,
                        "{key}: {x} + {w} in {size:?}"
                    );
                    assert!(
                        y >= -0.5 && h > 0.0 && y + h <= height + 0.5,
                        "{key}: {y} + {h} in {size:?}"
                    );
                }
                assert_eq!(rt.state.sql.doc().lines().count(), 2);
            });
        }
    }
}

#[test]
fn long_line_keeps_code_mirror_no_wrap_geometry() {
    let sql = format!("SELECT {} FROM t;", "very_long_column_".repeat(40));
    let original = sql.clone();
    with_query(&sql, (960.0, 640.0), true, move |rt| {
        let content = rect(rt, "sql-editor-scroll");
        let viewport = rect(rt, "scroll-x");
        assert!(content[2] <= 960.0);
        assert!(viewport[2] > 0.0 && viewport[2] <= content[2]);
        assert_eq!(rt.state.sql.doc(), original);
        assert_eq!(rt.state.sql.doc().lines().count(), 1);
        let pane = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("code-pane"))
            .unwrap();
        assert!(
            pane.rect[2] > viewport[2],
            "unwrapped document must scroll horizontally"
        );
    });
}

#[test]
fn pressing_the_surface_focuses_the_editor() {
    with_query("SELECT 1;", (960.0, 640.0), true, |rt| {
        assert!(!rt.state.sql.focused());
        click(rt, "query-code-editor");
        assert!(rt.state.sql.focused());
        assert!(rt
            .elements()
            .into_iter()
            .any(|item| !item.exiting && item.focused && item.path.contains("query-code-editor")));
        let at = rt.state.sql.main_head();
        rt.key(text_key("x"));
        settle(rt);
        assert_eq!(rt.state.sql.main_head(), at + 1);
        assert_eq!(&rt.state.sql.doc()[at..at + 1], "x");
    });
}

#[test]
fn completion_list_click_accepts_the_item() {
    with_query("", (960.0, 640.0), true, |rt| {
        click(rt, "query-code-editor");
        for ch in ["S", "E", "L"] {
            rt.key(text_key(ch));
            rt.frame(0.05);
        }
        settle(rt);
        assert_eq!(rt.state.sql.doc(), "SEL");
        let candidate = rt.state.sql.completion_items()[0].clone();
        assert!(candidate.starts_with("SEL"));
        assert!(rt.presented("sql-completion").is_some());
        click(rt, "sql-completion-item-0");
        assert!(rt.state.sql.completion_items().is_empty());
        assert!(rt.find("sql-completion").is_none());
        assert_eq!(rt.state.sql.doc(), candidate);
        assert!(rt.state.sql.focused());
        assert!(rt.state.query_result_tabs.is_empty());
    });
}

// ---- 3. Handle surface (contracts.ts SqlEditorHandle) ---------------------

#[test]
fn insert_at_replaces_an_empty_document() {
    let mut s = SqlEditorState::default();
    s.insert_at("SELECT 1;", None);
    assert_eq!(s.get_document(), "SELECT 1;");
    assert_eq!(s.get_cursor_offset(), 9, "the caret lands after the text");
}

#[test]
fn insert_at_pads_with_blank_lines_between_statements() {
    let mut s = SqlEditorState::default();
    s.set_value("SELECT 1;");
    s.insert_at("SELECT 2;", None);
    assert_eq!(s.get_document(), "SELECT 1;\n\nSELECT 2;");

    let mut s = SqlEditorState::default();
    s.set_value("SELECT 1;\n");
    s.insert_at("SELECT 2;", None);
    assert_eq!(
        s.get_document(),
        "SELECT 1;\n\nSELECT 2;",
        "a single trailing newline gets one more, so statements stay blank-line separated"
    );

    let mut s = SqlEditorState::default();
    s.set_value("SELECT 1;\n\n");
    s.insert_at("SELECT 2;", None);
    assert_eq!(
        s.get_document(),
        "SELECT 1;\n\nSELECT 2;",
        "two trailing newlines need no padding"
    );
}

#[test]
fn insert_at_position_inserts_between_with_padding() {
    let mut s = SqlEditorState::default();
    s.set_value("AA\nBB");
    s.insert_at("X", Some(3));
    // React pads both sides: before ends with one \n (prefix \n), after does
    // not start with \n (suffix \n\n) — exactly the dispatch in the handle.
    assert_eq!(s.get_document(), "AA\n\nX\n\nBB");
}

#[test]
fn raw_insert_clamps_the_position() {
    let mut s = SqlEditorState::default();
    s.set_value("ab");
    s.raw_insert("X", 99);
    assert_eq!(s.get_document(), "abX");
    let mut s = SqlEditorState::default();
    s.set_value("ab");
    s.raw_insert("X", 1);
    assert_eq!(s.get_document(), "aXb");
    assert_eq!(s.get_cursor_offset(), 2);
}

#[test]
fn toggle_line_comment_adds_then_strips() {
    let mut s = SqlEditorState::default();
    s.set_value("SELECT 1;\nSELECT 2;");
    s.editor.set_main_selection(0, 20);
    s.toggle_line_comment();
    assert_eq!(s.get_document(), "-- SELECT 1;\n-- SELECT 2;");
    // The replaced region ends up selected, as in React.
    assert_eq!(s.get_selection(), "-- SELECT 1;\n-- SELECT 2;");

    s.toggle_line_comment();
    assert_eq!(
        s.get_document(),
        "SELECT 1;\nSELECT 2;",
        "all-commented strips the prefix"
    );
}

#[test]
fn toggle_line_comment_targets_the_caret_line_only() {
    let mut s = SqlEditorState::default();
    s.set_value("SELECT 1;\nSELECT 2;\nSELECT 3;");
    s.editor.set_main_caret(11); // start of line 2
    s.toggle_line_comment();
    assert_eq!(s.get_document(), "SELECT 1;\n-- SELECT 2;\nSELECT 3;");
}

#[test]
fn toggle_line_comment_prefixes_the_line_start_like_react() {
    // React's add branch is `-- ${l}` on the whole line: the indent is not
    // preserved on ADD (only the strip regex `^(\s*)-- ?` keeps it).
    let mut s = SqlEditorState::default();
    s.set_value("  SELECT 1;\n\n  SELECT 2;");
    s.editor.set_main_selection(0, 24);
    s.toggle_line_comment();
    assert_eq!(s.get_document(), "--   SELECT 1;\n\n--   SELECT 2;");
    // Stripping DOES keep the indent (`^(\s*)-- ?`).
    s.editor.set_main_selection(0, 28);
    s.toggle_line_comment();
    assert_eq!(s.get_document(), "  SELECT 1;\n\n  SELECT 2;");
}

#[test]
fn format_document_formats_selection_or_whole_doc() {
    let mut s = SqlEditorState::default();
    s.set_value("select one");
    let formatted = s.format_document(&|text| format!("FORMATTED[{text}]"));
    assert!(formatted, "the injected formatter ran");
    assert_eq!(s.get_document(), "FORMATTED[select one]");

    // A selection formats only the selection.
    let mut s = SqlEditorState::default();
    s.set_value("aaaa bbbb");
    s.editor.set_main_selection(5, 9);
    assert!(s.format_document(&|text| format!("<{text}>")));
    assert_eq!(s.get_document(), "aaaa <bbbb>");
    assert_eq!(s.get_selection(), "<bbbb>");

    // A formatter that returns the input unchanged is a no-op.
    let mut s = SqlEditorState::default();
    s.set_value("same");
    assert!(!s.format_document(&|text| text.to_string()));
    assert_eq!(s.get_document(), "same");
}

#[test]
fn insert_snippet_replaces_the_selection() {
    let mut s = SqlEditorState::default();
    s.set_value("SELECT 1;");
    s.editor.set_main_selection(0, 8);
    s.insert_snippet("SELECT * FROM t");
    assert_eq!(s.get_document(), "SELECT * FROM t;");
    assert_eq!(s.get_cursor_offset(), 15, "caret after the template");
}

#[test]
fn set_value_bumps_the_document_version_only_on_change() {
    let mut s = SqlEditorState::default();
    assert_eq!(s.get_document_version(), 0);
    s.set_value("A");
    assert_eq!(
        s.get_document_version(),
        1,
        "external replacement bumps the version"
    );
    s.set_value("A");
    assert_eq!(
        s.get_document_version(),
        1,
        "an unchanged value is not dispatched"
    );
    // User typing never bumps the version (React only bumps in the [value] effect).
    s.focus();
    let _ = on_key(&mut s, &text_key("B"), &mut Tx::default());
    assert_eq!(s.get_document(), "AB");
    assert_eq!(s.get_document_version(), 1);
}

#[test]
fn execution_mark_pins_the_document_version() {
    let mut s = SqlEditorState::default();
    s.set_value("SELECT pg_sleep(1);");
    s.set_execution(ExecutionStatus::Running, Some((0, 18)));
    let mark = s.execution_mark().unwrap();
    assert_eq!(mark.target_range, Some((0, 18)));
    assert_eq!(
        mark.document_version, 1,
        "the mark pins the version at start"
    );

    s.set_execution(ExecutionStatus::Cancelling, None);
    assert!(s.execution_mark().is_none(), "cancelling clears like idle");

    s.set_execution(ExecutionStatus::Running, None);
    assert!(s.execution_mark().is_some());
    s.set_execution(ExecutionStatus::Idle, None);
    assert!(s.execution_mark().is_none());
}

// ---- 4. Update listener + base keymap (on_key) -----------------------------

#[test]
fn base_keymap_shortcuts_fire_events() {
    let mut s = SqlEditorState::default();
    s.focus();
    let (consumed, events) = on_key(&mut s, &cmd_enter(), &mut Tx::default());
    assert!(consumed);
    assert_eq!(events, vec![EditorEvent::Execute]);

    let (consumed, events) = on_key(&mut s, &cmd_shift_enter(), &mut Tx::default());
    assert!(consumed);
    assert_eq!(events, vec![EditorEvent::ExecuteAll]);

    let (consumed, events) = on_key(&mut s, &cmd('s'), &mut Tx::default());
    assert!(consumed);
    assert_eq!(events, vec![EditorEvent::SaveQuery]);
}

#[test]
fn shortcuts_need_focus() {
    let mut s = SqlEditorState::default();
    let (consumed, events) = on_key(&mut s, &cmd_enter(), &mut Tx::default());
    assert!(!consumed, "an unfocused editor lets the host see the key");
    assert!(events.is_empty());
}

#[test]
fn typing_reports_change_and_selection_events() {
    let mut s = SqlEditorState::default();
    s.focus();
    let (_, events) = on_key(&mut s, &text_key("a"), &mut Tx::default());
    assert_eq!(events, vec![EditorEvent::Changed("a".to_string())]);

    // Selecting text reports the selection (Shift+arrows are engine moves;
    // set a selection directly and edit to observe the selection event).
    let mut s = SqlEditorState::default();
    s.set_value("hello");
    s.focus();
    s.editor.set_main_selection(0, 5);
    let (_, events) = on_key(&mut s, &text_key("x"), &mut Tx::default());
    assert_eq!(
        events,
        vec![
            EditorEvent::Changed("x".to_string()),
            EditorEvent::SelectionChanged(String::new()),
        ],
        "replacing a selection reports the new empty selection"
    );
    assert_eq!(s.get_document(), "x");
}

#[test]
fn qualified_path_events_follow_the_caret() {
    let mut h = Harness::default();
    h.state.focus();
    // "db." — a dangling qualified prefix reports [db].
    for ch in ['d', 'b', '.'] {
        record(&mut h, text_key(&ch.to_string()));
    }
    assert!(h
        .events
        .iter()
        .any(|e| matches!(e, EditorEvent::QualifiedPath(p) if p == &vec!["db".to_string()])));

    // "db.users" — the parents are still [db] (users is the leaf), so the
    // update listener stays quiet: no new QualifiedPath event.
    h.events.clear();
    for ch in ['u', 's', 'e', 'r', 's'] {
        record(&mut h, text_key(&ch.to_string()));
    }
    assert!(
        !h.events
            .iter()
            .any(|e| matches!(e, EditorEvent::QualifiedPath(_))),
        "completing the leaf segment does not change the parents"
    );

    // "db.users." — a second dangling dot deepens the path to [db, users].
    h.events.clear();
    record(&mut h, text_key("."));
    assert!(h
        .events
        .iter()
        .any(|e| matches!(e, EditorEvent::QualifiedPath(p)
            if p == &vec!["db".to_string(), "users".to_string()])));
    assert_eq!(
        h.state.last_parents(),
        vec!["db".to_string(), "users".to_string()]
    );
}

#[test]
fn mount_parents_seed_the_last_parents_ref() {
    let editor = SqlEditor::from_doc("SELECT * FROM analytics.public.users");
    let mut s = SqlEditorState::new(editor);
    s.editor.set_main_caret(31); // inside "public"
    let parents = datazen_ui::components::sql_editor::parse_qualified_path_parents(
        s.get_document(),
        s.get_cursor_offset(),
    );
    assert_eq!(
        parents,
        vec!["analytics".to_string(), "public".to_string()],
        "the caret inside `public` makes users the leaf, analytics+public the parents"
    );
    // The mount seeding used the initial caret (offset 0): no parents there.
    assert_eq!(s.mount_parents(), Vec::<String>::new());
}

// ---- 5. Pure helpers (lib ports) -------------------------------------------

#[test]
fn parse_qualified_path_parents_cases() {
    let p = |text: &str, pos: usize| {
        datazen_ui::components::sql_editor::parse_qualified_path_parents(text, pos)
    };
    // db.schema.table with the caret at the end: the table is dropped.
    assert_eq!(p("db.public.users", 15), vec!["db", "public"]);
    // Dangling dot: everything before it.
    assert_eq!(p("db.public.", 10), vec!["db", "public"]);
    // Single segment: no parents.
    assert_eq!(p("users", 5), Vec::<String>::new());
    // Inside quotes: no parents.
    assert_eq!(p("'db.users'", 4), Vec::<String>::new());
    // Empty doc.
    assert_eq!(p("", 0), Vec::<String>::new());
}

#[test]
fn toggle_sql_line_comment_rules() {
    // Adds to non-empty lines only.
    assert_eq!(
        datazen_ui::components::sql_editor::toggle_sql_line_comments("a\n\nb"),
        "-- a\n\n-- b"
    );
    // Strips when every non-empty line is commented.
    assert_eq!(
        datazen_ui::components::sql_editor::toggle_sql_line_comments("-- a\n\n  -- b"),
        "a\n\n  b"
    );
    // Mixed: still adds (React only strips when ALL non-empty lines match).
    assert_eq!(
        datazen_ui::components::sql_editor::toggle_sql_line_comments("-- a\nb"),
        "-- -- a\n-- b"
    );
}
