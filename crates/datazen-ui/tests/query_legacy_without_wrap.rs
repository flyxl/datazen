//! The CodeEditor remains usable when the adapter does not support the wrap preference.
#![cfg(not(feature = "native-query-soft-wrap"))]
use datazen_ui::{sql_editor::SqlEditor, AppState};
use datazen_ui_api::{UnimplementedAdapter, WorkspaceApi};
use rune::{Env, Runtime};

#[test]
fn regular_native_entry_keeps_query_unwrapped_and_hides_unsupported_soft_wrap() {
    // A debug headless runtime builds the full desktop AppState on the stack.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(check_unsupported_wrap)
        .expect("start the headless desktop test")
        .join()
        .unwrap_or_else(|failure| std::panic::resume_unwind(failure));
}

fn check_unsupported_wrap() {
    let doc = format!("SELECT '{}';\nSELECT 1;", "long 界e\u{301} ".repeat(60));
    let draft = doc.clone();
    let mut rt = datazen_ui::app::app_with_adapter(Box::new(UnimplementedAdapter))
        .init(move || {
            let mut state = AppState::default();
            state.workspace.connect("local").unwrap();
            state.open_query_tab("Legacy native Query").unwrap();
            state.sql = SqlEditor::from_doc(&draft);
            state.sql.set_main_selection(7, 0);
            state
        })
        .headless_runtime(
            (1050.0, 950.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
    rt.window_focus(true);
    fn settle(rt: &mut Runtime<AppState>) {
        for _ in 0..6 {
            rt.frame(0.05);
        }
    }
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing live {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }
    settle(&mut rt);
    assert!(rt.presented("query-code-editor").is_some());
    assert!(
        rt.presented("scroll-x").is_some(),
        "horizontal scrolling is available without wrap"
    );
    click(&mut rt, "rail-settings");
    click(&mut rt, "settings-nav-editor");
    assert!(
        rt.presented("settings-font-size").is_some(),
        "the genuine Editor panel is open"
    );
    assert!(rt.presented("settings-editor-soft-wrap-switch").is_none());
    click(&mut rt, "settings-back");
    assert!(rt.presented("query-code-editor").is_some());
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!(
        (
            rt.state.sql.selection().main().anchor,
            rt.state.sql.main_head()
        ),
        (7, 0)
    );
    assert!(rt.state.query_result_tabs.is_empty());
}
