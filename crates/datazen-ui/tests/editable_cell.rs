//! Binary editor accessibility and status text.

use rune::{Cx, El, Env, Runtime};

use datazen_ui::components::data_table::editors::binary_cell_editor::BinaryCellEditor;

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn k() -> &'static rune_kit::Kit {
    datazen_ui::ui::kit::kit(true)
}

#[derive(Clone, Default)]
struct BinaryProbe {
    aria_label: String,
    error: bool,
}

fn binary_view(s: &BinaryProbe, _cx: &mut Cx<BinaryProbe>) -> El {
    let el =
        BinaryCellEditor::new(s.aria_label.clone(), s.error).build(datazen_ui::ui::kit::kit(true));
    rune_kit::root(el, Vec::new())
}

fn binary_runtime(aria_label: &str, error: bool) -> Runtime<BinaryProbe> {
    let state = BinaryProbe {
        aria_label: aria_label.to_owned(),
        error,
    };
    let mut rt = Runtime::new(state, binary_view, (960.0, 640.0), env(true));
    rt.frame(0.0);
    rt
}

fn keyed<S>(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    keyed(rt, key).is_some()
}

#[test]
fn the_binary_editor_renders_the_reason_with_its_status_role() {
    let rt = binary_runtime("列 binary", false);
    let row = keyed(&rt, "cell-editor-binary").expect("the status row mounts");
    assert_eq!(row.role, "status");
    assert_eq!(row.label, Some("列 binary".to_owned()));
    assert_eq!(
        keyed(&rt, "cell-editor-binary-text").and_then(|e| e.text),
        Some(datazen_ui::i18n::t("cellEditor.binaryNotEditable").to_owned())
    );
    assert!(
        !has_key(&rt, "cell-editor-binary-sr"),
        "no echo without an error"
    );

    // The sr-only echo mounts only with the error flag.
    let rt = binary_runtime("列 binary", true);
    assert!(
        has_key(&rt, "cell-editor-binary-sr"),
        "the error's sr-only echo mounts"
    );
}
