#![cfg(datazen_native_query_soft_wrap_test_witness)]

use datazen_ui::test_support::{
    query_wrap_preview_observation, sql_editor::SqlEditor, view, AppState, Env, Runtime,
};
use datazen_ui_api::{DesktopAdapter, WorkspaceApi};
use std::{cell::Cell, rc::Rc};

// Only preference storage in this fixture is substituted. Query mount,
// input routing, shape reads, selection and layout are production code.
struct SoftWrapPolicy(Rc<Cell<Option<bool>>>);

impl DesktopAdapter for SoftWrapPolicy {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(Vec::new())
    }
    fn read_table_page(
        &mut self, _: &str, _: u32, _: u32, _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        panic!("soft-wrap diagnostic unexpectedly read an unrelated table")
    }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("soft-wrap diagnostic unexpectedly wrote unrelated table cells")
    }
    fn read_native_editor_soft_wrap(&self) -> Result<Option<bool>, String> { Ok(self.0.get()) }
    fn write_native_editor_soft_wrap(&mut self, enabled: bool) -> Result<(), String> {
        if self.0.get().is_none() { return Err("Soft wrap unsupported".to_owned()); }
        self.0.set(Some(enabled));
        Ok(())
    }
}

fn enabled_state() -> AppState {
    let mut state = AppState::default();
    state.desktop = Box::new(SoftWrapPolicy(Rc::new(Cell::new(Some(true)))));
    state
}

// In the native entry a tab draws before SQL is introduced (paste, history,
// or restore). Publish the setup draft through a running Runtime so the
// newly mounted authored sheet can report its committed geometry.
fn mount_draft(rt: &mut Runtime<AppState>, draft: SqlEditor) {
    for _ in 0..6 { rt.frame(0.05); }
    rt.update(move |state, _| { state.sql = draft; });
    for _ in 0..6 { rt.frame(0.05); }
}

#[test]
fn actual_query_mount_captures_owned_wrapped_geometry_on_mount_resize_and_remount() {
    let long = "select '".to_owned() + &"Wide 東京 e\u{301} SQL ".repeat(20) + "';";
    let doc = format!("{long}\nselect 2;");
    let mut s = enabled_state();
    s.workspace.connect("local").unwrap();
    let first = s.open_query_tab("Preview A").unwrap();
    s.sql = SqlEditor::from_doc(&doc);
    s.sql.set_main_selection(long.len(), 0);
    let draft = std::mem::replace(&mut s.sql, SqlEditor::from_doc(""));
    let mut rt = Runtime::new(s, view, (1440.0, 950.0), Env { system_dark: false, scale: 1.0 });
    mount_draft(&mut rt, draft);
    let mounted_widths = |rt: &Runtime<AppState>| {
        let viewport = rt.presented("sql-editor-scroll").expect("real Query viewport").0[2];
        let authored = rt.presented("query-wrap-authored-0").expect("real shaped first SQL label").0[2];
        (viewport, authored)
    };
    let wide = mounted_widths(&rt);
    let (key, wide_owner, rows) = query_wrap_preview_observation(&rt.state).expect("mounted Query captured drawn layout");
    let first_key = key.to_owned();
    let wide_rows = rows[0].1;
    assert_eq!(rows.len(), 2);
    assert_eq!([rows[0].0, rows[1].0], [0, 1]);
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!(rt.state.sql.selection().main().anchor, long.len());

    rt.set_viewport((850.0, 950.0), 1.0);
    // At 300ms the measured width was 537.03, not the final 529px.
    // The provider reports drawn geometry only after authored extents settle.
    rt.settle_all();
    for _ in 0..30 { rt.frame(0.05); }
    let narrow = mounted_widths(&rt);
    let (_, narrow_owner, rows) = query_wrap_preview_observation(&rt.state).expect("resized Query geometry");
    let measured = format!(
        "viewport/label widths {wide:?} -> {narrow:?}, captured owners {:?} -> {:?}, first-line rows {wide_rows} -> {}",
        wide_owner, narrow_owner, rows[0].1,
    );
    assert!(narrow.0 < wide.0, "real Query viewport must narrow: {measured}");
    assert!(narrow.1 < wide.1, "authored label must receive the narrower bound: {measured}");
    assert!(narrow_owner[2] < wide_owner[2], "committed owner capture must be refreshed: {measured}");
    assert_eq!(rows[0].0, 0);
    assert!(rows[0].1 > wide_rows, "the same SQL really reflows: {measured}");
    assert_eq!(rt.state.sql.selection().main().head, 0);

    // Runtime-managed setup must actually mount B, not only retire A's
    // geometry in AppState without invalidating the rendered tree.
    rt.update(|s, _| { s.open_query_tab("Preview B").expect("second synthetic Query tab"); });
    for _ in 0..6 { rt.frame(0.05); }
    let b = rt.state.tabs.selected().expect("second Query selected").id;
    assert_ne!(b, first);
    assert!(rt.presented(&format!("tab-{b}")).is_some(), "B really mounted");
    assert!(rt.presented("query-wrap-authored-0").is_none(), "A's sheet really unmounted");
    assert!(query_wrap_preview_observation(&rt.state).is_none());

    // Use the real tab-strip action and its normal transaction. The
    // leading label area cannot hit the tab's nested close button.
    let [x, y, w, h] = rt.presented(&format!("tab-{first}")).expect("A tab visible").0;
    let count = rt.state.tabs.tabs().len();
    let x = x + 8.0_f32.min(w / 4.0);
    let y = y + h / 2.0;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(rt.state.tabs.tabs().len(), count, "tab switch cannot close a tab");
    assert_eq!(rt.state.tabs.selected().expect("A Query selected").id, first);
    assert!(rt.presented("query-wrap-authored-0").is_some(), "A's authored sheet really remounted");
    let (returned_key, _, _) = query_wrap_preview_observation(&rt.state).unwrap_or_else(|| {
        let paths = rt.elements().into_iter().filter(|node| {
            node.key.as_deref() == Some("query-wrap-authored-0") && !node.exiting
        }).map(|node| node.path).collect::<Vec<_>>();
        panic!("real A remount must publish a fresh committed owner: initial={first_key:?}; active labels={paths:?}");
    });
    assert_ne!(returned_key, first_key);
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!((rt.state.sql.selection().main().anchor, rt.state.sql.selection().main().head), (long.len(), 0));
}

