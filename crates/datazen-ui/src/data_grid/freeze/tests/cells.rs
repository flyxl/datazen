use super::*;

#[test]
fn genuine_cell_menu_copies_clicked_raw_column_not_focused_cell_or_visible_position() {
    use rune::{Env, Runtime};
    let mut state = customer_table();
    state
        .table.active.grid
        .set_displayed_columns(Some(&["first name".into(), "分数".into()]));
    let clipboard = rune::clipboard::memory();
    let mut rt = Runtime::new(
        state,
        crate::view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.use_clipboard(&clipboard);
    rt.frame(0.0);
    let secondary = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("mounted cell");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
    };
    let click = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("mounted menu");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
    };
    let original = rt.state.table.active.grid.focus();
    secondary(&mut rt, "cell-0-2");
    click(&mut rt, "table-cell-context-item0");
    click(&mut rt, "table-cell-context-item0-sub-item0");
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("分数")
    );
    assert_eq!(rt.state.table.active.grid.focus(), original);
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
    assert_eq!(rt.state.table.active.grid.copy_tsv(), "Ana");
    assert!(!blocks_grid_keys(&rt.state));
    secondary(&mut rt, "cell-0-1");
    click(&mut rt, "table-cell-context-item0");
    let (x, y) = rt.find("table-cell-context-item0-sub-item0").unwrap();
    rt.pointer_down(x, y);
    let menu = current_menu(&rt.state).unwrap();
    let (lease, point, nonce) = (menu.lease, menu.point, menu.nonce);
    open_cell(&mut rt.state, lease, 0, 0, 1, point, false);
    let replacement = current_menu(&rt.state).unwrap().nonce;
    assert_ne!(replacement, nonce);
    rt.pointer_up(x, y);
    assert_eq!(current_menu(&rt.state).unwrap().nonce, replacement);
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("分数")
    );

    rt.state
        .table.active.grid
        .set_displayed_columns(Some(&["id".into(), "分数".into()]));
    assert!(retire_stale_menu(&mut rt.state));
    rt.frame(0.0);
    assert!(!blocks_grid_keys(&rt.state));
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("分数")
    );
    let lease = header_lease(&rt.state).unwrap();
    open_cell(
        &mut rt.state,
        lease,
        999,
        0,
        0,
        PointerPress { x: 0., y: 0. },
        false,
    );
    assert!(
        current_menu(&rt.state).is_none(),
        "empty tail is never a data cell"
    );
}

#[test]
fn binary_detail_keeps_exact_bytes_and_retires_on_real_poll_projection() {
    use datazen_ui_api::{
        NativeCellCopyKind::{BinaryPreview, Scalar, Text},
        NativeTablePage, NativeTableRowCount,
    };
    use rune::{Env, Runtime};
    let mut state = customer_table();
    state.save_builtin_language("en");
    state.table.active.grid.load_native_table_page(&NativeTablePage {
        page: TablePage {
            table: "customers".into(),
            columns: vec!["id".into(), "payload".into(), "memo".into()],
            rows: vec![vec!["1".into(), "[0,128,255]".into(), "sibling".into()]],
            page: 0,
            page_size: 25,
            total_rows: 1,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: None,
        },
        column_types: vec!["INTEGER".into(), "BLOB".into(), "TEXT".into()],
        row_count: NativeTableRowCount::Exact(1),
        primitive_identity_proven: false,
        bounded_offset: false,
        applied_plan: None,
        cell_copy_kinds: vec![vec![
            Scalar,
            BinaryPreview(std::sync::Arc::<[u8]>::from([0u8, 128, 255])),
            Text,
        ]],
    });
    let mut rt = Runtime::new(
        state,
        crate::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.poll = Some(crate::app_poll);
    rt.frame(0.0);
    let click = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("live requested element");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    };
    click(&mut rt, "cell-0-1");
    let middle = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("live middle target");
        rt.button_down(x, y, rune::PointerButton::Middle);
        rt.frame(0.0);
        rt.button_up(x, y, rune::PointerButton::Middle);
        rt.settle_all();
        rt.frame(0.0);
    };
    middle(&mut rt, "cell-0-1");
    assert!(rt.find("table-cell-quick-look-binary-row-0").is_some());
    assert_eq!(rt.state.table.active.grid.focus(), (0, 1));
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("table-cell-quick-look").is_none());
    click(&mut rt, "content-toolbar-detail-toggle");
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("detail-owned-field-1-quick-look-"))
        .unwrap();
    for (key, expected) in [
        ("detail-owned-field-0-scalar", "1"),
        ("detail-owned-field-1-binary-size", "3 bytes"),
    ] {
        assert!(
            rt.elements().iter().any(|e| !e.exiting
                && e.key.as_deref() == Some(key)
                && e.text.as_deref() == Some(expected)),
            "{key} should display {expected}"
        );
    }
    middle(&mut rt, "detail-owned-field-1-binary-size");
    assert!(rt.find("table-detail-quick-look").is_some());
    assert!(rt.find("table-cell-quick-look").is_none());
    assert!(rt.elements().into_iter().any(|e| !e.exiting
        && e.key.as_deref() == Some("table-detail-quick-look-binary-row-0")
        && e.text.as_deref().is_some_and(|t| t.contains("00 80 ff"))));
    rt.state
        .table.active.grid
        .set_displayed_columns(Some(&["id".into(), "memo".into()]));
    rt.invalidate();
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("table-detail-quick-look").is_none());
    assert!(rt.find(&key).is_none());
    assert!(!rt.elements().into_iter().any(|e| e.focused
        && e.key
            .as_deref()
            .is_some_and(|k| k == key || k.starts_with("table-detail-quick-look"))));
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
}

