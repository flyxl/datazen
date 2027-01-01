//! Translate UI requests to worker jobs at admission, before the session can change.
#[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
use super::legacy_dashboard_report;
#[cfg(target_os = "linux")]
use super::toolbar_archive::favorites_owner;
use super::{
    dashboard_rules, effective_native_row_count_mode, native_requested_row_count,
    native_table_default_order, retained_kv, toolbar_clear, AdapterJob, DesktopAdapter, HostJob,
    LiveAdapter, NativeTableDefaultOrder, QueuedSqlAdmission, WorkflowRunTarget,
};
use datazen_ui_api::ports::DashboardPort;
use std::sync::Arc;

// The two lists only describe identical payloads. Custom admissions below stay
// in the same exhaustive match so a new UI request always requires a decision.
macro_rules! route {
    ($job:expr, $session:expr;
        forward { $( $direct:ident { $( $field:ident ),+ } )* }
        scoped { $( $sql:ident { $( $arg:ident ),+ } )* }
        $($custom:tt)*
    ) => {
        match $job {
            $(AdapterJob::$direct { $($field),+ } => HostJob::$direct { $($field),+ },)*
            $(AdapterJob::$sql { $($arg),+ } => HostJob::$sql {
                session: QueuedSqlAdmission::capture($session),
                $($arg),+
            },)*
            $($custom)*
        }
    };
}

impl LiveAdapter {
    fn table_read_options(
        &self,
    ) -> (
        NativeTableDefaultOrder,
        Option<datazen_driver_api::CountStrategy>,
    ) {
        self.settings_document
            .lock()
            .ok()
            .map(|doc| {
                (
                    native_table_default_order(&doc),
                    native_requested_row_count(effective_native_row_count_mode(&doc)),
                )
            })
            .unwrap_or_default()
    }

    pub(super) fn send_job(&self, job: HostJob) -> bool {
        self.jobs
            .lock()
            .is_ok_and(|sender| sender.send(job).is_ok())
    }

