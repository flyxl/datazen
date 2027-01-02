use super::*;
use crate::types::{Section, TableView};
use datazen_ui_api::{
    Catalog, ConnectionProfile, DatabaseNode, NativeCellCopyKind, NativeTablePage,
    NativeTableRowCount, SchemaNode, TabKind, TablePage,
};

#[test]
fn space_hint_needs_live_detail_owner_and_one_selected_row_not_focus_memory() {
    let mut state = AppState::default();
    state.desktop = Box::new(crate::data_grid::tests::FileGrid);
    state.active = Section::Workspace;
    state.table.table_view = TableView::Data;
    state.connection.desktop_connection = Some("fixture".into());
    state.connection.navigator_value_search_session_generation = Some(10);
    state.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: "fixture".into(),
        name: "Fixture".into(),
        engine: "sqlite".into(),
        host: None,
    }]);
    state.connection.desktop_catalog = Some(Catalog {
        databases: vec![DatabaseNode {
            name: "db".into(),
            schemas: vec![SchemaNode {
                name: "schema".into(),
                tables: vec!["a".into()],
                views: vec![],
            }],
        }],
    });
    state.tabs.open(TabKind::Table, "a").unwrap();
    state.table.active.grid.load_native_table_page(&NativeTablePage {
        page: TablePage {
            table: "a".into(),
            columns: vec!["name".into()],
            rows: vec![vec!["one".into()], vec!["two".into()]],
            page: 0,
            page_size: 25,
            total_rows: 2,
            sort: None,
            filter: None,
            primary_key: vec![],
            read_only: Some("read-only fixture".into()),
        },
        applied_plan: None,
        cell_copy_kinds: vec![
            vec![NativeCellCopyKind::Text],
            vec![NativeCellCopyKind::Text],
        ],
        column_types: vec![],
        row_count: NativeTableRowCount::Exact(2),
        primitive_identity_proven: false,
        bounded_offset: false,
    });

    assert!(available(&state));
    assert!(!can_hint_space_when_focused(&state));
    state.table.active.grid.select(0, 0);
    assert!(state.table.table_detail.grid_focus.is_none());
    assert!(can_hint_space_when_focused(&state));
    state.table.active.grid.click_cell(1, 0, true);
    assert!(!can_hint_space_when_focused(&state));
    state.table.active.grid.select(1, 0);
    assert!(can_hint_space_when_focused(&state));

    state.table.table_loading = Some(42);
    assert!(!can_hint_space_when_focused(&state));
    state.table.table_loading = None;
    state.table.table_detail.serial = u64::MAX;
    assert!(!can_hint_space_when_focused(&state));
    state.table.table_detail.serial = 0;
    state.tabs.open(TabKind::Query, "Query").unwrap();
    assert!(!can_hint_space_when_focused(&state));
}