#[test]
fn physical_middle_uses_off_selection_blob_and_json_without_moving_owner() {
    use datazen_ui_api::{
        NativeCellCopyKind::{BinaryPreview, Text, Unsupported},
        NativeTablePage, NativeTableRowCount,
    };
    use rune::{Env, PointerButton, Runtime};
    let mut state = customer_table();
    let json = r#" { "owned": ["R39_OWNED_MIDDLE_界"] } "#;
    state.table.active.grid.load_native_table_page(&NativeTablePage {
        page: TablePage {
            table: "customers".into(),
            columns: vec!["id".into(), "payload".into(), "memo".into()],
            rows: vec![
                vec![
                    "1".into(),
                    "not a binary candidate".into(),
                    "other row".into(),
                ],
                vec![
                    "2".into(),
                    "lossy rendering must not be used".into(),
                    json.into(),
                ],
            ],
            page: 0,
            page_size: 25,
            total_rows: 2,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: Some("fixture".into()),
        },
        column_types: vec!["INTEGER".into(), "BLOB".into(), "TEXT".into()],
        row_count: NativeTableRowCount::Exact(2),
        primitive_identity_proven: false,
        bounded_offset: false,
        applied_plan: None,
        cell_copy_kinds: vec![
            vec![Unsupported, Text, Text],
            vec![
                Unsupported,
                BinaryPreview(std::sync::Arc::<[u8]>::from([0u8, 128, 255])),
                Text,
            ],
        ],
    });
    let mut rt = Runtime::new(
        state,
        crate::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.poll = Some(crate::app_poll);
    rt.frame(0.0);
    let (x, y) = rt.find("cell-0-0").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    let owner = rt.state.table.active.grid.detail_row_owner();
    assert_eq!(owner.map(|(row, _)| row), Some(0));
    let middle = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("live off-selection target");
        rt.button_down(x, y, PointerButton::Middle);
        rt.frame(0.0);
        rt.button_up(x, y, PointerButton::Middle);
        rt.settle_all();
        rt.frame(0.0);
    };
    middle(&mut rt, "cell-0-1");
    assert!(
        rt.find("table-cell-quick-look").is_none(),
        "declared BLOB display text proves no bytes"
    );
    middle(&mut rt, "cell-1-1");
    assert!(rt.elements().into_iter().any(|e| !e.exiting
        && e.key.as_deref() == Some("table-cell-quick-look-binary-row-0")
        && e.text.as_deref().is_some_and(|t| t.contains("00 80 ff"))));
    assert_eq!(rt.state.table.active.grid.focus(), (0, 0));
    assert_eq!(rt.state.table.active.grid.detail_row_owner(), owner);
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("table-cell-quick-look").is_none());
    assert!(rt
        .elements()
        .into_iter()
        .any(|e| e.focused && e.focus_visible && e.key.as_deref() == Some("data-grid-scroll")));
    middle(&mut rt, "cell-1-2");
    assert!(rt.find("table-cell-quick-look-json-tree").is_some());
    assert_eq!(rt.state.table.active.grid.focus(), (0, 0));
    assert_eq!(rt.state.table.active.grid.detail_row_owner(), owner);
    rt.state
        .table.active.grid
        .set_displayed_columns(Some(&["id".into(), "payload".into()]));
    rt.invalidate();
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(
        rt.find("table-cell-quick-look").is_none(),
        "projection retirement closes the old modal"
    );
    assert!(rt.find("cell-1-2").is_none());
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
}

