//! Embedded insert-only transfer mapping, review and execution lifecycle.
use super::{MigrationStep, NativeTool, NativeTransferState};
use crate::state_def::AppState;
use datazen_ui_api::{
    native_transfer::{NativeTransferRequest, NativeTransferReview},
    AdapterJob,
};

impl NativeTransferState {
    pub fn run_completed(&mut self, epoch: u32, result: Result<u64, String>) {
        if epoch != self.epoch || !self.running {
            return;
        }
        self.running = false;
        match result {
            Ok(rows) => self.inserted = Some(rows),
            Err(error) => self.error = Some(error),
        }
    }

    pub fn review_completed(&mut self, epoch: u32, result: Result<NativeTransferReview, String>) {
        if epoch != self.epoch {
            return;
        }
        let Some(mut request) = self.reviewing.take() else {
            return;
        };
        match result {
            Ok(review) => {
                request.reviewed_schema = Some(review.fingerprint.clone());
                self.reviewed_transfer = Some(review);
                self.confirming = Some(request);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn add_pair(&mut self) {
        if self.busy() {
            return;
        }
        let (Some(left), Some(right)) =
            (self.source.selected_column(), self.target.selected_column())
        else {
            self.error = Some("Select a column on each side.".into());
            return;
        };
        if self.pairs.iter().any(|(l, r)| l == left || r == right) {
            self.error = Some("Each column can be mapped once.".into());
            return;
        }
        self.pairs.push((left.to_owned(), right.to_owned()));
        self.error = None;
    }

    pub fn remove_pair(&mut self, index: usize) {
        if !self.busy() && index < self.pairs.len() {
            self.pairs.remove(index);
            self.error = None;
        }
    }

    fn review(&mut self) {
        if self.busy() {
            return;
        }
        self.worker_error_epoch = None;
        self.error = None;
        self.inserted = None;
        self.reviewed_transfer = None;
        let (Some(source), Some(target)) = (self.source.endpoint(), self.target.endpoint()) else {
            self.error = Some("Select an existing source and target table.".into());
            return;
        };
        if source.identity == target.identity {
            self.error = Some("Select two different SQLite files.".into());
        } else if self
            .target
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.read_only)
        {
            self.error = Some("The target is read-only.".into());
        } else if self.pairs.is_empty() {
            self.error = Some("Add at least one column mapping.".into());
        } else {
            let source_selection = match self.source_selection(&source.table) {
                Ok(selection) => selection,
                Err(message) => {
                    self.error = Some(message.into());
                    return;
                }
            };
            let request = NativeTransferRequest {
                source,
                target,
                columns: self.pairs.clone(),
                options: datazen_ui_api::native_transfer::NativeDatabaseTransferOptions {
                    batch_size: self.profiles.transfer_options.batch_size,
                    stop_on_error: self.profiles.transfer_options.stop_on_error,
                },
                source_selection,
                reviewed_schema: None,
            };
            if request.source.sql_scope.is_some()
                || request.target.sql_scope.is_some()
                || matches!(self.step, MigrationStep::Mapping | MigrationStep::Preview)
            {
                self.reviewing = Some(request);
            } else {
                self.confirming = Some(request);
            }
        }
    }
}

impl AppState {
    pub(crate) fn native_transfer_error_scope(&self) -> bool {
        self.active == crate::types::Section::Tools
            && !self.native_tools_backup_open
            && self.native_transfer.tool == NativeTool::Transfer
            && self.desktop.supports_native_transfer()
    }

    pub(crate) fn retire_native_transfer_worker_error(&mut self) {
        self.native_transfer.worker_error_epoch = None;
    }

    pub(crate) fn finish_native_transfer_worker(
        &mut self,
        epoch: u32,
        result: Result<u64, String>,
    ) {
        let show_dialog = self.native_transfer_error_scope() && result.is_err();
        let transfer = &mut self.native_transfer;
        if transfer.running && transfer.epoch == epoch {
            transfer.worker_error_epoch = show_dialog.then_some(epoch);
        }
        transfer.run_completed(epoch, result);
    }

    pub(crate) fn review_native_transfer(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy() || state.source.loading || state.target.loading {
            return;
        }
        state.review();
        if let Some(request) = state.confirming.as_ref() {
            if !self.desktop.retain_native_transfer_confirmation(request) {
                state.confirming = None;
                state.error =
                    Some("The selected transfer scope changed. Review the transfer again.".into());
            }
            return;
        }
        let Some(request) = state.reviewing.clone() else {
            return;
        };
        state.epoch = state.epoch.wrapping_add(1);
        if !self.desktop.begin_job(AdapterJob::ReviewNativeTransfer {
            epoch: state.epoch,
            request,
        }) {
            state.review_completed(state.epoch, Err("Cannot start the transfer review.".into()));
        }
    }

    pub(crate) fn cancel_transfer_confirmation(&mut self) {
        self.native_transfer.confirming = None;
        self.native_transfer.database_transfer.discard_review();
        self.native_transfer.reviewed_transfer = None;
        self.desktop.discard_native_transfer_confirmation();
    }

    pub(crate) fn start_transfer(&mut self) {
        let state = &mut self.native_transfer;
        let Some(request) = state.confirming.take() else {
            return;
        };
        if state.step == MigrationStep::Preview {
            state.step = MigrationStep::Result;
        }
        state.worker_error_epoch = None;
        state.epoch = state.epoch.wrapping_add(1);
        state.running = true;
        if !self.desktop.begin_job(AdapterJob::RunNativeTransfer {
            epoch: state.epoch,
            request,
        }) {
            let epoch = state.epoch;
            self.finish_native_transfer_worker(
                epoch,
                Err("Cannot start the transfer worker.".into()),
            );
        }
    }
}
