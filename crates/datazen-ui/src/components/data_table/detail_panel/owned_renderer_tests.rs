//! Contract tests of the production owned renderer, not its historical JSON VM.
//! The actual Table/Query owners and writes remain covered by data_grid and E2E.
use super::{owned_quick_look_key, DetailPanel, DetailPanelState, OwnedField, OwnedValue};
use crate::i18n::with_language;
use datazen_ui_api::BuiltinLanguage;
use rune::{col, row, Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit};

struct Scene {
    panel: DetailPanelState,
    fields: Option<Vec<OwnedField<'static>>>,
    row_index: Option<usize>,
    selected: usize,
    dark: bool,
    locale: BuiltinLanguage,
    actions: bool,
    look: Vec<u32>,
    edit: Vec<u32>,
    presentation: Vec<String>,
    clears: usize,
}

fn field(
    raw: u32,
    name: &'static str,
    ty: &'static str,
    value: OwnedValue<'static>,
) -> OwnedField<'static> {
    OwnedField {
        raw,
        name,
        declared_type: Some(ty),
        value,
        quick_look: false,
        editable_text: false,
    }
}

fn scene(fields: Option<Vec<OwnedField<'static>>>) -> Scene {
    let has_row = fields.is_some();
    Scene {
        panel: DetailPanelState::default(),
        fields,
        row_index: has_row.then_some(3),
        selected: if has_row { 1 } else { 0 },
        dark: false,
        locale: BuiltinLanguage::English,
        actions: false,
        look: Vec::new(),
        edit: Vec::new(),
        presentation: Vec::new(),
        clears: 0,
    }
}

fn view(s: &Scene, _: &mut Cx<Scene>) -> El {
    with_language(s.locale, || {
        let mut panel = DetailPanel::<Scene>::new(&s.panel)
            .open(true)
            .owned_read_only(s.fields.as_deref(), 7)
            .row_index(s.row_index)
            .selected_rows(s.selected)
            .host(|s| &mut s.panel)
            .on_owned_search(
                |_, _| {},
                |s, _| {
                    s.panel.query = TextEdit::new(String::new());
                    s.clears += 1;
                },
            );
        if s.actions {
            panel = panel
                .on_owned_quick_look(3, 4, 5, |s, raw, _| s.look.push(raw))
                .on_owned_inline(None, |s, raw, _| s.edit.push(raw))
                .on_open_column_presentation(|s, name| s.presentation.push(name.to_owned()));
        }
        row()
            .w_full()
            .h_full()
            .child(col().grow(1.0).min_h(0.0))
            .child(
                panel
                    .build(s.dark, &mut Vec::new())
                    .expect("owned drawer is mounted"),
            )
    })
}

