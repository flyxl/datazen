use super::*;

#[test]
fn retained_table_lease_never_matches_another_board_widget_or_run() {
    let widget = NativeDashboardWidgetIdentity {
        id: "tabular".into(),
        title: "Same title".into(),
        workflow_id: "saved-flow".into(),
        source: NativeDashboardWidgetSource::SavedWorkflowTable,
        captured_run_id: Some("run-a".into()),
        layout: Default::default(),
    };
    let lease = RetainedExpansion {
        board: "board-a".into(),
        widget: widget.clone(),
        serial: 0,
        opener_ring: false,
        config: RetainedChartControls::default(),
        query_owner: None,
        body: RetainedBody::Table(Arc::new(NativeWorkflowDashboardTable {
            columns: Vec::new(),
            rows: Vec::new(),
            truncated: false,
        })),
    };
    assert!(lease.matches_tile("board-a", &widget));
    assert!(!lease.matches_tile("board-b", &widget));
    let mut replacement = widget.clone();
    replacement.id = "other".into();
    assert!(!lease.matches_tile("board-a", &replacement));
    let mut replacement = widget;
    replacement.captured_run_id = Some("run-b".into());
    assert!(!lease.matches_tile("board-a", &replacement));
    replacement.captured_run_id = None;
    assert!(!lease.matches_tile("board-a", &replacement));
    replacement.source = NativeDashboardWidgetSource::RetainedQueryChart;
    assert!(!lease.matches_tile("board-a", &replacement));
}
