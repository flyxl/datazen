use crate::state_def::AppState;

impl AppState {
    /// Refresh the write proposal countdown and queue an expired proposal's denial.
    pub fn sync_ai_write_proposals(&mut self) -> bool {
        self.ai_write_proposal
            .tick(crate::app_approvals::now_ms() as u64)
    }
}
