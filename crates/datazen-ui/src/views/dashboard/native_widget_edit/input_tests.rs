use super::*;

fn lease() -> LeaseId {
    LeaseId::from_host_id("lease".into())
}

#[test]
fn closing_and_reopening_cannot_redirect_an_old_input_or_clear_validation() {
    let mut state = AppState::default();
    let field = pending_input(8, |draft| &mut draft.sql);
    state.dashboard.native_dashboard_selection.widget_edit.serial = 8;
    field(&mut state).text = "detached".into();
    assert_eq!(state.shell.detached_input.text, "detached");
    let edit = &mut state.dashboard.native_dashboard_selection.widget_edit;
    edit.serial = 9;
    edit.pending = Some(PendingDraft {
        target: PendingTarget {
            board: "board".into(),
            widget: None,
        },
        lease: lease(),
        opener_ring: false,
        title: TextEdit::new("订单"),
        sql: TextEdit::new("SELECT 1"),
        invalid: true,
    });
    field(&mut state).text = "old event".into();
    let pending = state
        .dashboard.native_dashboard_selection
        .widget_edit
        .pending
        .as_ref()
        .unwrap();
    assert!(pending.invalid);
    assert_eq!(pending.sql.text, "SELECT 1");

    let current = pending_input(9, |draft| &mut draft.sql);
    current(&mut state).ime(&rune::Ime::Preedit("列".into(), None, Vec::new()));
    let pending = state
        .dashboard.native_dashboard_selection
        .widget_edit
        .pending
        .as_mut()
        .unwrap();
    assert!(!pending.invalid);
    assert!(!pending_can_save(pending));
    pending.sql.cancel_composition();
    assert!(pending_can_save(pending));
}

#[test]
fn changed_chart_generation_refuses_a_delayed_axis_edit() {
    let mut state = AppState::default();
    let chart = std::sync::Arc::new(datazen_ui_api::NativeDashboardQueryChart {
        preferred_display: Display::Chart,
        config: Default::default(),
        table: datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable {
            columns: Vec::new(),
            rows: Vec::new(),
            truncated: false,
        },
        config_revision: None,
    });
    let edit = &mut state.dashboard.native_dashboard_selection.widget_edit;
    edit.serial = 3;
    edit.draft = Some(Draft {
        target: Target {
            board_id: "board".into(),
            widget_id: "chart".into(),
            workflow_id: "query".into(),
            source: Source::QueryChart {
                expected:
                    datazen_ui_api::NativeDashboardQueryChartConfigRevision::from_host_revision(
                        "rev".into(),
                    ),
            },
        },
        lease: lease(),
        original_title: "Orders".into(),
        title: TextEdit::new("Orders"),
        invalid: false,
        ring: false,
        failure: None,
        details: None,
        settings: None,
        presentation: Some(PresentationDraft {
            config: chart.config.clone(),
            chart,
            display: Display::Chart,
            generation: 5,
            y_axes: TextEdit::new("amount"),
            open: None,
        }),
    });
    edit_drawer::axes_input(3, 4)(&mut state).text = "stale".into();
    assert_eq!(edit_drawer::axes_input(3, 5)(&mut state).text, "amount");
    edit_drawer::axes_input(3, 5)(&mut state).text = "price".into();
    let axes = state
        .dashboard.native_dashboard_selection
        .widget_edit
        .draft
        .as_ref()
        .unwrap()
        .presentation
        .as_ref()
        .unwrap();
    assert_eq!(axes.y_axes.text, "price");
}
