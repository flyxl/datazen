use rune::{col, Cx, El, Env, Key, KeyEvent, Mods, Runtime, Tx};

use datazen_ui::components::sql_code_block::read_only_sql_code_block;
use datazen_ui::components::sql_editor::contracts::{resolve_cm_dialect, CmSqlDialect};
use datazen_ui::sql_editor::{on_key, SqlEditor};
use datazen_ui_api::SqlSyntaxTheme;

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

const DOC: &str = "SELECT 'hello';\n-- a comment\nFROM users";

struct Scene {
    doc: String,
    preset: Option<SqlSyntaxTheme>,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            doc: DOC.into(),
            preset: None,
        }
    }
}
fn view(scene: &Scene, cx: &mut Cx<Scene>) -> El {
    col()
        .key("page")
        .w_full()
        .h_full()
        .padding(24.0)
        .child(read_only_sql_code_block(
            &scene.doc,
            scene.preset,
            cx.system_dark(),
        ))
}

fn runtime(scene: Scene, size: (f32, f32), dark: bool) -> Runtime<Scene> {
    let mut rt = Runtime::new(
        scene,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn has<S: 'static>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn element<S: 'static>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key}: is laid out"))
}

fn text_key(value: &str) -> KeyEvent {
    KeyEvent {
        key: Key::Text(value.to_owned()),
        mods: Mods::default(),
    }
}

fn plain_key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

#[test]
fn actual_editor_registry_resolves_supported_dialects() {
    for (raw, expected) in [
        ("postgresql", CmSqlDialect::PostgreSql),
        ("mysql", CmSqlDialect::MySql),
        ("mariadb", CmSqlDialect::MariaSql),
        ("sqlite", CmSqlDialect::Sqlite),
        ("sqlserver", CmSqlDialect::MsSql),
        ("kiwi", CmSqlDialect::StandardSql),
        ("", CmSqlDialect::StandardSql),
    ] {
        assert_eq!(resolve_cm_dialect(Some(raw), None), expected);
    }
    assert_eq!(
        resolve_cm_dialect(Some("postgresql"), None).react_name(),
        "PostgreSQL"
    );
}

#[test]
fn the_selected_syntax_preset_paints_the_actual_read_only_block() {
    let mut a = runtime(
        Scene {
            preset: Some(SqlSyntaxTheme::DEFAULT),
            ..Scene::default()
        },
        DESIGN,
        true,
    );
    let mut b = runtime(
        Scene {
            preset: Some(SqlSyntaxTheme::from_id("monokai").unwrap()),
            ..Scene::default()
        },
        DESIGN,
        true,
    );
    a.invalidate();
    b.invalidate();
    let default = a.frame_snapshot(0.0).snapshot;
    let selected = b.frame_snapshot(0.0).snapshot;
    assert!(default
        .commands
        .iter()
        .any(|command| matches!(command, rune::PaintCommand::Text(_))));
    assert_ne!(default.commands, selected.commands);
    assert_eq!(a.state.doc, b.state.doc);
}

#[test]
fn actual_sql_editor_typing_and_delete_keep_the_document() {
    let mut editor = SqlEditor::from_doc("");
    let mut tx = Tx::default();
    assert!(!on_key(&mut editor, &text_key("S"), &mut tx));
    assert_eq!(editor.doc(), "");
    editor.focus();
    for (event, expected) in [
        (text_key("S"), "S"),
        (text_key("Q"), "SQ"),
        (plain_key(Key::Enter), "SQ\n"),
        (plain_key(Key::Backspace), "SQ"),
    ] {
        assert!(on_key(&mut editor, &event, &mut tx));
        assert_eq!(editor.doc(), expected);
    }
}

#[test]
fn the_block_mounts_the_gutter_and_the_line_rows() {
    let scene = Scene::default();
    let rt = runtime(scene, DESIGN, true);
    assert!(has(&rt, "sql-code-block"));
    assert!(has(&rt, "sql-code-block-gutters"));
    assert!(has(&rt, "sql-code-block-gutter-0"));
    assert!(has(&rt, "sql-code-block-gutter-1"));
    assert!(has(&rt, "sql-code-block-gutter-2"));
    assert!(!has(&rt, "sql-code-block-gutter-3"));
    assert!(has(&rt, "sql-code-block-content"));
    assert!(has(&rt, "sql-line-0"));
    assert!(has(&rt, "sql-line-2"));
    let numbers: Vec<String> = [
        "sql-code-block-gutter-0",
        "sql-code-block-gutter-1",
        "sql-code-block-gutter-2",
    ]
    .iter()
    .map(|key| element(&rt, key).text.unwrap_or_default())
    .collect();
    assert_eq!(
        numbers,
        vec!["1".to_owned(), "2".to_owned(), "3".to_owned()]
    );
}

#[test]
fn a_read_only_block_is_inert() {
    let scene = Scene::default();
    let rt = runtime(scene, DESIGN, true);
    let root = element(&rt, "sql-code-block");
    assert!(!root.focusable);
    assert!(has(&rt, "sql-line-0"));
}

#[test]
fn the_block_fits_both_windows_in_both_themes() {
    for dark in [true, false] {
        for (w, h) in [MIN, DESIGN] {
            let mut scene = Scene::default();
            scene.doc = "SELECT a_long_column_name, another_long_column FROM a_table WHERE x = 'value';\n-- comment\n".into();
            let rt = runtime(scene, (w, h), dark);
            let outside: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| {
                    if e.virtual_extent {
                        return false;
                    }
                    let v = e.visible;
                    if v[2] <= 0.0 || v[3] <= 0.0 {
                        return false;
                    }
                    v[0] < -0.5 || v[1] < -0.5 || v[0] + v[2] > w + 0.5 || v[1] + v[3] > h + 0.5
                })
                .map(|e| format!("{:?}", e.key.clone().unwrap_or(e.path.clone())))
                .collect();
            assert!(
                outside.is_empty(),
                "dark={dark} {w}x{h}: out of window: {outside:?}"
            );
        }
    }
}
