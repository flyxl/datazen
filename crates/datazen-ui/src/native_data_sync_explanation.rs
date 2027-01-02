use datazen_ui_api::native_data_sync_explain::{Error, Summary};
use rune::Tx;

use crate::state_def::AppState;

#[derive(Default)]
pub(crate) struct Explanation {
    epoch: u64,
    pub opener: Option<&'static str>,
    pub result: Option<Result<String, Error>>,
}

impl Explanation {
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(crate) fn pending(&self) -> bool {
        self.opener.is_some() && self.result.is_none()
    }
}

impl AppState {
    pub(crate) fn sync_explanation_comparison(
        &self,
    ) -> Option<&datazen_ui_api::native_data_sync::Comparison> {
        let form = &self.tools.native_transfer.formal_sync;
        if self.tools.native_transfer.step == crate::native_transfer_state::MigrationStep::Result {
            return form.result.as_ref()?.remaining.as_ref();
        }
        form.comparison.as_ref()
    }

    pub(crate) fn begin_data_sync_explanation(&mut self, opener: &'static str) {
        let Some(comparison) = self.sync_explanation_comparison() else {
            return;
        };
        let mut summary = Summary {
            language: self.builtin_language(),
            ..Summary::default()
        };
        for table in &comparison.tables {
            summary.inserts = summary.inserts.saturating_add(table.inserts as u64);
            summary.updates = summary.updates.saturating_add(table.updates as u64);
            summary.deletes = summary.deletes.saturating_add(table.deletes as u64);
            if table.inserts == 0 && table.updates == 0 && table.deletes == 0 {
                summary.unchanged_tables += 1;
            }
        }
        let state = &mut self.tools.native_transfer.sync_explanation;
        if state.opener.is_some() {
            return;
        }
        state.epoch = state.epoch.wrapping_add(1);
        state.opener = Some(opener);
        state.result = if self
            .desktop
            .begin_native_data_sync_explain(state.epoch, summary)
        {
            None
        } else {
            Some(Err(Error::Failed))
        };
    }

    pub(crate) fn finish_data_sync_explanation(
        &mut self,
        epoch: u64,
        result: Result<String, Error>,
    ) {
        let state = &mut self.tools.native_transfer.sync_explanation;
        if state.epoch == epoch && state.pending() {
            state.result = Some(result);
        }
    }

    pub(crate) fn close_data_sync_explanation(&mut self, tx: &mut Tx) {
        let state = &mut self.tools.native_transfer.sync_explanation;
        if let Some(opener) = state.opener.take() {
            self.desktop.cancel_native_data_sync_explain();
            state.result = None;
            tx.focus(opener, true);
        }
    }
}