#[test]
fn wrapped_query_primary_drag_keeps_same_label_and_selects_exact_backward_bytes() {
    let first_line = "SELECT '".to_owned() + &"界e\u{301} long word ".repeat(18) + "';";
    let doc = format!("{first_line}\nSELECT 2;");
    let mut state = enabled_state();
    state.workspace.connect("local").unwrap();
    let tab = state.open_query_tab("Wrapped pointer").unwrap();
    let draft = SqlEditor::from_doc(&doc);
    let mut rt = Runtime::new(state, view, (850.0, 950.0), Env { system_dark: false, scale: 1.0 });
    mount_draft(&mut rt, draft);
    let (owner, _, _) = query_wrap_preview_observation(&rt.state).expect("actual mounted wrap preview");
    let owner = owner.to_owned();
    let label = "query-wrap-authored-0";
    let token = rt.bind_wrapped_hit(&owner, label).expect("authored first SQL line");
    let anchor = first_line.match_indices("long").nth(11).unwrap().0;
    let head = first_line.match_indices('界').nth(1).unwrap().0;
    let picked = |byte| {
        let (row, [x, y, _, h]) = rt.committed_wrapped_caret(&token, byte, false, false)
            .expect("known byte is visible in the independent shaped inverse");
        let point = [x, y + h * 0.5];
        assert_eq!(rt.committed_wrapped_text_hit(&owner, label, point[0], point[1]).unwrap().0, byte);
        (row, point)
    };
    let (later_row, [ax, ay]) = picked(anchor);
    let (earlier_row, [hx, hy]) = picked(head);
    assert!(later_row > earlier_row, "two visual rows of the same logical line");

    rt.pointer_move(hx, hy);
    rt.frame(0.0);
    assert_eq!(rt.state.sql.selection().main().head, 0, "hover is not editing");
    rt.pointer_down(ax, ay);
    rt.frame(0.0);
    assert_eq!((rt.state.sql.selection().main().anchor, rt.state.sql.selection().main().head), (anchor, anchor));
    assert!(rt.bind_wrapped_hit(&owner, label).is_some(), "selection-only Down must retain actual authored scope");
    rt.pointer_move(hx, hy);
    rt.frame(0.0);
    assert_eq!((rt.state.sql.selection().main().anchor, rt.state.sql.selection().main().head), (anchor, head));
    assert_eq!(rt.state.sql.selected_text(), &doc[head..anchor]);
    rt.pointer_up(hx, hy);
    rt.frame(0.0);
    rt.pointer_move(ax, ay);
    rt.frame(0.0);
    assert_eq!(rt.state.sql.selected_text(), &doc[head..anchor], "release/hover cannot change selection");
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert!(rt.state.query_result_tabs.is_empty());
}

