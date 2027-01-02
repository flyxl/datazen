use crate::state_def::AppState;

impl AppState {
    pub fn sync_ai_write_proposals(&mut self) -> bool {
        self.ai.ai_write_proposal
            .tick(crate::app_approvals::now_ms() as u64)
    }
}
