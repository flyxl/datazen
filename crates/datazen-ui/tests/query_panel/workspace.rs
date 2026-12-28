//! Shared headless harness for the mounted workspace and its Rune Kit input.
use datazen_ui::{sql_editor::SqlEditor, AppState};
use datazen_ui_api::{UnimplementedAdapter, WorkspaceApi};
use rune::{Env, Runtime};

pub fn with_query(
    sql: &str,
    size: (f32, f32),
    dark: bool,
    check: impl FnOnce(&mut Runtime<AppState>) + Send + 'static,
) {
    let sql = sql.to_owned();
    // Match the stack used by the other full desktop headless journeys.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            let mut rt = datazen_ui::app::app_with_adapter(Box::new(UnimplementedAdapter))
                .init(move || {
                    let mut state = AppState::default();
                    state.workspace.connect("local").unwrap();
                    state.open_query_tab("Query").unwrap();
                    state.sql = SqlEditor::from_doc(&sql);
                    state
                })
                .headless_runtime(
                    size,
                    Env {
                        system_dark: dark,
                        scale: 1.0,
                    },
                );
            rt.window_focus(true);
            settle(&mut rt);
            assert_eq!(rt.state.dark_theme(), dark);
            check(&mut rt);
        })
        .expect("start headless workspace")
        .join()
        .unwrap_or_else(|error| std::panic::resume_unwind(error));
}

pub fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

pub fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

pub fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}
