//! Start the live job runtime or deliver the existing per-job failure replies.

#[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
use super::legacy_dashboard_report;
use super::HostAnswer::Deliver;
use super::{
    bound_structure, live_prompts, live_transfer, migration_profiles, navigator_objects, sql_jobs,
    HostAnswer, HostJob,
};
#[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
use super::{retained_time_display, TimeDisplayReadRefusal};
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
use super::{workflow_widget_ui, NativeWorkflowWidgetJob};
use datazen_ui_api::native_kv::KvProbeError;
use datazen_ui_api::native_query_tool_metadata::{
    ReadError as QueryToolReadError, ReadReply as QueryToolReadReply,
};
use datazen_ui_api::{AdapterDelivery, ConnectionProbeError};
use std::sync::mpsc::Sender;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc::UnboundedReceiver;

/// The worker holds one runtime for its entire life. Failure doesn't strand
/// request owners: drain through the ordinary reply and cleanup channels.
pub(super) fn open(
    job_rx: &mut UnboundedReceiver<HostJob>,
    answer_tx: &Sender<HostAnswer>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    worker_time_display: &retained_time_display::Port,
) -> Option<Runtime> {
    match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => Some(runtime),
        Err(error) => {
            reject_pending(
                job_rx,
                answer_tx,
                &error,
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                worker_time_display,
            );
            None
        }
    }
}

