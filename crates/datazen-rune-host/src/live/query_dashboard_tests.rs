use std::time::Duration;

use crate::FileConnectionRepository;
use super::tests::opened_sqlite_adapter;
use super::*;
use datazen_ui_api::{
    ChartConfig, ChartType, NativeDashboardCaptureError, NativeDashboardWidgetSource,
    NativeWorkflowDashboardBindError, NativeWorkflowDashboardTarget,
};

#[test]
fn native_query_dashboard_binds_exact_retained_artifact_and_reopens_without_execution() {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(dir.path(), "readonly.sqlite", true);
    let database = dir.path().join("readonly.sqlite");
    let database_before = std::fs::read(&database).unwrap();
    let board = adapter
        .create_first_native_dashboard("Existing board")
        .unwrap();
    let sql = "SELECT '来源' AS label, 42 AS value";
    assert!(adapter.begin_job(AdapterJob::RunQuery {
        generation: 2,
        sql: sql.into()
    }));

    let artifact = (0..300)
        .find_map(|_| {
            let reply = adapter
                .poll_jobs()
                .into_iter()
                .find_map(|delivery| match delivery {
                    AdapterDelivery::QueryPage {
                        generation: 2,
                        page: Ok(_),
                        artifact,
                        ..
                    } => artifact,
                    _ => None,
                });
            if reply.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            reply
        })
        .expect("the genuine query publishes an artifact");

    let config = ChartConfig {
        chart_type: ChartType::Line,
        x_axis: Some("label".into()),
        y_axes: vec!["value".into()],
        ..ChartConfig::default()
    };
    let target = NativeWorkflowDashboardTarget::Existing {
        id: board.id.clone(),
    };
    let failed_stage = dir.path().join("workflows.json.tmp");
    std::fs::create_dir(&failed_stage).unwrap();
    assert_eq!(
        adapter.bind_native_query_dashboard(target.clone(), &artifact, "blocked", config.clone()),
        Err(NativeWorkflowDashboardBindError::WorkflowStoreUnavailable),
    );
    assert!(adapter.workflows.store().list_workflows(
        &crate::dashboards::host_scope(), datazen::workflow::WorkflowVisibility::DashboardHidden,
    ).unwrap().is_empty());
    std::fs::remove_dir(&failed_stage).unwrap();

    let mut wrong_source = artifact.clone();
    wrong_source.statement_index = 1;
    assert!(!adapter.can_attach_native_query_dashboard(&wrong_source));
    assert_eq!(
        adapter.bind_native_query_dashboard(target.clone(), &wrong_source, "bad", config.clone()),
        Err(NativeWorkflowDashboardBindError::CaptureUnavailable),
    );
    assert!(adapter
        .read_native_dashboard(&board.id)
        .unwrap()
        .unwrap()
        .widgets
        .is_empty());

    assert!(adapter.can_attach_native_query_dashboard(&artifact));
    let existing = adapter
        .bind_native_query_dashboard(target, &artifact, "Exact query chart", config.clone())
        .unwrap();
    let new = adapter
        .bind_native_query_dashboard(
            NativeWorkflowDashboardTarget::New {
                name: "New chart board".into(),
            },
            &artifact,
            "Exact query chart",
            config.clone(),
        )
        .unwrap();
    assert_ne!(existing.board.id, new.board.id);
    let history_file = dir.path().join("query-history.json");
    let history_before = std::fs::read(&history_file).ok();
    drop(adapter);

    let adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap()),
        dir.path(),
    );
    for binding in [existing, new] {
        let dashboard = adapter
            .read_native_dashboard(&binding.board.id)
            .unwrap()
            .unwrap();
        assert_eq!(dashboard.widgets.len(), 1);
        let widget = &dashboard.widgets[0];
        assert_eq!(widget.id, binding.widget_id);
        assert_eq!(
            widget.source,
            NativeDashboardWidgetSource::RetainedQueryChart
        );
        let readback = adapter
            .read_native_dashboard_query_chart(&dashboard.board.id, &widget.id, &widget.workflow_id)
            .unwrap();
        assert_eq!(readback.config, config);
        assert_eq!(
            readback.table.rows,
            vec![vec![serde_json::json!("来源"), serde_json::json!(42)]]
        );
        let recipe = futures_executor::block_on(
            adapter
                .workflows
                .get(&crate::dashboards::host_scope(), &widget.workflow_id),
        )
        .unwrap();
        assert_eq!(recipe.connection.as_deref(), Some("live"));
        assert!(
            matches!(&recipe.steps[..], [WorkflowStep::Query { sql: text, .. }] if text == sql)
        );
        assert_eq!(
            adapter.read_native_dashboard_query_chart(
                "not-the-board",
                &widget.id,
                &widget.workflow_id
            ),
            Err(NativeDashboardCaptureError::IdentityMismatch),
        );
    }
    assert_eq!(std::fs::read(&database).unwrap(), database_before);
    assert_eq!(std::fs::read(history_file).ok(), history_before);
}
