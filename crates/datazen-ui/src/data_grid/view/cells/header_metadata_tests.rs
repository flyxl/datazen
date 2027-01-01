use super::*;
use rune::{Cx, Env, Runtime};

fn view(state: &crate::AppState, _: &mut Cx<crate::AppState>) -> El {
    let grid = &state.grid;
    let paint = CellPaint::for_slot(state, GridSlot::Table, false);
    // Deliberately include one inconsistent raw slot to exercise the
    // missing metadata guard at the actual renderer boundary.
    row()
        .key("probe-headers")
        .child(header_cell(grid, GridSlot::Table, (0, 0), paint, 40.0))
        .child(header_cell(grid, GridSlot::Table, (1, 1), paint, 40.0))
        .child(header_cell(grid, GridSlot::Table, (2, 2), paint, 40.0))
        .child(el().key("probe-tail").w(20.0).h(40.0))
}

#[test]
fn missing_column_metadata_has_no_fabricated_header_while_empty_alias_is_real() {
    let mut state = crate::AppState::default();
    state.grid.load_page(&datazen_ui_api::TablePage {
        table: "actual".into(),
        columns: vec!["id".into(), String::new()],
        rows: Vec::new(),
        page: 0,
        page_size: 100,
        total_rows: 0,
        sort: None,
        filter: None,
        primary_key: vec!["id".into()],
        read_only: None,
    });
    state.grid.cols = 3; // Test-only malformed slot, never a normal page.
    state.grid.set_column_widths(vec![140, 120, 160]);
    assert_eq!(state.grid.column_name(1), Some(""));
    assert_eq!(state.grid.column_name(2), None);
    let mut runtime = Runtime::new(state, view, (640.0, 200.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let nodes = runtime.elements();
    let headers = nodes
        .iter()
        .filter(|node| node.role == "columnheader")
        .map(|node| node.key.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(headers, vec![Some("head-0"), Some("head-1")]);
    assert!(!nodes.iter().any(|node| node.text.as_deref() == Some("c2")));
    assert!(!nodes
        .iter()
        .any(|node| node.key.as_deref() == Some("head-2")));
    // Missing-slot geometry must not collapse the reserved width. Measure
    // the sibling after all three slots rather than the stretchable parent.
    let first = nodes
        .iter()
        .find(|node| node.key.as_deref() == Some("head-0"))
        .unwrap();
    let tail = nodes
        .iter()
        .find(|node| node.key.as_deref() == Some("probe-tail"))
        .unwrap();
    assert!((tail.rect[0] - first.rect[0] - 420.0).abs() < 0.5);
}
