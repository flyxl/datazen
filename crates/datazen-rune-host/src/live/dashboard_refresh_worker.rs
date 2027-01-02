//! Dashboard query refresh delivery and existing monitor observation.
use super::*;

pub(super) fn query_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_drivers: &driver_catalog::DriverCatalog,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_profiles: &Arc<crate::backend::HostProfiles>,
    worker_service: &ConnectionService,
    worker_workflows: &Arc<WorkflowRegistry>,
    worker_dashboard_store: &Arc<crate::dashboards::FileDashboardStore>,
    monitor_host: &Option<Arc<report_monitor::execution::Host>>,
    request: datazen_ui_api::NativeDashboardQueryRefresh,
) -> HostAnswer {
    let previous = worker_dashboard_store
        .latest_query_alert(&request)
        .map(|run| run.0);
    let result = runtime.block_on(query_dashboard::refresh(
        worker_drivers,
        worker_runtime,
        worker_profiles,
        worker_service,
        worker_workflows,
        worker_dashboard_store,
        &request,
    ));
    if let Some(host) = monitor_host.as_ref() {
        if let Some((_, status, alert)) = worker_dashboard_store
            .latest_query_alert(&request)
            .filter(|run| Some(&run.0) != previous.as_ref())
        {
            runtime.block_on(host.observe_interactive(
                &request.board_id,
                &request.widget_id,
                &request.workflow_id,
                status,
                alert,
            ));
        }
    }
    Deliver(AdapterDelivery::NativeDashboardQueryRefreshed { request, result })
}

pub(super) fn bars_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_drivers: &driver_catalog::DriverCatalog,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_profiles: &Arc<crate::backend::HostProfiles>,
    worker_service: &ConnectionService,
    worker_workflows: &Arc<WorkflowRegistry>,
    worker_dashboard_store: &Arc<crate::dashboards::FileDashboardStore>,
    monitor_host: &Option<Arc<report_monitor::execution::Host>>,
    generation: u32,
    id: u64,
) -> HostAnswer {
    let bars = runtime.block_on(query_dashboard::refresh_saved_sql(
        worker_drivers,
        worker_runtime,
        worker_profiles,
        worker_service,
        worker_workflows,
        worker_dashboard_store,
        id,
    ));
    if let (Some(host), Ok(run)) = (monitor_host.as_ref(), &bars) {
        runtime.block_on(host.observe_interactive(
            &run.board_id,
            &run.widget_id,
            &run.workflow_id,
            datazen::dashboard::domain::types::WidgetRunStatus::Ok,
            run.alert,
        ));
    }
    let alert_fired = bars
        .as_ref()
        .is_ok_and(|result| result.alert.is_some_and(|(fired, _)| fired));
    HostAnswer::WidgetBars {
        generation,
        id,
        bars: bars.map(|result| result.bars),
        alert_fired,
    }
}
