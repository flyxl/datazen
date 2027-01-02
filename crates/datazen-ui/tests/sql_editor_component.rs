#[path = "query_panel/workspace.rs"]
mod workspace;

use rune::{Key, KeyEvent, Mods};
use workspace::{click, rect, settle, with_query};

fn text_key(s: &str) -> KeyEvent {
    KeyEvent {
        key: Key::Text(s.to_string()),
        mods: Mods::default(),
    }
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
        assert_eq!(rt.state.query.active_editor.sql.doc(), sql);
        assert!(rt.find("query-loading").is_none());
        assert!(rt.find("query-execution-status").is_none());
        assert!(rt.find("query-idle-hint").is_some());
    });
}

#[test]
fn empty_document_accepts_the_first_character_without_running() {
    with_query("", (960.0, 640.0), true, |rt| {
        assert_eq!(rt.state.query.active_editor.sql.doc(), "");
        assert!(rt.find("query-idle-hint").is_some());
        click(rt, "query-code-editor");
        rt.key(text_key("S"));
        settle(rt);
        assert_eq!(rt.state.query.active_editor.sql.doc(), "S");
        assert_eq!(rt.state.query.active_editor.sql.main_head(), 1);
        assert!(rt.state.query.active_editor.results.tabs.is_empty());
        assert!(rt.find("query-idle-hint").is_some());
    });
}

#[test]
fn executing_badge_appears_only_while_running() {
    with_query("SELECT 1;", (1440.0, 816.0), true, |rt| {
        rt.update(|s, _| s.query.query_loading = Some(s.query.query_generation));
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
        rt.update(|s, _| s.query.query_loading = None);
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
                assert_eq!(rt.state.query.active_editor.sql.doc().lines().count(), 2);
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
        assert_eq!(rt.state.query.active_editor.sql.doc(), original);
        assert_eq!(rt.state.query.active_editor.sql.doc().lines().count(), 1);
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
        assert!(!rt.state.query.active_editor.sql.focused());
        click(rt, "query-code-editor");
        assert!(rt.state.query.active_editor.sql.focused());
        assert!(rt
            .elements()
            .into_iter()
            .any(|item| !item.exiting && item.focused && item.path.contains("query-code-editor")));
        let at = rt.state.query.active_editor.sql.main_head();
        rt.key(text_key("x"));
        settle(rt);
        assert_eq!(rt.state.query.active_editor.sql.main_head(), at + 1);
        assert_eq!(&rt.state.query.active_editor.sql.doc()[at..at + 1], "x");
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
        assert_eq!(rt.state.query.active_editor.sql.doc(), "SEL");
        let candidate = rt.state.query.active_editor.sql.completion_items()[0].clone();
        assert!(candidate.starts_with("SEL"));
        assert!(rt.presented("sql-completion").is_some());
        click(rt, "sql-completion-item-0");
        assert!(rt.state.query.active_editor.sql.completion_items().is_empty());
        assert!(rt.find("sql-completion").is_none());
        assert_eq!(rt.state.query.active_editor.sql.doc(), candidate);
        assert!(rt.state.query.active_editor.sql.focused());
        assert!(rt.state.query.active_editor.results.tabs.is_empty());
    });
}

#[test]
fn a_workspace_comment_can_be_undone_without_executing_or_losing_focus() {
    with_query("", (960.0, 640.0), false, |rt| {
        click(rt, "query-code-editor");
        rt.key(text_key("SELECT 1"));
        settle(rt);
        for (key, expected) in [('/', "-- SELECT 1"), ('z', "SELECT 1")] {
            rt.key(KeyEvent {
                key: Key::Command(key),
                mods: Mods {
                    cmd: true,
                    ..Mods::default()
                },
            });
            settle(rt);
            assert_eq!(rt.state.query.active_editor.sql.doc(), expected);
            assert!(rt.state.query.active_editor.sql.focused());
            assert!(rt.state.query.active_editor.results.tabs.is_empty());
        }
    });
}

#[test]
fn toggle_sql_line_comment_rules() {
    for (before, expected) in [
        ("a\n\nb", "-- a\n\n-- b"),
        ("-- a\n\n  -- b", "a\n\n  b"),
        ("-- a\nb", "-- -- a\n-- b"),
    ] {
        with_query(before, (960.0, 640.0), false, move |rt| {
            click(rt, "query-code-editor");
            rt.update(|state, _| state.query.active_editor.sql.set_main_selection(0, before.len()));
            settle(rt);
            for (key, text) in [('/', expected), ('z', before)] {
                rt.key(KeyEvent {
                    key: Key::Command(key),
                    mods: Mods { cmd: true, ..Mods::default() },
                });
                settle(rt);
                assert_eq!(rt.state.query.active_editor.sql.doc(), text);
                assert!(rt.state.query.active_editor.sql.focused());
                assert!(rt.state.query.active_editor.results.tabs.is_empty());
            }
        });
    }
}
