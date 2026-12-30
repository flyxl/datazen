//! Binary editor layout at the minimum window size.

use rune::{Cx, El, Env, Runtime};

use datazen_ui::components::data_table::editors::binary_cell_editor::BinaryCellEditor;

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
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
fn the_binary_row_is_theme_stable_inside_the_minimum_window() {
    for dark in [true, false] {
        let rt = audit_binary("列 binary", false, dark);
        assert_eq!(
            keyed(&rt, "cell-editor-binary-text").and_then(|e| e.text),
            Some("二进制值无法在表格中编辑".to_owned()),
            "the pack word verbatim (dark={dark})"
        );
        for e in rt.elements() {
            let r = e.rect;
            assert!(
                r[0] >= -0.5 && r[1] >= -0.5 && r[0] + r[2] <= 960.5 && r[1] + r[3] <= 640.5,
                "{:?} out of the minimum window (dark={dark})",
                e.key
            );
        }
    }
}

#[derive(Clone)]
struct BinaryAudit {
    aria_label: String,
    error: bool,
    dark: bool,
}

fn binary_audit_view(s: &BinaryAudit, _cx: &mut Cx<BinaryAudit>) -> El {
    let el = BinaryCellEditor::new(s.aria_label.clone(), s.error)
        .build(datazen_ui::ui::kit::kit(s.dark));
    rune_kit::root(el, Vec::new())
}

fn audit_binary(aria_label: &str, error: bool, dark: bool) -> Runtime<BinaryAudit> {
    let state = BinaryAudit {
        aria_label: aria_label.to_owned(),
        error,
        dark,
    };
    let mut rt = Runtime::new(state, binary_audit_view, (960.0, 640.0), env(dark));
    rt.frame(0.0);
    rt
}