#[test]
fn wrapped_query_held_drag_crosses_logical_labels_without_changing_sql() {
    let before = "SELECT '".to_owned() + &"界e\u{301} earlier ".repeat(12) + "';";
    let after = "SELECT '後e\u{301} later tail';";
    let doc = format!("{before}\n{after}");
    let mut state = enabled_state();
    state.workspace.connect("local").unwrap();
    let tab = state.open_query_tab("Cross-label pointer").unwrap();
    let draft = SqlEditor::from_doc(&doc);
    let mut rt = Runtime::new(state, view, (850.0, 950.0), Env { system_dark: false, scale: 1.0 });
    mount_draft(&mut rt, draft);
    let owner = query_wrap_preview_observation(&rt.state).expect("actual scoped Query preview").0.to_owned();
    let head = before.match_indices('界').nth(4).unwrap().0;
    let anchor_in_line = after.find("later").unwrap();
    let anchor = before.len() + 1 + anchor_in_line;
    let point = |label, byte| {
        let token = rt.bind_wrapped_hit(&owner, label).expect("authored SQL label");
        let (_, [x, y, _, h]) = rt.committed_wrapped_caret(&token, byte, false, false).unwrap();
        let point = [x, y + h * 0.5];
        assert_eq!(rt.committed_wrapped_text_hit(&owner, label, point[0], point[1]).unwrap().0, byte);
        point
    };
    let [ax, ay] = point("query-wrap-authored-1", anchor_in_line);
    let [hx, hy] = point("query-wrap-authored-0", head);
    assert!(ay > hy, "genuine backward drag from second logical label to first");
    rt.pointer_down(ax, ay);
    rt.frame(0.0);
    assert_eq!(rt.state.sql.selection().main().anchor, anchor);
    rt.pointer_move(hx, hy);
    rt.frame(0.0);
    assert_eq!((rt.state.sql.selection().main().anchor, rt.state.sql.selection().main().head), (anchor, head));
    let expected = &doc[head..anchor];
    assert!(expected.contains('\n'));
    assert_eq!(rt.state.sql.selected_text(), expected);
    rt.pointer_up(hx, hy);
    rt.frame(0.0);
    assert_eq!(rt.state.sql.selected_text(), expected);
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert!(rt.state.query_result_tabs.is_empty());
}

