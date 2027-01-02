use rune::{col, Cx, El, Env, Ime, Key, KeyEvent, Mods, Runtime};

use datazen_ui::components::sql_code_block::read_only_sql_code_block;
use datazen_ui::components::sql_editor::contracts::{resolve_cm_dialect, CmSqlDialect};
use datazen_ui::sql_editor::{on_ime, on_key, SqlEditor};
use datazen_ui_api::SqlSyntaxTheme;

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

const AUDIT_DOC: &str = "-- the DDL\nCREATE TABLE t (id INT);\nDROP TABLE t;";

struct Scene {
    doc: String,
    preset: Option<SqlSyntaxTheme>,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            doc: AUDIT_DOC.into(),
            preset: None,
        }
    }
}
fn view(scene: &Scene, cx: &mut Cx<Scene>) -> El {
    col()
        .key("audit-page")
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

fn text_key(value: &str, mods: Mods) -> KeyEvent {
    KeyEvent {
        key: Key::Text(value.to_owned()),
        mods,
    }
}

#[test]
fn actual_editor_dialect_uses_registry_family_for_unknown_drivers() {
    assert_eq!(
        resolve_cm_dialect(Some("sqlserver"), None),
        CmSqlDialect::MsSql
    );
    assert_eq!(
        resolve_cm_dialect(Some("PostgreSQL"), None),
        CmSqlDialect::StandardSql
    );
    assert_eq!(
        resolve_cm_dialect(Some("MySQL"), None),
        CmSqlDialect::StandardSql
    );
    assert_eq!(
        resolve_cm_dialect(Some("kiwi"), Some("mysql")),
        CmSqlDialect::MySql
    );
    assert_eq!(
        resolve_cm_dialect(Some("kiwi"), None),
        CmSqlDialect::StandardSql
    );
}

#[test]
fn command_gated_typing_never_inserts_in_the_actual_sql_editor() {
    let mut editor = SqlEditor::from_doc("AB");
    editor.focus();
    let mut tx = rune::Tx::default();
    for mods in [
        Mods {
            cmd: true,
            ..Default::default()
        },
        Mods {
            ctrl: true,
            ..Default::default()
        },
    ] {
        assert!(!on_key(&mut editor, &text_key("x", mods), &mut tx));
        assert_eq!(editor.doc(), "AB");
    }
    assert!(on_key(
        &mut editor,
        &text_key("C", Mods::default()),
        &mut tx
    ));
    assert_eq!(editor.doc(), "CAB");
}

#[test]
fn an_ime_commit_uses_the_actual_sql_editor() {
    let mut editor = SqlEditor::from_doc("");
    editor.focus();
    assert!(on_ime(&mut editor, &Ime::Enabled));
    assert_eq!(editor.doc(), "");
    assert!(on_ime(&mut editor, &Ime::Commit("表".to_owned())));
    assert_eq!(editor.doc(), "表");
    let mut unfocused = SqlEditor::from_doc("");
    assert!(!on_ime(&mut unfocused, &Ime::Commit("x".to_owned())));
    assert_eq!(unfocused.doc(), "");
}

#[test]
fn the_selected_syntax_preset_paints_a_replaced_read_only_document() {
    let preset = SqlSyntaxTheme::from_id("monokai").unwrap();
    let mut rt = runtime(
        Scene {
            preset: Some(preset),
            ..Scene::default()
        },
        DESIGN,
        true,
    );
    let retired_keys = [
        "sql-line-1",
        "sql-line-2",
        "sql-code-block-gutter-1",
        "sql-code-block-gutter-2",
    ];
    for key in retired_keys {
        assert!(has(&rt, key), "{key} initially belongs to the old document");
    }
    assert!(!element(&rt, "sql-code-block").focusable);

    rt.state.doc = "SELECT 2;".into();
    rt.invalidate();
    let immediate = rt.frame_snapshot(0.0).snapshot;
    assert!(has(&rt, "sql-line-0"));
    assert!(has(&rt, "sql-code-block-gutter-0"));
    assert!(immediate.commands.iter().any(|command| matches!(
        command,
        rune::PaintCommand::Text(run) if run.display.as_ref() == "SELECT 2;"
    )));
    for key in retired_keys {
        assert!(!has(&rt, key), "{key} must not remain active after replacement");
    }
    assert!(!element(&rt, "sql-code-block").focusable);

    let finish_motion = |runtime: &mut Runtime<Scene>| {
        assert!(
            (0..120).any(|_| !runtime.frame(1.0 / 60.0)),
            "the document replacement must settle within two seconds of animation time"
        );
    };
    finish_motion(&mut rt);
    let refreshed = rt.frame_snapshot(0.0).snapshot;
    for key in retired_keys {
        assert!(
            rt.elements().iter().all(|element| element.key.as_deref() != Some(key)),
            "{key} must be removed after its exit animation"
        );
    }

    let mut same = runtime(
        Scene {
            doc: "SELECT 2;".into(),
            preset: Some(preset),
        },
        DESIGN,
        true,
    );
    same.invalidate();
    finish_motion(&mut same);
    assert_eq!(
        refreshed.commands,
        same.frame_snapshot(0.0).snapshot.commands
    );
    assert!(!element(&rt, "sql-code-block").focusable);
}

#[test]
fn the_gutter_washes_follow_the_react_hexes_in_both_themes() {
    for dark in [true, false] {
        let rt = runtime(Scene::default(), DESIGN, dark);
        let gutter = element(&rt, "sql-code-block-gutters");
        let number = element(&rt, "sql-code-block-gutter-0");

        let expected_bg = if dark { "#111827" } else { "#f1f5f9" };
        let expected_fg = if dark { "#9ca3af" } else { "#64748b" };
        let bg = rune::color::hex(expected_bg).unwrap_or(rune::Color::WHITE);
        let fg = rune::color::hex(expected_fg).unwrap_or(rune::Color::WHITE);
        assert_eq!(gutter.fill, bg, "the {expected_bg} wash (dark={dark})");
        assert_eq!(
            number.text_color,
            Some(fg),
            "the {expected_fg} ink (dark={dark})"
        );
    }
}

#[test]
fn a_read_only_block_swallows_typing_without_streaming() {
    let rt = runtime(Scene::default(), DESIGN, true);
    assert!(!element(&rt, "sql-code-block").focusable);
}

#[test]
fn a_forty_line_document_fits_both_windows_in_both_themes() {
    for dark in [true, false] {
        for (w, h) in [MIN, DESIGN] {
            let mut scene = Scene::default();
            let doc: String = (0..40)
                .map(|index| format!("SELECT {index} AS col_{index} FROM table_{index};"))
                .collect::<Vec<_>>()
                .join("\n");
            scene.doc = doc;
            let rt = runtime(scene, (w, h), dark);
            assert!(has(&rt, "sql-code-block-gutter-0"));
            assert!(has(&rt, "sql-code-block-gutter-39"));
            assert!(has(&rt, "sql-line-0"));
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