    pub(super) fn enqueue_job(&mut self, job: AdapterJob) -> bool {
        let job = route! {
            job, &self.session;
            forward {
                NativeMcpClient { epoch, action }
                NativePrompts { epoch, request }
                ReadFileSchemaCatalog { epoch, side, choice, expected_file }
                ReadNamedFileTransferTable { epoch, side, choice, expected_identity }
                ReadNativeMigrationHistory { epoch, operation }
                NativeMigrationProfiles { epoch, kind, request }
                RecoverNativeSyncHistory { epoch, run }
                ReadNativeTransfer { epoch, side, choice, allow_sql }
                ReviewNativeTransfer { epoch, request }
                RunNativeTransfer { epoch, request }
                ReviewNativeCsv { epoch, choice }
                AppendNativeCsv { epoch, review, write }
                PreviewNativeSync { epoch, request }
                CompareNativeSchema { epoch, request }
                CloseKv { connection_id, session_generation }
                OpenConnection { generation, id }
                SaveHistorySql { export_id, body, destination }
                SaveWorkflowCsv { export_id, table, destination }
                DeleteHistoryRow { request, id }
                ReleaseNativeQueryResult { execution_id }
                SaveNativeChart { owner, png, svg, destination }
                SavePublishedQueryArtifact { partial_confirmed, result_id, artifact_id, destination }
                SaveNativeQueryExport { result_id, request, destination }
                ReadQueryHistory { generation, connection_id }
                ReadGlobalQueryHistory { epoch, request }
            }
            scoped {
                RefreshQueryCompletion { serial, connection_id }
                TableTransaction { generation, table, operation }
                ReadBoundTable { generation, target, page, page_size, sort, filter, structured, value_search }
                ReadColumnStats { revision, target, column }
                ReadQueryCompletionColumns { serial, target }
                ReadBoundStructure { generation, target }
                ReadStructure { generation, table }
                InboundRefs { generation, table }
                PreviewCells { nonce, generation, batch }
                ValueSearch { generation, value, mode }
            }
            AdapterJob::RunNativeLegacyDashboardReport(request) => {
                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                {
                    if self.legacy_report_pending
                        || request.generation <= self.legacy_report_generation
                    {
                        return false;
                    }
                    let Some(packet) = legacy_dashboard_report::prepare(self, request) else {
                        return false;
                    };
                    let generation = packet.request.generation;
                    if !self.send_job(HostJob::RunNativeLegacyDashboardReport(packet)) {
                        return false;
                    }
                    self.legacy_report_generation = generation;
                    self.legacy_report_pending = true;
                    return true;
                }
                #[cfg(not(all(target_os = "linux", feature = "native-legacy-dashboard-report")))]
                {
                    let _ = request;
                    return false;
                }
            }
            AdapterJob::NativeDataSync { .. }
            | AdapterJob::ReadNativeDataSyncJobs
            | AdapterJob::NativeDatabaseTransfer { .. }
            | AdapterJob::ReviewNativeTransferSqlFile { .. }
            | AdapterJob::RunNativeTransferSqlFile { .. }
            | AdapterJob::SaveNativeSchemaConfig { .. }
            | AdapterJob::ReadNativeSchemaObjects { .. }
            | AdapterJob::CompareNativeUnifiedSchemaTable { .. }
            | AdapterJob::PrepareNativeUnifiedSchemaPlan { .. }
            | AdapterJob::DeployNativeUnifiedSchemaPlan { .. }
            | AdapterJob::PrepareNativeSchemaPlan { .. }
            | AdapterJob::DeployNativeSchemaPlan { .. } => return false,
            AdapterJob::ReadKv(request) => HostJob::ReadKv(
                retained_kv::activation(
                    &self.session,
                    &request.connection_id,
                    request.session_generation,
                ),
                request,
            ),
            AdapterJob::PreviewTableRead {
                epoch,
                table,
                bound,
                page,
                page_size,
                sort,
                filter,
                structured,
                raw_preview,
            } => {
                let (default_order, count_strategy) = self.table_read_options();
                HostJob::PreviewTableRead {
                    epoch,
                    session: QueuedSqlAdmission::capture(&self.session),
                    table,
                    bound,
                    page,
                    page_size,
                    sort,
                    filter,
                    structured,
                    raw_preview,
                    default_order,
                    count_strategy,
                }
            }
            AdapterJob::ReadTable {
                generation,
                table,
                page,
                page_size,
                sort,
                filter,
                structured,
            } => {
                let (default_order, count_strategy) = self.table_read_options();
                HostJob::ReadTable {
                    generation,
                    session: QueuedSqlAdmission::capture(&self.session),
                    table,
                    page,
                    page_size,
                    default_order,
                    count_strategy,
                    sort,
                    filter,
                    structured,
                }
            }
            AdapterJob::RefreshNativeDashboardQuery(request) => {
                HostJob::RefreshNativeDashboardQuery(request)
            }
            AdapterJob::RefreshNativeDashboardSql { generation, id } => {
                let Ok(board) = self.dashboard_store.legacy_chart_board(id) else {
                    return false;
                };
                let scope = crate::dashboards::host_scope();
                let Ok(board) =
                    dashboard_rules::get_dashboard(&scope, self.dashboard_store.as_ref(), &board)
                else {
                    return false;
                };
                let Some(widget) = board
                    .widgets
                    .iter()
                    .find(|widget| crate::dashboards::widget_ui_id(&widget.id) == id)
                else {
                    return false;
                };
                if !futures_executor::block_on(self.workflows.get(&scope, &widget.workflow_id))
                    .as_ref()
                    .is_some_and(crate::dashboards::stock_sql_add::is_generated_sql_definition)
                {
                    return false;
                }
                HostJob::RefreshNativeDashboardSql { generation, id }
            }
            AdapterJob::WidgetBars { generation, id } => {
                if self.supports_native_legacy_dashboard_report() {
                    return false;
                }
                HostJob::WidgetBars {
                    generation,
                    id,
                    session: QueuedSqlAdmission::capture(&self.session),
                }
            }
            AdapterJob::CommitCells { generation, batch } => HostJob::CommitCells {
                generation,
                session: QueuedSqlAdmission::capture(&self.session),
                batch,
                review: None,
            },
            AdapterJob::CommitReviewedCells {
                generation,
                batch,
                review,
            } => HostJob::CommitCells {
                generation,
                session: QueuedSqlAdmission::capture(&self.session),
                batch,
                review: Some(review),
            },
            AdapterJob::CommitNativeQueryEdits(request) => HostJob::CommitNativeQueryEdits(request),
            #[cfg(unix)]
            AdapterJob::ProbeNativeTunnel {
                epoch,
                ticket,
                host,
                port,
            } => {
                let Some(selection) = self.tunnels.select_probe(&ticket) else {
                    return false;
                };
                HostJob::ProbeNativeTunnel {
                    epoch,
                    selection,
                    host,
                    port,
                }
            }
            #[cfg(not(unix))]
            AdapterJob::ProbeNativeTunnel { .. } => return false,
            AdapterJob::SearchToolbarQueryHistory {
                generation,
                request,
            } => {
                let valid = crate::history::toolbar_search::valid_search_input(
                    &request.connection_id,
                    &request.search,
                );
                let request = valid.then_some(request);
                let owner = request
                    .as_ref()
                    .and_then(|request| match QueuedSqlAdmission::capture(&self.session) {
                        QueuedSqlAdmission::ExactSql(Some(owner))
                            if owner.connection == request.connection_id =>
                        {
                            Some(owner)
                        }
                        _ => None,
                    });
                HostJob::SearchToolbarQueryHistory {
                    generation,
                    request,
                    owner,
                }
            }
            AdapterJob::ReadToolbarFavorites { generation, owner } => {
                #[cfg(target_os = "linux")]
                let owner = (favorites_owner(&self.session).as_ref() == Some(&owner))
                    .then_some(owner);
                #[cfg(not(target_os = "linux"))]
                let owner = {
                    let _ = owner;
                    None
                };
                HostJob::ReadToolbarFavorites {
                    generation,
                    owner,
                    store: Arc::clone(&self.favorites),
                }
            }
            AdapterJob::ReviewToolbarHistoryClear { owner, scope } => {
                HostJob::ToolbarHistoryClear {
                    owner,
                    action: toolbar_clear::Action::Review(scope),
                }
            }
            AdapterJob::ConfirmToolbarHistoryClear { owner, ticket } => {
                HostJob::ToolbarHistoryClear {
                    owner,
                    action: toolbar_clear::Action::Confirm(ticket),
                }
            }
            AdapterJob::CancelToolbarHistoryClear { owner, ticket } => {
                HostJob::ToolbarHistoryClear {
                    owner,
                    action: toolbar_clear::Action::Cancel(ticket),
                }
            }
            AdapterJob::RunQuery { generation, sql } => {
                let session = QueuedSqlAdmission::capture(&self.session);
                return self.enqueue_query(generation, sql, None, false, None, session);
            }
            AdapterJob::RunWorkflow {
                generation,
                name,
                variables,
            } => HostJob::RunWorkflow {
                generation,
                target: WorkflowRunTarget::LegacyName(name),
                session: QueuedSqlAdmission::Legacy,
                scope: None,
                variables,
            },
            AdapterJob::RunNativeWorkflowById {
                generation,
                workflow_id,
                scope,
                variables,
            } => {
                if scope.as_ref().is_some_and(|scope| {
                    datazen_ui_api::ports::AiPort::check_native_ai_workflow_history(
                        self,
                        &scope.target.connection_id,
                    ).is_err()
                }) {
                    return false;
                }
                let session = if let Some(scope) = scope.as_ref() {
                    match self.session.lock() {
                        Ok(current) if super::workflow_host::owns_compact_workflow(&current, scope) => {
                            QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&current))
                        }
                        _ => QueuedSqlAdmission::Unavailable,
                    }
                } else {
                    QueuedSqlAdmission::capture(&self.session)
                };
                HostJob::RunWorkflow {
                    generation,
                    target: WorkflowRunTarget::SavedId(workflow_id),
                    session,
                    scope,
                    variables,
                }
            }
        };
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        {
            // No additional SQL or synchronization on the stock worker: just
            // retire a concurrent opt-in offer before any replacement read.
            if let HostJob::ReadTable { generation, .. }
            | HostJob::ReadBoundTable { generation, .. } = &job
            {
                self.time_display.retire_through(*generation);
            }
        }
        self.send_job(job)
    }
}

#[cfg(test)]
mod tests;