#[test]
fn wrapped_query_vertical_keys_preserve_visual_x_and_shift_anchor() {
    use rune::{Key, KeyEvent, Mods};
    let line = "SELECT '".to_owned() + &"界e\u{301} long word ".repeat(18) + "';";
    let doc = format!("{line}\nx\n{line}");
    let mut state = enabled_state();
    state.workspace.connect("local").unwrap();
    let tab = state.open_query_tab("Wrapped vertical keys").unwrap();
    let draft = SqlEditor::from_doc(&doc);
    let mut rt = Runtime::new(state, view, (850.0, 950.0), Env { system_dark: false, scale: 1.0 });
    rt.window_focus(true);
    mount_draft(&mut rt, draft);
    let owner = query_wrap_preview_observation(&rt.state).unwrap().0.to_owned();
    let (a, short, b) = ("query-wrap-authored-0", "query-wrap-authored-1", "query-wrap-authored-2");
    let a_token = rt.bind_wrapped_hit(&owner, a).unwrap();
    let (_, [sx, ..]) = rt.committed_wrapped_caret(
        &rt.bind_wrapped_hit(&owner, short).unwrap(), 1, true, false).unwrap();
    let (last, _) = rt.committed_wrapped_caret(&a_token, line.len(), true, false).unwrap();
    assert!(last > 0);
    let (head, ax, ay) = line.match_indices("long").filter_map(|(byte, _)| {
        let (row, [x, y, _, h]) = rt.committed_wrapped_caret(&a_token, byte, false, false)?;
        let y = y + h * 0.5;
        (row == last && x > sx + 12.0
            && rt.committed_wrapped_text_hit(&owner, a, x, y).is_some_and(|p| p.0 == byte))
            .then_some((byte, x, y))
    }).last().expect("real last-row point past short row end");
    let b_token = rt.bind_wrapped_hit(&owner, b).unwrap();
    let (row, [_, by, _, bh]) = rt.committed_wrapped_caret(&b_token, 0, false, false).unwrap();
    assert_eq!(row, 0);
    let (long_b_head, _) = rt.committed_wrapped_text_hit(&owner, b, ax, by + bh * 0.5).unwrap();
    assert!(long_b_head > 1);
    let short_end = line.len() + 2;
    let long_b_head = short_end + 1 + long_b_head;
    let range = |rt: &Runtime<AppState>| (rt.state.sql.selection().main().anchor, rt.state.sql.main_head());

    rt.pointer_down(ax, ay);
    rt.frame(0.0);
    rt.pointer_up(ax, ay);
    rt.frame(0.0);
    assert_eq!(range(&rt), (head, head));
    assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref() == Some("sql-editor-scroll")));
    let press = |rt: &mut Runtime<AppState>, key, shift| {
        rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
        rt.frame(0.016);
    };
    press(&mut rt, Key::Down, false);
    assert_eq!(range(&rt), (short_end, short_end));
    press(&mut rt, Key::Down, true);
    assert_eq!(range(&rt), (short_end, long_b_head));
    assert_eq!(rt.state.sql.selected_text(), &doc[short_end..long_b_head]);
    press(&mut rt, Key::Up, true);
    assert_eq!(range(&rt), (short_end, short_end));
    press(&mut rt, Key::Up, true);
    assert_eq!(range(&rt), (short_end, head));
    assert_eq!(rt.state.sql.selected_text(), &doc[head..short_end]);
    assert_eq!(rt.state.sql.doc(), doc);
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert!(rt.state.query_result_tabs.is_empty());
}