#[test]
fn editable_quick_look_cancel_escape_and_save_only_touch_modal_or_local_draft() {
    use datazen_ui_api::{
        ColumnFilter, ColumnSort, DesktopAdapter,
        NativeCellCopyKind::{Text, Unsupported},
        NativeTablePage, NativeTableRowCount,
    };
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    struct DraftOnly;
    datazen_ui_api::default_desktop_ports!(DraftOnly, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for DraftOnly {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::QueryPort for DraftOnly {
        fn native_editor_profile(
            &self,
            engine: &str,
        ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
            crate::data_grid::tests::editor_profile(engine)
        }
    }

    impl datazen_ui_api::ports::TablePort for DraftOnly {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("Quick Look never rereads the table")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("Quick Look cannot commit to the adapter")
        }

        fn supports_native_cell_preview(&self) -> bool {
            true
        }
    }

    impl DesktopAdapter for DraftOnly {
        fn begin_job(&mut self, _: datazen_ui_api::AdapterJob) -> bool {
            panic!("Quick Look save/cancel must not enqueue PreviewCells or CommitCells")
        }
    }
    let raw = "source ".repeat(25);
    let mut state = customer_table();
    state.desktop = Box::new(DraftOnly);
    state.table.active.grid.load_native_table_page(&NativeTablePage {
        page: TablePage {
            table: "customers".into(),
            columns: vec!["id".into(), "memo".into()],
            rows: vec![
                vec!["1".into(), raw.clone()],
                vec!["2".into(), "second row ".repeat(25)],
            ],
            page: 0,
            page_size: 25,
            total_rows: 2,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: None,
        },
        column_types: vec!["INTEGER".into(), "TEXT".into()],
        row_count: NativeTableRowCount::Exact(2),
        primitive_identity_proven: false,
        bounded_offset: false,
        applied_plan: None,
        cell_copy_kinds: vec![vec![Unsupported, Text], vec![Unsupported, Text]],
    });
    let mut rt = Runtime::new(
        state,
        crate::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let click = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("live requested element");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    };
    click(&mut rt, "cell-0-1");
    click(&mut rt, "content-toolbar-detail-toggle");
    let opener = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("detail-owned-field-1-quick-look-"))
        .unwrap();
    let edit_click = |rt: &mut Runtime<AppState>| {
        let input = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.key.as_deref() == Some("input")
                    && !e.exiting
                    && e.path.contains("/table-detail-quick-look-editor/")
            })
            .expect("actual TextArea input");
        let [x, y, w, h] = input.visible;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert!(
            rt.elements().into_iter().any(|element| {
                element.focused && element.path.contains("/table-detail-quick-look-editor/")
            }),
            "clicking the Quick Look editor must focus its text input"
        );
    };
    rt.state.table.active.grid.set_editable(false);
    rt.invalidate();
    rt.frame(0.0);
    click(&mut rt, &opener);
    assert!(rt.find("table-detail-quick-look-content").is_some());
    assert!(rt.find("table-detail-quick-look-editor").is_none());
    assert!(rt.find("table-detail-quick-look-save").is_none());
    click(&mut rt, "table-detail-quick-look-cancel");
    rt.state.table.active.grid.set_editable(true);
    rt.invalidate();
    rt.frame(0.0);
    let (x, y) = rt.find("cell-1-1").expect("unselected memo cell");
    rt.button_down(x, y, rune::PointerButton::Middle);
    rt.frame(0.0);
    rt.button_up(x, y, rune::PointerButton::Middle);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("table-cell-quick-look-editor").is_some());
    assert!(rt.find("table-cell-quick-look-save").is_some());
    assert_eq!(rt.state.table.active.grid.focus(), (0, 1));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("table-cell-quick-look").is_none());
    assert!(rt.state.table.active.grid.commit_batch().is_none());
    for via_escape in [false, true] {
        click(&mut rt, &opener);
        edit_click(&mut rt);
        rt.paste("draft-not-saved");
        rt.frame(0.0);
        assert!(rt.elements().into_iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.contains("draft-not-saved"))));
        assert!(rt.state.table.active.grid.commit_batch().is_none());
        if via_escape {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.settle_all();
            rt.frame(0.0);
        } else {
            click(&mut rt, "table-detail-quick-look-cancel");
        }
        assert!(rt.find("table-detail-quick-look").is_none());
        assert!(rt.state.table.active.grid.commit_batch().is_none());
        assert_eq!(rt.state.table.active.grid.original(0, 1), raw);
        assert!(rt.elements().into_iter().any(|e| !e.exiting
            && e.focused
            && e.key.as_deref() == Some(opener.as_str())
            && e.focus_visible == via_escape));
    }
    click(&mut rt, &opener);
    edit_click(&mut rt);
    rt.paste("only-local");
    rt.frame(0.0);
    click(&mut rt, "table-detail-quick-look-save");
    assert!(rt.find("table-detail-quick-look").is_none());
    assert_eq!(rt.state.table.active.grid.original(0, 1), raw);
    let batch = rt
        .state
        .table.active.grid
        .commit_batch()
        .expect("Save staged a normal Grid draft");
    assert_eq!(batch.rows[0].changes[0].0, "memo");
    assert_eq!(batch.rows[0].changes[0].1.as_deref(), Some(raw.as_str()));
    let staged = batch.rows[0].changes[0].2.as_deref().expect("staged text");
    assert!(staged.contains("only-local"));
    assert!(!staged.contains("draft-not-saved"));
    assert!(rt.elements().into_iter().any(|e| !e.exiting
        && e.key.as_deref() == Some("detail-owned-field-1-staged-text")
        && e.text.as_deref() == Some(staged)));
    assert!(
        rt.find(&opener).is_none(),
        "draft does not resurrect the loaded-value action"
    );
    assert_eq!(
        rt.state.table.active.grid.copy_source_cell(0, 1),
        None,
        "display-only draft cannot enter the attested copy path"
    );
    assert!(rt.elements().into_iter().any(|e| !e.exiting
        && e.focused
        && e.key.as_deref() == Some("content-toolbar-detail-toggle")));
}

#[test]
fn mounted_cell_copy_uses_exact_typed_value_and_hides_unsupported_cells() {
    use rune::{Env, Runtime};
    let clipboard = rune::clipboard::memory();
    let mut rt = Runtime::new(
        customer_table_with_copy_data(true),
        crate::view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.use_clipboard(&clipboard);
    rt.frame(0.0);
    let open = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect("mounted cell");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
    };
    for (cell, expected) in [
        ("cell-0-1", "  完整\tvalue\nend "),
        ("cell-0-2", ""),
        ("cell-1-1", ""),
    ] {
        open(&mut rt, cell);
        let (x, y) = rt.find("table-cell-context-item0").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
        assert_eq!(
            clipboard.text().as_deref().map(String::as_str),
            Some(expected)
        );
    }
    assert_eq!(
        rt.state.table.active.grid.focus(),
        (0, 1),
        "right-click did not move the selection"
    );
    open(&mut rt, "cell-1-2");
    assert!(
        rt.find("table-cell-context-menu").is_some(),
        "metadata action remains"
    );
    assert!(
        rt.find("table-cell-context-item1").is_none(),
        "unsupported binary is not copyable"
    );
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(""));
    assert_eq!(rt.state.table.active.grid.dirty_cells(), 0);
}
