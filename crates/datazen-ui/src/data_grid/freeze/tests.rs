use datazen_ui_api::{
    AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile, DatabaseNode, DesktopAdapter,
    SchemaNode, TabKind, TablePage,
};
use std::{cell::RefCell, rc::Rc};

use super::*;

mod cells;
mod filters;
mod presentation_owner;

fn customer_table() -> AppState {
    customer_table_with_copy_data(false)
}

fn customer_table_with_copy_data(typed: bool) -> AppState {
    let mut state = AppState::default();
    state.desktop = Box::new(crate::data_grid::tests::FileGrid);
    state.active = Section::Workspace;
    state.connection.desktop_connection = Some("profile".into());
    state.connection.navigator_value_search_session_generation = Some(10);
    state.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: "profile".into(),
        name: "Fixture".into(),
        engine: "sqlite".into(),
        host: None,
    }]);
    state.connection.desktop_catalog = Some(Catalog {
        databases: vec![DatabaseNode {
            name: "fixture".into(),
            schemas: vec![SchemaNode {
                name: "main".into(),
                tables: vec!["customers".into()],
                views: Vec::new(),
            }],
        }],
    });
    state.tabs.open(TabKind::Table, "customers").unwrap();
    let page = TablePage {
        table: "customers".into(),
        columns: vec!["id".into(), "first name".into(), "分数".into()],
        rows: vec![vec!["1".into(), "Ana".into(), "7".into()]],
        page: 0,
        page_size: 25,
        total_rows: 1,
        sort: None,
        filter: None,
        primary_key: vec!["id".into()],
        read_only: None,
    };
    if typed {
        use datazen_ui_api::{NativeCellCopyKind::*, NativeTablePage, NativeTableRowCount};
        let mut page = page;
        page.rows = vec![
            vec!["1".into(), "  完整\tvalue\nend ".into(), "".into()],
            vec!["2".into(), "".into(), "\u{fffd}".into()],
        ];
        page.total_rows = 2;
        state.table.active.grid.load_native_table_page(&NativeTablePage {
            applied_plan: None,
            page,
            column_types: vec![],
            primitive_identity_proven: false,
            bounded_offset: false,
            row_count: NativeTableRowCount::Exact(2),
            cell_copy_kinds: vec![
                vec![Unsupported, Text, Null],
                vec![Unsupported, Text, Unsupported],
            ],
        });
    } else {
        state.table.active.grid.load_page(&page);
    }
    state.table.active.grid.select(0, 1);
    state
}

fn click(rt: &mut rune::Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(0.0);
}

#[test]
fn action_is_bound_to_the_open_popup_and_keeps_raw_prefix_and_selection() {
    let mut state = customer_table();
    let lease = header_lease(&state).unwrap();
    let point = PointerPress { x: 20.0, y: 30.0 };
    assert_eq!(frozen_columns(&state), Some(0));
    open(&mut state, lease, 0, point);
    let superseded = state.table.table_freeze.nonce;
    open(&mut state, lease, 1, point);
    let current = state.table.table_freeze.nonce;
    apply(&mut state, superseded, true);
    assert_eq!(frozen_columns(&state), Some(0));
    apply(&mut state, current, true);
    assert_eq!(frozen_columns(&state), Some(2));
    assert_eq!(state.table.active.grid.focus(), (0, 1));
    assert_eq!(state.table.active.grid.copy_tsv(), "Ana");
    assert_eq!(state.table.active.grid.dirty_cells(), 0);
    assert_eq!(
        state.table.table_freeze.tabs[&lease.tab].columns,
        ["id", "first name"]
    );

    state.next_read_generation();
    apply(&mut state, current, false);
    assert_eq!(frozen_columns(&state), Some(2));
    assert!(current_menu(&state).is_none());

    let same_name = state.tabs.open(TabKind::Table, "customers").unwrap();
    assert_eq!(frozen_columns(&state), Some(0));
    open(&mut state, lease, 1, point);
    assert!(!blocks_grid_keys(&state));
    assert!(state.tabs.close(same_name));
    assert_eq!(frozen_columns(&state), Some(2));
    state.connection.navigator_value_search_session_generation = Some(11);
    assert_eq!(frozen_columns(&state), Some(0));
}