fn runtime(s: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = s.dark;
    let mut rt = Runtime::new(
        s,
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

fn has(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text_of(rt: &Runtime<Scene>, key: &str) -> String {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text.clone())
        .unwrap_or_default()
}

fn rect_of(rt: &Runtime<Scene>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn click(rt: &mut Runtime<Scene>, key: &str) {
    let rect = rect_of(rt, key);
    assert!(
        rect[2] > 0.0 && rect[3] > 0.0,
        "{key} must have a hit target"
    );
    // The pinned Rune click API settles the drawn geometry, moves the
    // pointer, and refuses an absent or fully clipped hit target. find()
    // alone gives a raw drawn-box centre, not the visible click point.
    rt.try_click(key)
        .unwrap_or_else(|error| panic!("{key} has no actual hit target at {rect:?}: {error}"));
}

fn search(rt: &mut Runtime<Scene>, query: &str) {
    click(rt, "detail-panel-search-input-7");
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.paste(query);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.panel.query_text(), query);
}

#[test]
fn owned_aside_keeps_geometry_at_both_sizes_and_palettes() {
    for dark in [false, true] {
        for size in [(960.0, 640.0), (1440.0, 816.0)] {
            let mut s = scene(Some(vec![field(0, "note", "TEXT", OwnedValue::Text("x"))]));
            s.dark = dark;
            let rt = runtime(s, size);
            let aside = rect_of(&rt, "detail-panel");
            assert_eq!(aside[2], 288.0, "width {size:?}, dark={dark}");
            assert!(
                (aside[3] - size.1).abs() < 0.5,
                "height {size:?}, dark={dark}"
            );
            assert!(
                (aside[0] + aside[2] - size.0).abs() < 0.5,
                "right edge {size:?}"
            );
            assert_eq!(rect_of(&rt, "detail-panel-header")[3], 40.0);
            assert_eq!(rect_of(&rt, "detail-panel-search-input-7")[3], 28.0);
        }
    }
}

#[test]
fn owned_search_has_a_localized_accessible_name_and_keeps_focus() {
    for locale in [BuiltinLanguage::English, BuiltinLanguage::SimplifiedChinese] {
        let mut fixture = scene(Some(vec![field(0, "name", "TEXT", OwnedValue::Text("x"))]));
        fixture.locale = locale;
        let mut rt = runtime(fixture, (960.0, 640.0));
        let key = "detail-panel-search-input-7";
        let expected = with_language(locale, || crate::i18n::t("detail.searchColumns").to_owned());
        let name = |rt: &Runtime<Scene>| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .expect("actual search textbox")
        };
        let node = name(&rt);
        assert_eq!(node.role, "textbox");
        assert!(node.focusable);
        assert_eq!(node.accessible_name.as_deref(), Some(expected.as_str()));
        click(&mut rt, key);
        let node = name(&rt);
        assert!(node.focused);
        assert_eq!(node.accessible_name.as_deref(), Some(expected.as_str()));
    }
}

#[test]
fn owned_search_uses_actual_input_and_matches_trimmed_case_unicode_then_clears() {
    let mut rt = runtime(
        scene(Some(vec![
            field(0, "CustomerName", "TEXT", OwnedValue::Text("A")),
            field(1, "客户名", "TEXT", OwnedValue::Text("B")),
            field(2, "amount", "INTEGER", OwnedValue::Scalar("7")),
        ])),
        (1440.0, 816.0),
    );
    for raw in 0..3 {
        assert!(has(&rt, &format!("detail-owned-field-{raw}")));
    }
    assert!(!has(&rt, "detail-panel-search-clear-7"));
    search(&mut rt, "  CUSTOMER  ");
    assert!(has(&rt, "detail-owned-field-0"));
    assert!(!has(&rt, "detail-owned-field-1"));
    assert!(!has(&rt, "detail-owned-field-2"));
    search(&mut rt, "客");
    assert!(has(&rt, "detail-owned-field-1"));
    assert!(!has(&rt, "detail-owned-field-0"));
    search(&mut rt, "zzz");
    assert!(has(&rt, "detail-panel-no-columns-text"));
    assert!(!has(&rt, "detail-owned-field-1"));
    search(&mut rt, "  ");
    for raw in 0..3 {
        assert!(has(&rt, &format!("detail-owned-field-{raw}")));
    }
    click(&mut rt, "detail-panel-search-clear-7");
    assert_eq!(rt.state.clears, 1);
    assert!(rt.state.panel.query_text().is_empty());
    assert!(!has(&rt, "detail-panel-search-clear-7"));
}

#[test]
fn owned_raw_ordinals_keep_duplicate_names_empty_null_unknown_and_binary_distinct() {
    let fields = vec![
        field(0, "same", "TEXT", OwnedValue::Text("left")),
        field(1, "same", "TEXT", OwnedValue::Text("right")),
        field(2, "empty", "TEXT", OwnedValue::Text("")),
        field(3, "null", "INTEGER", OwnedValue::Null),
        field(4, "missing", "TEXT", OwnedValue::Unavailable),
        field(5, "bytes", "BLOB", OwnedValue::BinarySize(3)),
        field(
            6,
            "integer",
            "INTEGER",
            OwnedValue::Scalar("9223372036854775807"),
        ),
        field(7, "json", "jsonb", OwnedValue::Text("{\"ok\":true}")),
        field(8, "draft", "TEXT", OwnedValue::StagedText("draft")),
        field(9, "cleared", "TEXT", OwnedValue::StagedNull),
        field(10, "float", "REAL", OwnedValue::Scalar("1.25")),
        field(11, "last", "TEXT", OwnedValue::Text("tail")),
    ];
    let rt = runtime(scene(Some(fields)), (1440.0, 816.0));
    for raw in 0..12 {
        assert!(
            has(&rt, &format!("detail-owned-field-{raw}")),
            "ordinal {raw}"
        );
    }
    for (key, expected) in [
        ("detail-owned-field-0-name", "same"),
        ("detail-owned-field-1-name", "same"),
        ("detail-owned-field-0-text", "left"),
        ("detail-owned-field-1-text", "right"),
        ("detail-owned-field-2-text", ""),
        ("detail-owned-field-3-null", "NULL"),
        (
            "detail-owned-field-4-unavailable",
            "Value unavailable in this viewer.",
        ),
        ("detail-owned-field-5-binary-size", "3 bytes"),
        ("detail-owned-field-6-scalar", "9223372036854775807"),
        ("detail-owned-field-7-type", "jsonb"),
        ("detail-owned-field-7-text", "{\"ok\":true}"),
        ("detail-owned-field-8-staged-text", "draft"),
        ("detail-owned-field-9-staged-null", "NULL"),
        ("detail-owned-field-10-scalar", "1.25"),
        ("detail-owned-field-11-text", "tail"),
    ] {
        assert!(has(&rt, key), "{key} exists");
        assert_eq!(text_of(&rt, key), expected, "{key}");
    }
    assert!(!has(&rt, "detail-owned-field-4-null"));
}

#[test]
fn owned_empty_selection_keeps_header_and_real_selected_badge_is_localized() {
    let blank = runtime(scene(None), (960.0, 640.0));
    for key in [
        "detail-panel",
        "detail-panel-header",
        "detail-panel-no-selection",
    ] {
        assert!(has(&blank, key));
    }
    assert!(!has(&blank, "detail-panel-search"));
    assert!(!has(&blank, "detail-panel-editing-rows"));
    for (locale, badge, bytes) in [
        (BuiltinLanguage::English, "Editing 3 rows", "3 bytes"),
        (
            BuiltinLanguage::SimplifiedChinese,
            "正在编辑 3 行",
            "3 字节",
        ),
    ] {
        let mut s = scene(Some(vec![field(
            0,
            "bytes",
            "BLOB",
            OwnedValue::BinarySize(3),
        )]));
        s.locale = locale;
        s.selected = 3;
        let rt = runtime(s, (1440.0, 816.0));
        assert_eq!(text_of(&rt, "detail-panel-editing-rows"), badge);
        assert_eq!(text_of(&rt, "detail-owned-field-0-binary-size"), bytes);
    }
}

#[test]
fn owned_action_gates_emit_actual_raw_ordinal_and_column_name() {
    let mut json = field(2, "note", "TEXT", OwnedValue::Text("{\"x\":1}"));
    json.quick_look = true;
    json.editable_text = true;
    let mut bytes = field(5, "bytes", "BLOB", OwnedValue::BinarySize(3));
    bytes.quick_look = true;
    let s = scene(Some(vec![
        json,
        bytes,
        field(7, "number", "INTEGER", OwnedValue::Scalar("1")),
    ]));
    let mut rt = runtime(s, (1440.0, 816.0));
    let note_look = owned_quick_look_key(7, 3, 4, 5, 2);
    let bytes_look = owned_quick_look_key(7, 3, 4, 5, 5);
    assert!(!has(&rt, &note_look));
    assert!(!has(&rt, "detail-owned-field-2-edit"));
    assert!(!has(&rt, "detail-field-presentation-note"));
    rt.update(|s, _| s.actions = true);
    rt.frame(1.0 / 60.0);
    assert!(has(&rt, &note_look) && has(&rt, &bytes_look));
    assert!(!has(&rt, &owned_quick_look_key(7, 3, 4, 5, 7)));
    assert!(!has(&rt, "detail-owned-field-5-edit"));
    click(&mut rt, &note_look);
    click(&mut rt, &bytes_look);
    click(&mut rt, "detail-owned-field-2-edit");
    click(&mut rt, "detail-field-presentation-note");
    assert_eq!(rt.state.look, [2, 5]);
    assert_eq!(rt.state.edit, [2]);
    assert_eq!(rt.state.presentation, ["note"]);
}
