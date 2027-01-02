
use rune::{Cx, El, Env, Runtime};

use datazen_ui::components::ai::ai_code_block::AiCodeBlock;
use datazen_ui::components::ai::ai_code_block_state::{
    is_sql_code_block, looks_like_sql, AiCodeBlockProps, AiCodeBlockState, SqlDialect,
};
use datazen_ui::i18n::t;

const PREFIX: &str = "ai-code-block";
const LONG_SQL: &str =
    "SELECT very_long_column_name_1, very_long_column_name_2, very_long_column_name_3 FROM some_very_long_table_name WHERE some_condition = 'some very long value' ORDER BY created_at DESC LIMIT 100";

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

#[derive(Default)]
struct Scene {
    props: AiCodeBlockProps,
    state: AiCodeBlockState,
    inserts: Vec<String>,
    runs: Vec<(String, String)>,
    new_queries: Vec<String>,
    copies: Vec<(String, u64)>,
    dark: bool,
}

impl Scene {
    fn sql() -> Self {
        Self {
            props: AiCodeBlockProps::new("sql", "SELECT 1"),
            state: AiCodeBlockState::new("postgresql"),
            dark: true,
            ..Self::default()
        }
    }

    fn with_props(props: AiCodeBlockProps) -> Self {
        let dialect = props.sql_dialect.value().to_owned();
        Self {
            props,
            state: AiCodeBlockState::new(&dialect),
            dark: true,
            ..Self::default()
        }
    }
}

fn view(scene: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    let page = AiCodeBlock::<Scene>::new(
        scene.props.clone(),
        |s: &Scene| s.state.clone(),
        |s: &mut Scene| s.state.toggle_fullscreen(),
        |s: &mut Scene, dialect| s.state.set_dialect(dialect),
        |s: &mut Scene| s.state.toggle_dialect_open(),
        |s: &mut Scene| s.state.close_dialect(),
        |s: &mut Scene| s.state.copy_pressed(),
    )
    .on_insert_sql(|s: &mut Scene, code| s.inserts.push(code))
    .on_run_code(|s: &mut Scene, code, language| s.runs.push((code, language)))
    .on_new_query(|s: &mut Scene, code| s.new_queries.push(code))
    .on_copy(|s: &mut Scene, code, request| s.copies.push((code, request)))
    .build(scene, scene.dark, &mut layer);
    rune_kit::root(page, layer)
}

fn mount(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, view, size, env(dark));
    rt.frame(0.0);
    rt
}

fn maybe<S>(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    maybe(rt, key).is_some()
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    maybe(rt, key).and_then(|e| e.text).unwrap_or_default()
}

fn label_of<S>(rt: &Runtime<S>, key: &str) -> String {
    maybe(rt, key).and_then(|e| e.label).unwrap_or_default()
}

