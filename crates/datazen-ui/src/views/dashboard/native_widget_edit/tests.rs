use super::*;
use datazen_ui_api::native_dashboard_widget_edit::MAX_TITLE_BYTES;

#[test]
fn title_draft_rejects_blank_controls_and_over_limit_bytes() {
    assert!(valid_title("  订单  "));
    assert!(!valid_title(" \t"));
    assert!(!valid_title("row\nnew"));
    assert!(valid_title(&"x".repeat(MAX_TITLE_BYTES)));
    assert!(!valid_title(&"é".repeat(MAX_TITLE_BYTES)));
}

#[test]
fn captured_workflow_title_reuses_the_shared_drawer_without_legacy_sources() {
    assert!(uses_shared_title_drawer(&Source::WorkflowTable {
        run_id: "captured-run".into()
    }));
    assert!(!uses_shared_title_drawer(&Source::LegacyReport));
    assert!(!uses_shared_title_drawer(&Source::Projection {
        ticket: datazen_ui_api::native_dashboard_workflow_widget::Ticket([0; 32]),
    }));
}

#[test]
fn same_name_never_owns_another_widget_or_old_workflow_capture() {
    let target = Target {
        board_id: "board".into(),
        widget_id: "widget".into(),
        workflow_id: "workflow".into(),
        source: Source::WorkflowTable {
            run_id: "old".into(),
        },
    };
    let mut widget = NativeDashboardWidgetIdentity {
        id: "widget".into(),
        title: "duplicate".into(),
        workflow_id: "workflow".into(),
        source: NativeDashboardWidgetSource::SavedWorkflowTable,
        captured_run_id: Some("old".into()),
        layout: Default::default(),
    };
    assert!(matches_target(&widget, &target));
    widget.captured_run_id = Some("new".into());
    assert!(!matches_target(&widget, &target));
    widget.captured_run_id = Some("old".into());
    widget.id = "neighbor".into();
    assert!(!matches_target(&widget, &target));
}
