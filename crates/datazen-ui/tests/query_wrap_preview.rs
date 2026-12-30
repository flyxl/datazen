//! The stock CodeEditor respects the shared preference in both parked SQL drafts.
use datazen_ui::{sql_editor::SqlEditor, AppState};
use datazen_ui_api::{DesktopAdapter, WorkspaceApi};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::{cell::Cell, rc::Rc};

// Only preference storage in this fixture is substituted. Query mount,
// input routing, shape reads, selection and layout are production code.
struct SoftWrapPolicy(Rc<Cell<Option<bool>>>);

datazen_ui_api::default_desktop_ports!(SoftWrapPolicy, except PreferencesPort);

impl datazen_ui_api::ports::ConnectionPort for SoftWrapPolicy {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::PreferencesPort for SoftWrapPolicy {
    fn read_native_editor_soft_wrap(&self) -> Result<Option<bool>, String> {
        Ok(self.0.get())
    }

    fn write_native_editor_soft_wrap(&mut self, enabled: bool) -> Result<(), String> {
        if self.0.get().is_none() {
            return Err("Soft wrap unsupported".to_owned());
        }
        self.0.set(Some(enabled));
        Ok(())
    }
}

impl datazen_ui_api::ports::TablePort for SoftWrapPolicy {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        panic!("soft-wrap diagnostic unexpectedly read an unrelated table")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("soft-wrap diagnostic unexpectedly wrote unrelated table cells")
    }
}

impl DesktopAdapter for SoftWrapPolicy {}

fn enabled_state() -> AppState {
    let mut state = AppState::default();
    state.desktop = Box::new(SoftWrapPolicy(Rc::new(Cell::new(Some(true)))));
    state
}

#[test]
fn regular_native_entry_applies_editor_soft_wrap_to_both_live_drafts() {
    // Debug builds construct the full desktop state before the first frame.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(check_live_query_drafts)
        .expect("start the headless desktop test")
        .join()
        .unwrap_or_else(|failure| std::panic::resume_unwind(failure));
}

fn check_live_query_drafts() {
    let preference = Rc::new(Cell::new(Some(true)));
    let a_doc = format!("SELECT '{}';\nSELECT 1;", "宽い e\u{301} SQL ".repeat(50));
    let b_doc = format!("SELECT '{}';\nSELECT 2;", "另一个 e\u{301} SQL ".repeat(45));
    let init_preference = Rc::clone(&preference);
    let initial_doc = a_doc.clone();
    let mut rt =
        datazen_ui::app::app_with_adapter(Box::new(SoftWrapPolicy(Rc::clone(&preference))))
            .init(move || {
                let mut state = AppState::default();
                state.desktop = Box::new(SoftWrapPolicy(init_preference));
                state.workspace.connect("local").unwrap();
                state.open_query_tab("Native Query A").unwrap();
                state.sql = SqlEditor::from_doc(&initial_doc);
                let end = initial_doc.len();
                state.sql.set_main_selection(end, end);
                state.sql.insert(" -- keep the undo");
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
    settle(&mut rt);
    let a = rt.state.tabs.selected().unwrap().id;
    let edited = rt.state.sql.doc().to_owned();

    let mut b_draft = SqlEditor::from_doc(&b_doc);
    b_draft.set_main_selection(8, 0);
    rt.update(move |state, _| {
        state.open_query_tab("Native Query B").unwrap();
        state.sql = b_draft;
    });
    settle(&mut rt);
    let b = rt.state.tabs.selected().unwrap().id;
    assert_ne!(a, b);

    expect_draft(&rt, b, &b_doc, 8, true);
    press(&mut rt, &format!("tab-{a}"));
    expect_draft(&rt, a, &edited, 7, true);
    toggle(&mut rt);
    assert_eq!(preference.get(), Some(false));
    expect_draft(&rt, a, &edited, 7, false);
    press(&mut rt, &format!("tab-{b}"));
    expect_draft(&rt, b, &b_doc, 8, false);
    toggle(&mut rt);
    assert_eq!(preference.get(), Some(true));
    expect_draft(&rt, b, &b_doc, 8, true);
    press(&mut rt, &format!("tab-{a}"));
    expect_draft(&rt, a, &edited, 7, true);

    press(&mut rt, "sql-editor-scroll");
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(
        rt.state.sql.doc(),
        a_doc,
        "Undo restores the pre-toggle draft"
    );
    assert!(rt.state.query_result_tabs.is_empty());
}

fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..8 {
        rt.frame(0.05);
    }
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing mounted {key}"))
        .0;
    let x = if key.starts_with("tab-") {
        x + 8.0_f32.min(w / 4.0)
    } else {
        x + w * 0.5
    };
    let y = y + h * 0.5;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn toggle(rt: &mut Runtime<AppState>) {
    press(rt, "rail-settings");
    press(rt, "settings-nav-editor");
    press(rt, "settings-editor-soft-wrap-switch");
    press(rt, "settings-back");
}

fn expect_draft(rt: &Runtime<AppState>, tab: u32, doc: &str, anchor: usize, wrapped: bool) {
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!(
        (
            rt.state.sql.selection().main().anchor,
            rt.state.sql.main_head()
        ),
        (anchor, 0)
    );
    let gutter = rt
        .elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some("gutter-numbers"))
        .expect("production CodeEditor gutter");
    let numbers = gutter.text.expect("visible gutter numbers");
    assert_eq!(
        numbers
            .lines()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>(),
        ["1", "2"]
    );
    assert_eq!(
        numbers.lines().count() > 2,
        wrapped,
        "gutter tracks visual lines: {numbers:?}"
    );
    assert_eq!(rt.presented("scroll-x").is_some(), !wrapped);
    assert!(rt.state.query_result_tabs.is_empty());
}
