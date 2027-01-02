use datazen::dashboard::domain::types as core;
use datazen_ui_api::dashboard_types as ui;

#[test]
fn core_dashboard_values_move_directly_through_the_existing_ui_paths() {
    let layout: core::DashboardLayout = serde_json::from_str(r#"{"cols":12,"rowHeight":60}"#).expect("layout");
    let layout: ui::DashboardLayout = layout;
    assert_eq!(layout.cols, 12);
    let widget: core::WidgetLayout = serde_json::from_str(r#"{"x":1,"y":2,"w":6,"h":4}"#).expect("widget");
    let widget: ui::WidgetLayout = widget;
    assert_eq!((widget.x, widget.y, widget.w, widget.h), (1, 2, 6, 4));

    let status: ui::WidgetRunStatus = core::WidgetRunStatus::Timeout;
    assert_eq!(status.as_str(), "timeout");
    let index: core::RunIndexEntry = serde_json::from_str(r#"{"id":"run","startedAt":"start","status":"timeout"}"#).expect("index");
    let index: ui::RunIndexEntry = index;
    assert_eq!(index.status, status);
    let reference: core::DashboardWorkflowRef = serde_json::from_str(r#"{"workflowId":"flow","dashboardId":"board","widgetId":"card","dashboardName":"Board","widgetTitle":"Card"}"#).expect("reference");
    let reference: ui::DashboardWorkflowRef = reference;
    assert_eq!(reference.workflow_id, "flow");

    let run: core::WidgetRun = serde_json::from_str(r#"{"id":"run","dashboardId":"board","widgetId":"card","workflowId":"flow","startedAt":"start","finishedAt":"finish","status":"ok","rowCount":1,"columns":["exact"],"rows":[[9223372036854775807]]}"#).expect("report");
    let retained_rows = run.rows.as_ptr();
    let run: ui::WidgetRun = run;
    assert_eq!(run.rows.as_ptr(), retained_rows);
    assert_eq!(run.rows[0][0].as_i64(), Some(i64::MAX));
}
