use super::{UnimplementedAdapter, DESKTOP_NOT_IMPLEMENTED};
use crate::ports::{ConnectionPort, DashboardEditorPort, DashboardPort, TablePort, WorkflowPort};

#[test]
fn the_unwired_adapter_answers_every_method_with_the_fixed_error() {
    let mut adapter = UnimplementedAdapter;
    assert_eq!(
        adapter.list_connections().unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "list_connections is not wired yet"
    );
    assert_eq!(
        adapter
            .read_table_page("customers", 0, 25, None, None)
            .unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "read_table_page is not wired yet"
    );
    let edits = vec![(0u32, String::from("name"), String::from("alice"))];
    assert_eq!(
        adapter.commit_cells("customers", &edits).unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "commit_cells is not wired yet"
    );
    // N13: the workflow and dashboard surface starts declined like every
    // other host method; the memory port stays the fallback.
    assert_eq!(
        adapter.dashboard_widgets().unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "dashboard_widgets is not wired yet"
    );
    assert_eq!(
        adapter
            .save_dashboard_widget("Users", "SELECT 1")
            .unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "save_dashboard_widget is not wired yet"
    );
    assert_eq!(
        adapter.widget_bars(1).unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "widget_bars is not wired yet"
    );
    assert_eq!(
        adapter.workflows().unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "workflows is not wired yet"
    );
    assert_eq!(
        adapter
            .save_workflow("nightly", &["SELECT 1".to_owned()])
            .unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "save_workflow is not wired yet"
    );
    assert_eq!(
        adapter.run_workflow("nightly").unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED,
        "run_workflow is not wired yet"
    );
}
