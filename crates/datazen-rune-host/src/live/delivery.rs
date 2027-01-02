//! Publish worker replies through the desktop adapter; retain existing scope and sidecars.
use super::*;

impl DesktopAdapter for LiveAdapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        self.enqueue_job(job)
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        self.structure_fk_sidecars.clear();
        let answers = self.answers.lock().expect("the answer channel");
        let mut deliveries = Vec::new();
        while let Ok(answer) = answers.try_recv() {
            match answer {
                Deliver(delivery) => deliveries.push(delivery),
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                HostAnswer::RetainedTableTimeDisplay { request, result } => {
                    let generation = request.owner.read_generation;
                    let (page, proof) = self.time_display.offer(&self.session, &request, result);
                    deliveries.push(AdapterDelivery::NativeTableTimeDisplay {
                        generation,
                        page,
                        proof,
                    });
                }
                HostAnswer::Structure {
                    generation,
                    table,
                    structure,
                    fk_actions,
                } => {
                    // A duplicate consumes the slot instead of guessing
                    // which of two answers it belongs to.
                    self.structure_fk_sidecars
                        .entry((generation, table.clone()))
                        .and_modify(|sidecar| *sidecar = None)
                        .or_insert(fk_actions);
                    deliveries.push(AdapterDelivery::StructureRead {
                        generation,
                        table,
                        structure,
                    });
                }
                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                HostAnswer::NativeLegacyDashboardReportRan(answer) => {
                    if self.legacy_report_pending
                        && answer.job.request.generation == self.legacy_report_generation
                    {
                        self.legacy_report_pending = false;
                        let (request, result) = answer.finish(self);
                        deliveries.push(AdapterDelivery::NativeLegacyDashboardReportRan {
                            request,
                            result,
                        });
                    }
                }
                #[cfg(all(
                    target_os = "linux",
                    feature = "native-legacy-dashboard-report",
                    feature = "native-workflow-widget-run"
                ))]
                HostAnswer::NativeIntegerTableRan(answer) => {
                    if self.integer_table_reply.0 {
                        self.integer_table_reply.1 = Some(answer);
                    }
                }
                HostAnswer::WidgetBars {
                    generation,
                    id,
                    bars,
                    alert_fired,
                } => {
                    self.query_dashboard
                        .accept_bar_alert(id, generation, alert_fired);
                    deliveries.push(AdapterDelivery::WidgetBarsRead {
                        generation,
                        id,
                        bars,
                    });
                }
                HostAnswer::QueryExplained { generation, result } => {
                    self.query_stops.remove(&generation);
                    deliveries.push(AdapterDelivery::QueryExplained { generation, result });
                }
                HostAnswer::QueryScriptPages { generation, pages } => {
                    self.query_stops.remove(&generation);
                    deliveries.push(AdapterDelivery::QueryScriptPages { generation, pages });
                }
                HostAnswer::QueryPage {
                    generation,
                    page,
                    execution_stats,
                    artifact,
                    published,
                    native_block_reason,
                } => {
                    let stop = self.query_stops.remove(&generation);
                    let native_block_reason = native_block_reason.filter(|reason| {
                        use std::sync::atomic::Ordering;
                        stop.as_ref()
                            .is_some_and(|stop| !stop.load(Ordering::Acquire))
                            && self
                                .session
                                .lock()
                                .is_ok_and(|live| query_block_owner_matches(&live, reason))
                    });
                    deliveries.push(AdapterDelivery::QueryPage {
                        generation,
                        page,
                        execution_stats,
                        artifact,
                        published,
                        native_block_reason,
                    });
                }
            }
        }
        deliveries
    }

    fn host_job_progress(&self, job: u64) -> Option<ProgressSnapshot> {
        self.host_jobs.progress(job)
    }

    fn stop_host_job(&self, job: u64) -> Result<(), String> {
        self.host_jobs.stop(job)
    }
}
