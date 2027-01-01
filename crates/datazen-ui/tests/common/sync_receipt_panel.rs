use datazen_ui::views::DataSyncJobStatusPanelVm;
use datazen_ui_api::native_data_sync::ApplyJobReceipt;

/// The mounted test host owns its fixtures just as the real wizard owns its
/// receipts. The production panel borrows this state without making a copy.
#[derive(Clone, Default)]
pub struct PanelFixture {
    pub pending_verification_count: usize,
    pub hydration_error: Option<String>,
    pub not_executed_count: usize,
    pub active_job: Option<ApplyJobReceipt>,
    pub durable_jobs: Vec<ApplyJobReceipt>,
    pub verifying_recovery_job: Option<String>,
    pub cancelling_durable_job: Option<String>,
}

impl PanelFixture {
    pub fn view(&self) -> DataSyncJobStatusPanelVm<'_> {
        DataSyncJobStatusPanelVm {
            pending_verification_count: self.pending_verification_count,
            hydration_error: self.hydration_error.as_deref(),
            not_executed_count: self.not_executed_count,
            active_job: self.active_job.as_ref(),
            durable_jobs: &self.durable_jobs,
            verifying_recovery_job: self.verifying_recovery_job.as_deref(),
            cancelling_durable_job: self.cancelling_durable_job.as_deref(),
        }
    }
}