#[test]
fn wrapped_query_ime_routes_preedit_commit_and_undo_through_mounted_canvas() {
    use datazen_ui::{app_ime, app_key};
    use rune::{App, AppSpec, Ime, Key, KeyEvent, Mods};
    let line = "SELECT '".to_owned() + &"界e\u{301} long word ".repeat(18) + "';";
    let doc = format!("{line}\nSELECT 2;");
    let mut state = enabled_state();
    state.workspace.connect("local").unwrap();
    let tab = state.open_query_tab("Wrapped composition").unwrap();
    let draft = SqlEditor::from_doc(&doc);
    // App::headless_runtime installs the identical native on_ime hook.
    // Runtime::ime then queues the same Action::Ime as winit, not a model call.
    let mut rt = App::new(AppSpec {
        on_key: Some(app_key), ..AppSpec::new("Wrapped IME fixture", (850.0, 950.0), AppState::default, view)
    }).init(move || state).on_ime(app_ime)
        .headless_runtime((850.0, 950.0), Env { system_dark: false, scale: 1.0 });
    rt.window_focus(true);
    mount_draft(&mut rt, draft);
    let label = "query-wrap-authored-0";
    let owner = query_wrap_preview_observation(&rt.state).unwrap().0.to_owned();
    let token = rt.bind_wrapped_hit(&owner, label).unwrap();
    let anchor = line.match_indices("long").nth(11).unwrap().0;
    let other = line.match_indices('界').nth(1).unwrap().0;
    let pick = |byte| {
        let (row, [x, y, _, h]) = rt.committed_wrapped_caret(&token, byte, false, false).unwrap();
        let point = [x, y + h * 0.5];
        assert_eq!(rt.committed_wrapped_text_hit(&owner, label, point[0], point[1]).unwrap().0, byte);
        (row, point)
    };
    let (late, [ax, ay]) = pick(anchor);
    let (early, [bx, by]) = pick(other);
    assert!(late > early, "two actual wrapped rows before composition");
    let ends = |rt: &Runtime<AppState>| (rt.state.sql.selection().main().anchor, rt.state.sql.main_head());
    rt.pointer_down(ax, ay);
    rt.frame(0.0);
    rt.pointer_up(ax, ay);
    rt.frame(0.0);
    assert_eq!(ends(&rt), (anchor, anchor));
    assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref() == Some("sql-editor-scroll")));

    let preedit = "未確定";
    rt.ime(Ime::Preedit(preedit.into(), Some((0, preedit.len())), Vec::new()));
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(rt.state.sql.composition(), Some(preedit));
    assert_eq!(rt.state.sql.doc(), doc);
    assert!(rt.presented(label).is_none(), "preedit uses the existing IME surface, not wrapped hits");
    rt.key(KeyEvent { key: Key::Down, mods: Mods { shift: true, ..Mods::default() } });
    rt.frame(0.016);
    rt.pointer_down(ax, ay);
    rt.frame(0.016);
    rt.pointer_move(bx, by);
    rt.frame(0.016);
    rt.pointer_up(bx, by);
    rt.frame(0.016);
    assert_eq!(rt.state.sql.composition(), Some(preedit));
    assert_eq!(ends(&rt), (anchor, anchor), "competing wrapped navigation/drag cannot move the IME range");
    assert_eq!(rt.state.sql.doc(), doc);

    let committed = "候補e\u{301}";
    let expected = format!("{}{committed}{}", &doc[..anchor], &doc[anchor..]);
    rt.ime(Ime::Commit(committed.into()));
    for _ in 0..6 { rt.frame(0.05); }
    let end = anchor + committed.len();
    assert_eq!(rt.state.sql.composition(), None);
    assert_eq!(rt.state.sql.doc(), expected);
    assert_eq!(ends(&rt), (end, end));
    let inserted_owner = query_wrap_preview_observation(&rt.state).unwrap().0.to_owned();
    assert_ne!(inserted_owner, owner, "wrap must publish a fresh post-commit revision");
    let inserted_token = rt.bind_wrapped_hit(&inserted_owner, label).unwrap();

    rt.key(KeyEvent { key: Key::Command('z'), mods: Mods::default() });
    for _ in 0..6 { rt.frame(0.05); }
    assert_eq!(rt.state.sql.doc(), doc, "one real Undo removes the entire committed sequence");
    assert_eq!(ends(&rt), (anchor, anchor));
    let published_after_undo = query_wrap_preview_observation(&rt.state).map(|(key, _, _)| key.to_owned());
    let mounted = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(label))
        .map(|e| (e.path, e.exiting)).collect::<Vec<_>>();
    let live = mounted.iter().find(|(_, exiting)| !exiting).unwrap_or_else(|| {
        panic!("original authored line did not remount on Undo: mounted={mounted:?}");
    });
    assert!(!live.0.split('/').any(|segment| segment == inserted_owner),
        "Undo cannot keep the old revision's authored shape: mounted={mounted:?}");
    assert!(rt.committed_wrapped_caret(&inserted_token, anchor, false, false).is_none(),
        "old revision's token cannot deliver geometry even at a still-valid byte");
    let undo_owner = published_after_undo.unwrap_or_else(|| {
        panic!("restored SQL has no owner publication: mounted={mounted:?}")
    });
    assert_ne!(undo_owner, inserted_owner,
        "must publish restored geometry; mounted={mounted:?}");
    let undo_token = rt.bind_wrapped_hit(&undo_owner, &live.0).unwrap();
    let (_, [x, y, _, h]) = rt.committed_wrapped_caret(&undo_token, anchor, false, false).unwrap();
    assert_eq!(rt.committed_wrapped_text_hit(&undo_owner, &live.0, x, y + h * 0.5).unwrap().0, anchor);
    assert!(rt.committed_wrapped_caret(&undo_token, line.len() + committed.len(), true, false).is_none(),
        "an insertion valid only for the longer committed line cannot hit restored text");
    assert!(rt.state.sql.composition().is_none());
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    // Use mounted tabs, not a direct selection or a forged composition.
    rt.update(|s, _| { s.open_query_tab("Unfocused second draft").unwrap(); });
    for _ in 0..6 { rt.frame(0.05); }
    let other_tab = rt.state.tabs.selected().unwrap().id;
    let untouched = rt.state.sql.doc().to_owned();
    assert_ne!(other_tab, tab);
    let click_tab = |rt: &mut Runtime<AppState>, id| {
        let [x, y, w, h] = rt.presented(&format!("tab-{id}")).unwrap().0;
        let (x, y) = (x + 8.0_f32.min(w / 4.0), y + h * 0.5);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..6 { rt.frame(0.05); }
        assert_eq!(rt.state.tabs.selected().unwrap().id, id);
    };
    click_tab(&mut rt, tab);
    let current = query_wrap_preview_observation(&rt.state).unwrap().0.to_owned();
    let token = rt.bind_wrapped_hit(&current, label).unwrap();
    let (_, [x, y, _, h]) = rt.committed_wrapped_caret(&token, anchor, false, false).unwrap();
    rt.pointer_down(x, y + h * 0.5);
    rt.frame(0.0);
    rt.pointer_up(x, y + h * 0.5);
    rt.frame(0.0);
    rt.ime(Ime::Preedit("留在旧标签".into(), None, Vec::new()));
    rt.frame(0.016);
    assert_eq!(rt.state.sql.composition(), Some("留在旧标签"));
    click_tab(&mut rt, other_tab);
    assert!(!rt.state.sql.focused(), "the next draft was not focused to accept a new composition");
    rt.ime(Ime::Commit("延迟提交".into()));
    rt.frame(0.016);
    assert_eq!(rt.state.sql.doc(), untouched);
    assert!(rt.state.sql.composition().is_none());
    click_tab(&mut rt, tab);
    assert_eq!(rt.state.sql.doc(), doc, "late commit must not reach either draft");
    assert!(rt.state.sql.composition().is_none());
    assert!(rt.state.query_result_tabs.is_empty());
}