fn texts<S>(rt: &Runtime<S>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn assert_no_horizontal_overflow<S>(rt: &Runtime<S>, w: f32, h: f32, label: &str) {
    let mut outside = Vec::new();
    for e in rt.elements() {
        let Some(key) = e.key.as_deref() else {
            continue;
        };
        if !key.starts_with(PREFIX) {
            continue;
        }
        let [x, _y, ew, _eh] = if key == "ai-code-block-code" {
            if e.rect[2] > w {
                assert!(e.visible[2] > 0.0 && e.visible[2] < e.rect[2]);
                assert_eq!(e.text.as_deref(), Some(LONG_SQL));
            }
            e.visible
        } else {
            e.rect
        };
        if x < -0.5 || x + ew > w + 0.5 {
            outside.push(format!("{key} {:?}", e.rect));
        }
    }
    assert!(
        outside.is_empty(),
        "{label}: {} node(s) out of {w}x{h}: {outside:?}",
        outside.len()
    );
}


#[test]
fn audit_inline_icon_only_buttons_have_no_text_label_nodes() {
    let rt = mount(Scene::sql(), (960.0, 640.0));
    assert_eq!(
        text_of(&rt, "ai-code-block-insert-label"),
        t("chat.insertSql")
    );
    for action in ["run", "new-query", "copy", "fullscreen-toggle"] {
        assert!(
            !has_key(&rt, &format!("ai-code-block-{action}-label")),
            "inline {action} must not mount a text label node"
        );
    }
    assert_eq!(label_of(&rt, "ai-code-block-run"), t("chat.runCode"));
    assert_eq!(label_of(&rt, "ai-code-block-new-query"), t("chat.newQuery"));
    assert_eq!(label_of(&rt, "ai-code-block-copy"), t("chat.copyCode"));
    assert_eq!(
        label_of(&rt, "ai-code-block-fullscreen-toggle"),
        t("chat.fullscreen")
    );
}

#[test]
fn audit_fullscreen_text_labels_match_react_for_four_of_five_actions() {
    let mut rt = mount(Scene::sql(), (960.0, 640.0));
    click(&mut rt, "ai-code-block-fullscreen-toggle");
    for (action, key) in [
        ("run", "chat.runCode"),
        ("insert", "chat.insertSql"),
        ("new-query", "chat.newQuery"),
        ("copy", "chat.copyCode"),
    ] {
        assert_eq!(
            text_of(&rt, &format!("ai-code-block-{action}-label")),
            t(key),
            "fullscreen {action} shows its text label, as React does"
        );
    }
}


#[test]
fn audit_fullscreen_toggle_shows_text_label_unlike_react() {
    let mut rt = mount(Scene::sql(), (960.0, 640.0));
    click(&mut rt, "ai-code-block-fullscreen-toggle");
    assert_eq!(
        text_of(&rt, "ai-code-block-fullscreen-toggle-label"),
        t("chat.exitFullscreen"),
        "current Rune behaviour: fullscreen toggle shows text"
    );
    assert_eq!(
        label_of(&rt, "ai-code-block-fullscreen-toggle"),
        t("chat.exitFullscreen")
    );
}


fn assert_sql_scroll(rt: &mut Runtime<Scene>) {
    let (x, y) = rt.find("ai-code-block-content").unwrap();
    rt.wheel_xy(x, y, -100.0, 0.0);
    rt.frame(0.15);
    let code = maybe(rt, "ai-code-block-code").unwrap();
    assert!(code.scrolled[0] > 0.0, "{:?} {:?}", code.rect, code.visible);
    assert_eq!(code.text.as_deref(), Some(LONG_SQL));
}

#[test]
fn audit_long_sql_line_does_not_overflow_inline() {
    let scene = Scene::with_props(AiCodeBlockProps::new("sql", LONG_SQL));
    let mut rt = mount(scene, (480.0, 320.0));
    assert_eq!(text_of(&rt, "ai-code-block-code"), LONG_SQL);
    assert_no_horizontal_overflow(&rt, 480.0, 320.0, "long sql inline 480");
    assert_sql_scroll(&mut rt);
    let scene = Scene::with_props(AiCodeBlockProps::new("sql", LONG_SQL));
    let mut rt = mount(scene, (960.0, 640.0));
    assert_no_horizontal_overflow(&rt, 960.0, 640.0, "long sql inline 960");
    assert_sql_scroll(&mut rt);
}

#[test]
fn audit_long_sql_line_fullscreen_at_960() {
    let mut scene = Scene::with_props(AiCodeBlockProps::new("sql", LONG_SQL));
    scene.state.fullscreen = true;
    let mut rt = mount(scene, (960.0, 640.0));
    assert!(has_key(&rt, "ai-code-block-fullscreen"));
    assert_eq!(text_of(&rt, "ai-code-block-code"), LONG_SQL);
    assert_no_horizontal_overflow(&rt, 960.0, 640.0, "long sql fullscreen 960");
    assert_sql_scroll(&mut rt);
}


#[test]
fn audit_sql_detection_edges_tab_crlf_and_first_line_only() {
    assert!(looks_like_sql("SELECT\t1"));
    assert!(looks_like_sql("SELECT 1\r\nFROM t"));
    assert!(!looks_like_sql("\nSELECT 1"));
    assert!(!looks_like_sql(" \n SELECT 1"));
    assert!(looks_like_sql("SELECT\u{e9} FROM t"));
    assert!(!looks_like_sql("SELECT1"));
}

#[test]
fn audit_bom_prefixed_first_line_is_not_sql_in_rune() {
    assert!(!looks_like_sql("\u{feff}SELECT 1"));
}

#[test]
fn audit_postgres_tag_is_sql_but_not_a_dialect_value() {
    assert!(is_sql_code_block("postgres", "print('hi')"));
    assert_eq!(SqlDialect::from_value("postgres"), None);
    assert_eq!(
        AiCodeBlockState::new("postgres").selected_dialect,
        SqlDialect::PostgreSql
    );
}

#[test]
fn audit_empty_code_block_renders_with_code_label() {
    let scene = Scene::with_props(AiCodeBlockProps::new("", ""));
    let rt = mount(scene, (960.0, 640.0));
    assert!(has_key(&rt, PREFIX));
    assert_eq!(text_of(&rt, "ai-code-block-label"), "CODE");
    assert_eq!(text_of(&rt, "ai-code-block-code"), "");
    assert!(!has_key(&rt, "ai-code-block-run"));
    assert!(has_key(&rt, "ai-code-block-copy"));
}


#[test]
fn audit_dialect_survives_the_fullscreen_swap() {
    let mut rt = mount(Scene::sql(), (960.0, 640.0));
    click(&mut rt, "ai-code-block-dialect-field-trigger");
    click(&mut rt, "option1");
    assert_eq!(rt.state.state.selected_dialect, SqlDialect::MySql);
    click(&mut rt, "ai-code-block-fullscreen-toggle");
    assert_eq!(rt.state.state.selected_dialect, SqlDialect::MySql);
    assert!(has_key(&rt, "ai-code-block-dialect-field-trigger"));
    click(&mut rt, "ai-code-block-fullscreen-toggle");
    assert_eq!(rt.state.state.selected_dialect, SqlDialect::MySql);
}

#[test]
fn audit_show_actions_false_fullscreen_still_shows_actions() {
    let mut scene = Scene::with_props(AiCodeBlockProps::new("sql", "SELECT 1").show_actions(false));
    scene.state.fullscreen = true;
    let rt = mount(scene, (960.0, 640.0));
    assert!(has_key(&rt, "ai-code-block-fullscreen"));
    assert!(has_key(&rt, "ai-code-block-copy"));
    assert!(has_key(&rt, "ai-code-block-run"));
    assert!(has_key(&rt, "ai-code-block-fullscreen-toggle"));
}

#[test]
fn audit_stale_expiry_cannot_clear_a_newer_copy_in_a_mounted_scene() {
    let mut rt = mount(Scene::sql(), (960.0, 640.0));
    click(&mut rt, "ai-code-block-copy");
    assert!(rt.state.state.copied);
    click(&mut rt, "ai-code-block-copy");
    assert_eq!(rt.state.state.copy_request, 2);
    assert!(!rt.state.state.expire_copy_feedback(1));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.state.copied);
    assert!(rt.state.state.expire_copy_feedback(2));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.state.copied);
}
