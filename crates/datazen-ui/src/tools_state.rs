//! AppState method implementations.

use crate::state_def::AppState;
use crate::types::Section;
use rune::{FileDialogOptions, FileDialogResult, Tx};

impl AppState {
    pub(crate) fn supports_tools_backup(&self) -> bool {
        // The native Tools surface is only reachable with transfer capability.
        self.desktop.supports_native_transfer() && self.desktop.supports_native_backup()
    }

    pub(crate) fn open_native_backup_tool(&mut self) {
        if self.supports_tools_backup() {
            if self.active != Section::Tools {
                // Preserve the same unsaved-edit guard as receipt of a
                // normal Tools menu action.
                self.select(Section::Tools);
            }
            if self.active == Section::Tools {
                // Opening Backup never calls set_native_tool: that would
                // replace transfer/diff mode and could discard its draft.
                self.retire_native_migration_history();
                self.retire_native_transfer_worker_error();
                self.native_tools_backup_open = true;
            }
        }
    }

    pub(crate) fn show_native_transfer_tool(
        &mut self,
        tool: crate::native_transfer_state::NativeTool,
    ) {
        self.native_tools_backup_open = false;
        self.set_native_tool(tool);
        if self.native_transfer.tool == tool {
            crate::views::native_transfer::limitations::open(self);
        }
    }

    /// The import wizard's step 1: a source is required to move on.
    pub fn import_next(&mut self) {
        if self.import_source.text.trim().is_empty() {
            self.import_error = Some("a source is required".into());
            return;
        }
        self.import_error = None;
        if self.desktop.supports_native_transfer() {
            self.sync_desktop_connections();
        }
        self.import_step = 1;
    }

    /// Step 2: a target table is required to finish.
    pub fn import_finish(&mut self) {
        if self.import_target.text.trim().is_empty() {
            self.import_error = Some("a target table is required".into());
            return;
        }
        self.import_error = None;
        if self.desktop.supports_native_transfer() {
            self.start_csv_review();
        } else {
            self.import_step = 2;
        }
    }
    pub fn import_back(&mut self) {
        self.import_step = 0;
        self.import_error = None;
    }

    pub(crate) fn current_backup_source(&self) -> Option<datazen_ui_api::NativeBackupSource> {
        if self.connect_loading.is_some()
            || self.active != Section::Tools
            || !self.native_tools_backup_open
        {
            return None;
        }
        let source = self.desktop.native_backup_source()?;
        (self.desktop_connection.as_deref() == Some(source.connection_id.as_str()))
            .then_some(source)
    }

    pub(crate) fn backup_start_available(&self) -> bool {
        !self.backup_picker_open
            && self.backup_job.is_none_or(|job| {
                self.desktop.host_job_progress(job).is_some_and(|progress| {
                    matches!(progress.status.as_str(), "completed" | "failed" | "stopped")
                })
            })
            && self.current_backup_source().is_some()
    }

    /// Pick a path for the exact live source. Never fall back to a demo job
    /// or a directory the user did not select.
    pub fn begin_backup_form(&mut self, tx: &mut Tx) {
        if !self.backup_start_available() {
            return;
        }
        let Some(source) = self.current_backup_source() else {
            return;
        };
        self.backup_picker_open = true;
        self.backup_error = None;
        let options = FileDialogOptions {
            title: "Backup the live database".into(),
            file_name: Some("datazen-backup.sql".into()),
            ..Default::default()
        }
        .filter("SQL dump", &["sql"]);
        tx.save_file(options, move |state: &mut AppState, result, _| {
            state.backup_answered(&source, result);
        });
    }

    fn backup_answered(
        &mut self,
        source: &datazen_ui_api::NativeBackupSource,
        result: FileDialogResult,
    ) {
        if !std::mem::take(&mut self.backup_picker_open) {
            return;
        }
        let path = match result {
            Ok(Some(path)) => path,
            Ok(None) => {
                self.backup_error = Some("the backup was cancelled; nothing was written".into());
                return;
            }
            Err(_) => {
                self.backup_error =
                    Some("The save dialog is unavailable; nothing was written.".into());
                return;
            }
        };
        if self.current_backup_source().as_ref() != Some(source) {
            self.backup_error =
                Some("The source connection changed. Choose the backup output again.".into());
            return;
        }
        match self.desktop.start_native_backup(source, &path) {
            Ok(job) => {
                self.backup_job = Some(job);
                self.backup_error = None;
                self.backup_snapshot = self.desktop.host_job_progress(job);
            }
            Err(error) => self.backup_error = Some(error),
        }
    }

    /// Only the real job associated with this Tools pane can be stopped.
    pub fn stop_backup(&mut self) {
        let Some(job) = self.backup_job else { return };
        match self.desktop.stop_host_job(job) {
            Ok(()) => {
                self.backup_error = None;
                self.backup_snapshot = self.desktop.host_job_progress(job);
            }
            Err(error) => self.backup_error = Some(error),
        }
    }

    pub fn refresh_backup_progress(&mut self) {
        if let Some(job) = self.backup_job {
            self.backup_snapshot = self.desktop.host_job_progress(job);
        }
    }
}