#[test]
fn wrapped_query_vertical_reveals_exact_same_label_row_once_and_retires_on_tab_switch() {
    use rune::{runtime::WrappedViewportLine, Key, KeyEvent, Mods};
    let line = "SELECT '".to_owned() + &"界e\u{301} long word ".repeat(240) + "';";
    let doc = format!("{line}\nSELECT 2;");
    for cancel in [false, true] {
        let mut state = enabled_state();
        state.workspace.connect("local").unwrap();
        let a = state.open_query_tab("Offscreen authored line").unwrap();
        state.sql = SqlEditor::from_doc(&doc);
        let mut rt = Runtime::new(state, view, (850.0, 690.0), Env { system_dark: false, scale: 1.0 });
        rt.window_focus(true);
        for _ in 0..6 { rt.frame(0.05); }
        rt.update(|s, _| { s.open_query_tab("Unrelated draft").unwrap(); });
        for _ in 0..6 { rt.frame(0.05); }
        let b = rt.state.tabs.selected().unwrap().id;
        let b_doc = rt.state.sql.doc().to_owned();
        let click_tab = |rt: &mut Runtime<AppState>, id| {
            let [x, y, w, h] = rt.presented(&format!("tab-{id}")).unwrap().0;
            let (x, y) = (x + 8.0_f32.min(w / 4.0), y + h * 0.5);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            assert_eq!(rt.state.tabs.selected().unwrap().id, id);
        };
        click_tab(&mut rt, a);
        for _ in 0..6 { rt.frame(0.05); }
        let label = "query-wrap-authored-0";
        let owner = query_wrap_preview_observation(&rt.state).unwrap().0.to_owned();
        let token = rt.bind_wrapped_hit(&owner, label).unwrap();
        let rows = |rt: &Runtime<AppState>, target| rt.committed_wrapped_viewport(&[WrappedViewportLine {
            target, caret: None, ranges: vec![],
        }], false).unwrap().remove(0).rows;
        let row = rows(&rt, token.clone()).into_iter().last().expect("painted row at viewport boundary");
        let [_, top, _, height] = row.window_rect;
        let py = top + height * 0.5;
        let (anchor, goal) = line.match_indices("long").filter_map(|(byte, _)| {
            let (visual, [x, _, _, _]) = rt.committed_wrapped_caret(&token, byte, false, false)?;
            (visual == row.visual_row
                && rt.committed_wrapped_text_hit(&owner, label, x, py).is_some_and(|hit| hit.0 == byte))
                .then_some((byte, x))
        }).next().expect("exact authored caret still visible in boundary row");
        assert!(!rows(&rt, token.clone()).into_iter().any(|r| r.visual_row == row.visual_row + 1));
        let next = row.visual_row + 1;
        assert!(rt.committed_wrapped_vertical(&token, anchor, false, None, true, None, false).is_none(),
            "the adjacent visual caret must initially be clipped");
        let (_, before, _) = query_wrap_preview_observation(&rt.state).unwrap();

        let ends = |rt: &Runtime<AppState>| (rt.state.sql.selection().main().anchor, rt.state.sql.main_head());
        rt.pointer_down(goal, py);
        rt.frame(0.0);
        rt.pointer_up(goal, py);
        rt.frame(0.0);
        assert_eq!(ends(&rt), (anchor, anchor));
        assert!(rt.elements().into_iter().any(|e| e.focused && e.key.as_deref() == Some("sql-editor-scroll")));
        rt.key(KeyEvent { key: Key::Down, mods: Mods { shift: true, ..Mods::default() } });
        rt.frame(0.016);
        assert_eq!(ends(&rt), (anchor, anchor), "key may scroll but cannot edit selection before fresh draw");

        if cancel {
            click_tab(&mut rt, b);
            assert_eq!(rt.state.sql.doc(), b_doc);
            assert!(rt.state.query_result_tabs.is_empty());
            click_tab(&mut rt, a);
            assert_eq!(ends(&rt), (anchor, anchor), "retired pending scroll cannot move the old draft's caret");
        } else {
            rt.frame(0.016);
            let current = rt.bind_wrapped_hit(&owner, label).unwrap();
            let target = rows(&rt, current).into_iter().find(|r| r.visual_row == next)
                .expect("the actual adjacent visual row is now painted");
            let [_, y, _, h] = target.window_rect;
            let (expected, _) = rt.committed_wrapped_text_hit(&owner, label, goal, y + h * 0.5).unwrap();
            assert!(expected > anchor && expected < line.len());
            assert_eq!(ends(&rt), (anchor, expected));
            assert_eq!(rt.state.sql.selected_text(), &doc[anchor..expected]);
            let (_, after, _) = query_wrap_preview_observation(&rt.state).unwrap();
            assert!(after[1] < before[1], "actual single downward reveal moves the authored sheet");
            rt.frame(0.016);
            assert_eq!(ends(&rt), (anchor, expected), "receipt is single-use");
            assert_eq!(query_wrap_preview_observation(&rt.state).unwrap().1, after, "no repeated scroll");
        }
        assert_eq!(rt.state.sql.doc(), doc);
        assert!(rt.state.query_result_tabs.is_empty());
    }
}