#[test]
fn visibility_changes_remap_the_displayed_prefix_and_invalidate_old_header_actions() {
    let mut state = customer_table();
    let lease = header_lease(&state).unwrap();
    let point = PointerPress { x: 20.0, y: 30.0 };
    open(&mut state, lease, 1, point);
    let nonce = state.table.table_freeze.nonce;
    apply(&mut state, nonce, true);
    assert_eq!(frozen_columns(&state), Some(2));

    state
        .table.active.grid
        .set_displayed_columns(Some(&["first name".into(), "分数".into()]));
    assert_eq!(state.table.active.grid.displayed_raw(0), Some(1));
    assert_eq!(state.table.active.grid.displayed_raw(1), Some(2));
    assert_eq!(frozen_columns(&state), Some(2));
    apply(&mut state, nonce, false);
    assert_eq!(
        frozen_columns(&state),
        Some(2),
        "old viewport menu cannot unfreeze"
    );
    state.table.active.grid.set_displayed_columns(Some(&[]));
    assert_eq!(frozen_columns(&state), Some(0));
    state.table.active.grid.set_displayed_columns(None);
    assert_eq!(
        frozen_columns(&state),
        Some(2),
        "zero displayed was not a reset"
    );
}

#[test]
fn scope_rejects_inline_edits_loading_and_out_of_scope_routes() {
    let mut state = customer_table();
    let lease = header_lease(&state).unwrap();
    let point = PointerPress { x: 20.0, y: 30.0 };
    state.table.active.grid.begin_edit();
    assert!(state.table.active.grid.is_editing());
    open(&mut state, lease, 1, point);
    assert!(current_menu(&state).is_none());
    state.table.active.grid.cancel_edit();
    state.table.table_loading = Some(1);
    open(&mut state, lease, 1, point);
    assert!(current_menu(&state).is_none());
    state.table.table_loading = None;
    open(&mut state, lease, 1, point);
    state.table.table_view = TableView::Ddl;
    assert!(retire_stale_menu(&mut state));
    assert_eq!(frozen_columns(&state), None);
    state.table.table_view = TableView::Data;
    state.connection.desktop_connections.as_mut().unwrap()[0].engine = "postgresql".into();
    assert!(header_lease(&state).is_none());
}

#[test]
fn file_grid_requires_the_current_profile_and_a_matching_file_capability() {
    let mut state = customer_table();
    for (engine, supported) in [
        ("fixture-file", true),
        ("fixture-server", false),
        ("unknown", false),
        ("SQLITE", false),
        ("sqlite", true),
    ] {
        state.connection.desktop_connections.as_mut().unwrap()[0].engine = engine.into();
        assert_eq!(state.has_file_table_profile(), supported, "{engine}");
        assert_eq!(header_lease(&state).is_some(), supported, "{engine}");
    }
    state.connection.desktop_connection = Some("other".into());
    assert!(header_lease(&state).is_none());
    state.connection.desktop_connection = Some("profile".into());
    state.desktop = Box::new(datazen_ui_api::UnimplementedAdapter);
    assert!(header_lease(&state).is_none());
}

#[test]
fn file_catalog_resolution_keeps_display_aliases_out_of_live_operations() {
    let state = customer_table();
    for name in [
        "fixture-file",
        "sqlite",
        "SQLITE",
        "fixture-server",
        "unknown",
    ] {
        let file = state.file_catalog(name);
        assert_eq!(
            file.map(|f| f.engine),
            match name {
                "fixture-file" => Some("fixture-file"),
                "sqlite" | "SQLITE" => Some("sqlite"),
                _ => None,
            }
        );
        assert_eq!(
            state.is_canonical_file_engine(name),
            matches!(name, "fixture-file" | "sqlite")
        );
    }
}

#[test]
fn stale_cell_commands_cannot_dismiss_a_new_header_or_change_the_selected_column() {
    let mut state = customer_table();
    let Some(lease) = header_lease(&state) else {
        panic!("expected a writable test table")
    };
    let point = PointerPress { x: 20.0, y: 30.0 };
    open_cell(&mut state, lease, 0, 1, 1, point, true);
    let old = state.table.table_freeze.nonce;
    assert!(menu_is_current(&state, old));
    open(&mut state, lease, 2, point);
    let header = state.table.table_freeze.nonce;
    assert!(take_cell(&mut state, old).is_none());
    assert!(take_cell(&mut state, header).is_none());
    assert!(menu_is_current(&state, header));
    open_cell(&mut state, lease, 0, 2, 2, point, false);
    let live = state.table.table_freeze.nonce;
    assert!(take_cell(&mut state, old).is_none());
    let Some((owner, display, cell)) = take_cell(&mut state, live) else {
        panic!("expected current cell")
    };
    assert_eq!(owner, lease);
    assert_eq!((display, cell.row, cell.raw), (2, 0, 2));
    assert_eq!(cell.name, "分数");
    assert!(!cell.restore_grid);
    assert!(take_cell(&mut state, live).is_none());
}