fn reject_pending(
    job_rx: &mut UnboundedReceiver<HostJob>,
    answer_tx: &Sender<HostAnswer>,
    error: &std::io::Error,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    worker_time_display: &retained_time_display::Port,
) {
    while let Some(job) = job_rx.blocking_recv() {
        let answer = match job {
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            HostJob::RunNativeWorkflowWidget { operation, .. } => {
                match operation {
                    NativeWorkflowWidgetJob::Interactive { reply, .. } => {
                        let _ = reply.send(workflow_widget_ui::Outcome::Unavailable);
                    }
                    NativeWorkflowWidgetJob::Check(reply) => { let _ = reply.send(false); }
                    NativeWorkflowWidgetJob::Run(reply) => { let _ = reply.send(None); }
                }
                continue;
            }
            #[cfg(unix)]
            HostJob::QueryRetention(_, _, reply) => {
                let _ = reply.send(Err(datazen_ui_api::native_query_retention::Error::Unavailable));
                continue;
            }
            #[cfg(target_os = "linux")]
            HostJob::CombinedRetention(_, _, reply) => {
                let _ = reply.send(Err(datazen_ui_api::native_combined_retention::Error::Unavailable));
                continue;
            }
            HostJob::SavedDelete(_, reply) => {
                let _ = reply.send(datazen_ui_api::native_saved_delete::Outcome::Unavailable);
                continue;
            }
            HostJob::CancelSavedDelete(_) => continue,
            #[cfg(unix)]
            HostJob::SavedObjectFilter(_, reply) => {
                let _ = reply.send(datazen_ui_api::native_saved_object_filter::Outcome::Unavailable);
                continue;
            }
            #[cfg(unix)]
            HostJob::LegacySnippets(_, reply) => {
                let _ = reply.send(Err(datazen_ui_api::native_legacy_snippets::Error::Unavailable));
                continue;
            }
            HostJob::GridExport { work, .. } => {
                work.unavailable();
                continue;
            }
            HostJob::NavigatorBatchExport(work) => {
                work.unavailable();
                continue;
            }
            HostJob::NavigatorObjects(_, reply) => {
                let _ = reply.send(Err(navigator_objects::UNAVAILABLE.into()));
                continue;
            }
            HostJob::SqlCommand(command) => {
                command(sql_jobs::Worker::Unavailable);
                continue;
            }
            HostJob::DetachedSync(job) => {
                job.unavailable();
                continue;
            }
            HostJob::NativeMcpClient { epoch, action } => Deliver(AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result: Err("The MCP client worker could not start.".into()),
            }),
            HostJob::NativePrompts { epoch, .. } => Deliver(AdapterDelivery::NativePrompts {
                epoch, result: Err(live_prompts::UNAVAILABLE.into()),
            }),
            HostJob::ReadFileSchemaCatalog { epoch, side, .. } => Deliver(AdapterDelivery::FileSchemaCatalogRead {
                epoch, side, result: Err(live_transfer::schema_catalog_reselect()),
            }),
            HostJob::ReadNamedFileTransferTable { epoch, side, .. }
            | HostJob::ReadNativeTransfer { epoch, side, .. } => Deliver(AdapterDelivery::NativeTransferRead {
                epoch, side, result: Err("The transfer worker could not start.".into()),
            }),
            HostJob::ReviewNativeTransfer { epoch, .. } => Deliver(AdapterDelivery::NativeTransferReviewed { epoch, result: Err("The transfer worker could not start.".into()) }),
            HostJob::ReadNativeMigrationHistory { epoch, operation } => Deliver(AdapterDelivery::NativeMigrationHistoryRead {
                epoch, operation, result: Err("Could not read migration run history.".into()),
            }),
            HostJob::NativeMigrationProfiles { epoch, kind, .. } => Deliver(AdapterDelivery::NativeMigrationProfiles {
                epoch, kind, result: Err(migration_profiles::Error::Unavailable),
            }),
            HostJob::RecoverNativeSyncHistory { epoch, .. } => Deliver(AdapterDelivery::NativeSyncHistoryRecovered {
                epoch, result: Err(datazen_ui_api::native_transfer::NativeSyncHistoryError::Unavailable),
            }),
            HostJob::RunNativeTransfer { epoch, .. } => Deliver(AdapterDelivery::NativeTransferFinished {
                epoch, result: Err("The transfer worker could not start.".into()),
            }),
            HostJob::ReviewNativeCsv { epoch, .. } => Deliver(AdapterDelivery::NativeCsvReviewed {
                epoch, result: Err("The CSV preview worker could not start.".into()),
            }),
            HostJob::AppendNativeCsv { epoch, .. } => Deliver(AdapterDelivery::NativeCsvAppended {
                epoch, result: Err("The CSV import worker could not start.".into()),
            }),
            HostJob::PreviewNativeSync { epoch, .. } => Deliver(AdapterDelivery::NativeSyncPreviewed {
                epoch, result: Err("The data sync preview worker could not start.".into()),
            }),
            HostJob::CompareNativeSchema { epoch, .. } => Deliver(AdapterDelivery::NativeSchemaCompared {
                epoch, result: Err("The schema comparison worker could not start.".into()),
            }),
            HostJob::ReadQueryTool { request, reply } => {
                let _ = reply.send(QueryToolReadReply {
                    request,
                    result: Err(QueryToolReadError::Unavailable),
                });
                continue;
            }
            HostJob::CloseSql { reply, .. } => {
                let _ = reply.send(datazen_ui_api::native_sql_close::Outcome::Unavailable);
                continue;
            }
            HostJob::CloseKv { .. } | HostJob::RetireEditedConnection { .. } => continue,
            HostJob::ProbeConnection { request_id, .. } => Deliver(AdapterDelivery::ConnectionProbed {
                request_id, result: Err(ConnectionProbeError::Unavailable),
            }),
            HostJob::ProbeKv { epoch, .. } => Deliver(AdapterDelivery::KvProbed {
                epoch, result: Err(KvProbeError::Unavailable),
            }),
            HostJob::NativeKvAllSearch { request, reply, .. } => {
                let _ = reply.send(datazen_ui_api::NativeKvAllSearchDelivery {
                    request, result: Err(datazen_ui_api::NativeKvStringSearchError::Unavailable),
                });
                continue;
            }
            HostJob::NativeKvStringSearch { request, reply, .. } => {
                let _ = reply.send(datazen_ui_api::NativeKvStringSearchDelivery {
                    request, result: Err(datazen_ui_api::NativeKvStringSearchError::Unavailable),
                });
                continue;
            }
            HostJob::ReadKv(_, request) => Deliver(AdapterDelivery::KvRead {
                request,
                result: Err("the job runtime did not start".into()),
            }),
            HostJob::OpenConnection { generation, id } => Deliver(AdapterDelivery::ConnectionOpened {
                generation,
                id,
                catalog: Err(format!("the job runtime did not start: {error}")),
            }),
            HostJob::RefreshQueryCompletion { serial, connection_id, .. } => Deliver(AdapterDelivery::QueryCompletionRefreshed {
                serial,
                connection_id,
                result: Err(format!("the job runtime did not start: {error}")),
            }),
            HostJob::PreviewTableRead { epoch, .. } => Deliver(AdapterDelivery::TableReadPreview {
                epoch, result: Err(format!("the job runtime did not start: {error}")),
            }),
            HostJob::ReadTable { generation, .. } => Deliver(AdapterDelivery::NativeTablePage {
                generation,
                page: Err(format!("the job runtime did not start: {error}")),
            }),
            HostJob::TableTransaction { generation, .. } => Deliver(AdapterDelivery::NativeTableTransaction {
                generation,
                snapshot: datazen_ui_api::native_table_transaction::Snapshot {
                    state: datazen_ui_api::native_table_transaction::State::Unknown,
                    lost: false,
                    error: Some("The table transaction worker did not start.".into()),
                },
            }),
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            HostJob::ReadRetainedTableTimeDisplay(request) => HostAnswer::RetainedTableTimeDisplay {
                request, result: Err(TimeDisplayReadRefusal::ReadFailed),
            },
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            HostJob::AcceptRetainedTableTimeDisplay(ack) => {
                worker_time_display.finish(&ack);
                Deliver(AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed: false })
            }
            HostJob::ReadBoundTable { generation, target, .. } => Deliver(AdapterDelivery::BoundTable {
                generation, target, result: Err("The table worker could not start.".into()),
            }),
            HostJob::ReadColumnStats { revision, .. } => Deliver(AdapterDelivery::ColumnStats {
                revision, result: Err(bound_structure::STALE.into()),
            }),
            HostJob::ReadQueryCompletionColumns { serial, target, .. } => Deliver(AdapterDelivery::QueryCompletionColumns {
                serial, target, result: Err("The metadata worker could not start.".into()),
            }),
            HostJob::ReadBoundStructure { generation, target, .. } => Deliver(AdapterDelivery::BoundStructure {
                generation, target, result: Err("The structure worker could not start.".into()),
            }),
            HostJob::ReadErCatalog { request, reply, .. } => {
                use datazen_ui_api::native_er_catalog::{Error, Reply};
                let _ = reply.send(Reply { request, result: Err(Error::Unavailable) });
                continue;
            }
            HostJob::DescribeCreateTable { reply, .. } => {
                let _ = reply.send(Err("The structure worker could not start.".into()));
                continue;
            }
            HostJob::SubmitCreateTable { reply, .. } => {
                let _ = reply.send(Err("The structure worker could not start.".into()));
                continue;
            }
            HostJob::PreviewCreateTable { reply, .. } => {
                let _ = reply.send(Err("The structure worker could not start.".into()));
                continue;
            }
            HostJob::ReviewIndex { reply, .. } => {
                let _ = reply.send(Err("The structure worker could not start.".into()));
                continue;
            }
            HostJob::ChangeStructure { reply, .. } => {
                let _ = reply.send(Err("The structure worker could not start.".into()));
                continue;
            }
            HostJob::ReadStructure { generation, table, .. } => HostAnswer::Structure {
                generation,
                table,
                fk_actions: None,
                structure: Err(format!(
                    "the job runtime did not start: {error}"
                )),
            },
            HostJob::RefreshNativeDashboardQuery(request) =>
                Deliver(AdapterDelivery::NativeDashboardQueryRefreshed {
                    request,
                    result: Err(datazen_ui_api::NativeDashboardCaptureError::Unavailable),
                }),
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            HostJob::RunNativeLegacyDashboardReport(job) => HostAnswer::NativeLegacyDashboardReportRan(
                legacy_dashboard_report::Answer {job,result:Err(datazen_ui_api::native_legacy_dashboard_report::RunError::Unavailable)}),
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report", feature = "native-workflow-widget-run"))]
            HostJob::RunNativeIntegerTable(packet) => HostAnswer::NativeIntegerTableRan(
                legacy_dashboard_report::stock::Answer::unavailable(packet)),
            HostJob::WidgetBars { generation, id, .. } |
            HostJob::RefreshNativeDashboardSql { generation, id } => HostAnswer::WidgetBars {
                generation,
                id,
                bars: Err(format!("the job runtime did not start: {error}")),
                alert_fired: false,
            },
            HostJob::InboundRefs { generation, .. } => Deliver(AdapterDelivery::InboundRefsRead {
                generation,
                table: String::new(),
                refs: Err(format!("the job runtime did not start: {error}")),
            }),
            HostJob::CommitCells { generation, .. } => Deliver(AdapterDelivery::CommitCount {
                generation,
                count: Err(format!("the job runtime did not start: {error}")),
            }),
            HostJob::PreviewCells { nonce, .. } => Deliver(AdapterDelivery::CellPreviewRead {
                nonce,
                result: Err("The preview worker did not start.".into()),
            }),
            HostJob::DeleteHistoryRow { request, .. } => Deliver(AdapterDelivery::HistoryRowDeleted { request, result: Err("History worker unavailable".into()) }),
            HostJob::SaveHistorySql { export_id, .. } => Deliver(AdapterDelivery::HistorySqlSaved {
                export_id, result: Err("History export worker unavailable".into()),
            }),
            HostJob::SaveWorkflowCsv { export_id, .. } =>
                Deliver(AdapterDelivery::WorkflowCsvSaved {
                    export_id,
                    result: Err("The result export worker did not start.".into()),
                }),
            HostJob::ReleaseNativeQueryResult { .. } => continue,
            HostJob::CommitNativeQueryEdits(request) => Deliver(AdapterDelivery::NativeQueryEditsCommitted {
                result_id: request.result_id, outcome: datazen_ui_api::NativeQueryEditsOutcome {
                    error: Some("The query write worker did not start.".into()),
                    ..Default::default()
                },
            }),
            #[cfg(unix)]
            HostJob::ProbeNativeTunnel { epoch, .. } => Deliver(AdapterDelivery::NativeTunnelProbeFinished {
                epoch, result: Err(datazen_ui_api::NativeTunnelProbeError::Unavailable),
            }),
            HostJob::SaveNativeChart { owner, .. } =>
                Deliver(AdapterDelivery::NativeChartSaved {
                    owner,
                    result: Err("The chart export worker did not start.".into()),
                }),
            HostJob::SavePublishedQueryArtifact { result_id, .. } =>
                Deliver(AdapterDelivery::PublishedQueryArtifactSaved {
                    result_id,
                    result: Err("The result export worker did not start.".into()),
                }),
            HostJob::SaveNativeQueryExport { result_id, .. } =>
                Deliver(AdapterDelivery::NativeQueryExportSaved {
                    result_id,
                    result: Err("The result export worker did not start.".into()),
                }),
            HostJob::ReadQueryHistory { generation, .. } =>
                Deliver(AdapterDelivery::QueryHistoryRead {
                    generation,
                    result: Err("The query history worker did not start.".into()),
                }),
            HostJob::SearchToolbarQueryHistory { generation, .. } =>
                Deliver(AdapterDelivery::ToolbarQueryHistorySearched {
                    generation,
                    result: Err(datazen_ui_api::ToolbarQueryHistorySearchError::Unavailable),
                }),
            HostJob::ReadToolbarFavorites { generation, .. } =>
                Deliver(AdapterDelivery::ToolbarFavoritesRead {
                    generation,
                    result: Err(datazen_ui_api::ToolbarFavoritesError::Unavailable),
                }),
            HostJob::ToolbarHistoryClear { owner, .. } =>
                Deliver(AdapterDelivery::ToolbarHistoryClear {
                    epoch: owner.epoch,
                    result: Err(datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearError::Unavailable),
                }),
            HostJob::ReadGlobalQueryHistory { epoch, .. } =>
                Deliver(AdapterDelivery::GlobalQueryHistoryRead {
                    epoch,
                    result: Err("The query history worker did not start.".into()),
                }),
            HostJob::ExplainQuery { generation, .. } => HostAnswer::QueryExplained {
                generation,
                result: Err("The query plan could not be prepared.".into()),
            },
            HostJob::EndEditorTransaction { confirmation, .. } => {
                if let Some(request) = confirmation { let _ = request.reply.send(false); }
                continue;
            }
            HostJob::RollbackEditorTransaction { reply, .. } => {
                let _ = reply.send(false);
                continue;
            }
            HostJob::RunQuery { generation, script: true, .. } => HostAnswer::QueryScriptPages {
                generation,
                pages: Err("the query worker did not start".into()),
            },
            HostJob::RunQuery { generation, script: false, .. } => HostAnswer::QueryPage {
                generation,
                page: Err(format!("the job runtime did not start: {error}")),
                execution_stats: None,
                artifact: None,
                published: None,
                native_block_reason: None,
            },
            HostJob::ValueSearch { generation, .. } => {
                Deliver(AdapterDelivery::ValueSearched {
                    generation,
                    hits: Err(format!(
                        "the job runtime did not start: {error}"
                    )),
                })
            }
            HostJob::RunWorkflow { generation, target, .. } => Deliver(target.into_delivery(
                generation,
                Err(format!("the job runtime did not start: {error}")),
            )),
        };
        if answer_tx.send(answer).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests;