#[test]
fn regular_native_entry_applies_editor_soft_wrap_to_both_live_drafts() {
    use rune::{Key, KeyEvent, Mods};

    let preference = Rc::new(Cell::new(Some(true)));
    let a_doc = format!("SELECT '{}';\nSELECT 1;", "宽い e\u{301} SQL ".repeat(50));
    let b_doc = format!("SELECT '{}';\nSELECT 2;", "另一个 e\u{301} SQL ".repeat(45));
    let mut state = AppState::default();
    state.desktop = Box::new(SoftWrapPolicy(Rc::clone(&preference)));
    state.workspace.connect("local").unwrap();
    let a = state.open_query_tab("Native Query A").unwrap();
    state.sql = SqlEditor::from_doc(&a_doc);
    let a_end = a_doc.len();
    state.sql.set_main_selection(a_end, a_end);
    state.sql.insert(" -- keep the undo");
    let edited = state.sql.doc().to_owned();
    state.sql.set_main_selection(7, 0);
    let draft = std::mem::replace(&mut state.sql, SqlEditor::from_doc(""));

    // The same regular production builder installs actual input, poll and
    // IME handlers. Only its initial synthetic profile and preference port
    // are supplied by the fixture; no alternate editor/view is mounted.
    let mut rt = datazen_ui::app::app_with_adapter(Box::new(SoftWrapPolicy(Rc::clone(&preference))))
        .init(move || state)
        .headless_runtime((1050.0, 950.0), Env { system_dark: false, scale: 1.0 });
    rt.window_focus(true);
    let settled = |rt: &mut Runtime<AppState>| {
        rt.settle_all();
        for _ in 0..30 { rt.frame(0.05); }
    };
    mount_draft(&mut rt, draft);
    rt.update(|s, _| { s.open_query_tab("Native Query B").unwrap(); });
    let mut b_draft = SqlEditor::from_doc(&b_doc);
    b_draft.set_main_selection(8, 0);
    mount_draft(&mut rt, b_draft);
    settled(&mut rt);
    let b = rt.state.tabs.selected().unwrap().id;
    assert_ne!(a, b);

    let press = |rt: &mut Runtime<AppState>, key: &str| {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("missing mounted {key}")).0;
        // The leading portion of a tab does not hit its separate Close.
        let x = if key.starts_with("tab-") { x + 8.0_f32.min(w / 4.0) } else { x + w * 0.5 };
        let y = y + h * 0.5;
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settled(rt);
    };
    let expect = |rt: &Runtime<AppState>, stage: &str, id, doc: &str, anchor, wrapped| {
        assert_eq!(rt.state.tabs.selected().unwrap().id, id);
        assert_eq!(rt.state.sql.doc(), doc);
        assert_eq!((rt.state.sql.selection().main().anchor, rt.state.sql.main_head()), (anchor, 0));
        assert_eq!(rt.presented("query-wrap-authored-0").is_some(), wrapped);
        if wrapped {
            assert!(query_wrap_preview_observation(&rt.state).unwrap_or_else(|| panic!("missing real painted geometry at {stage}")).2[0].1 > 1);
        } else {
            assert!(rt.presented("sql-line-0").is_some(), "legacy Query remains mounted");
        }
        assert!(rt.state.query_result_tabs.is_empty());
    };
    expect(&rt, "initial B", b, &b_doc, 8, true);
    press(&mut rt, &format!("tab-{a}"));
    expect(&rt, "initial A", a, &edited, 7, true);

    let toggle = |rt: &mut Runtime<AppState>| {
        press(rt, "rail-settings");
        press(rt, "settings-nav-editor");
        let switch = "settings-editor-soft-wrap-switch";
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some(switch) && e.role == "switch" && e.focusable));
        press(rt, switch);
        press(rt, "settings-back");
    };
    toggle(&mut rt);
    assert_eq!(preference.get(), Some(false));
    expect(&rt, "OFF A", a, &edited, 7, false);
    press(&mut rt, &format!("tab-{b}"));
    expect(&rt, "OFF B", b, &b_doc, 8, false);

    toggle(&mut rt);
    assert_eq!(preference.get(), Some(true));
    expect(&rt, "ON B", b, &b_doc, 8, true);
    press(&mut rt, &format!("tab-{a}"));
    expect(&rt, "ON A", a, &edited, 7, true);

    let owner = query_wrap_preview_observation(&rt.state).unwrap().0.to_owned();
    let token = rt.bind_wrapped_hit(&owner, "query-wrap-authored-0").unwrap();
    let (_, [x, y, _, h]) = rt.committed_wrapped_caret(&token, 7, false, false).unwrap();
    rt.pointer_down(x, y + h * 0.5);
    rt.frame(0.016);
    rt.pointer_up(x, y + h * 0.5);
    rt.frame(0.016);
    rt.key(KeyEvent { key: Key::Command('z'), mods: Mods::default() });
    settled(&mut rt);
    assert_eq!(rt.state.sql.doc(), a_doc, "one normal Undo restores the pre-toggle draft");
    assert_eq!((rt.state.sql.selection().main().anchor, rt.state.sql.main_head()), (a_end, a_end));
    assert!(rt.state.query_result_tabs.is_empty());
}
