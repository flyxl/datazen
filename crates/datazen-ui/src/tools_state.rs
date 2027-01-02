
use crate::state_def::AppState;
use crate::types::Section;
use rune::{FileDialogOptions, FileDialogResult, Tx};

pub(crate) const SETTINGS_IMPORT_UNAVAILABLE: &str = "Table import is unavailable in this host.";

impl AppState {
    pub(crate) fn supports_tools_backup(&self) -> bool {
        self.desktop.supports_native_transfer() && self.desktop.supports_native_backup()
    }

    pub(crate) fn open_native_backup_tool(&mut self) {
        if self.supports_tools_backup() {
            if self.active != Section::Tools {
                self.select(Section::Tools);
            }
            if self.active == Section::Tools {
                self.retire_native_migration_history();
                self.retire_native_transfer_worker_error();
                self.tools.native_tools_backup_open = true;
            }
        }
    }

    pub(crate) fn show_native_transfer_tool(
        &mut self,
        tool: crate::native_transfer_state::NativeTool,
    ) {
        self.tools.native_tools_backup_open = false;
        self.set_native_tool(tool);
        if self.tools.native_transfer.tool == tool {
            crate::views::native_transfer::limitations::open(self);
        }
    }

    pub(crate) fn settings_table_import_available(&self) -> bool {
        self.demo_fallback_allowed() || self.desktop.supports_native_transfer()
    }

    fn require_settings_import(&mut self) -> bool {
        if self.settings_table_import_available() {
            return true;
        }
        self.tools.import_step = 0;
        self.tools.import_error = Some(SETTINGS_IMPORT_UNAVAILABLE.into());
        false
    }

    pub fn import_next(&mut self) {
        if !self.require_settings_import() {
            return;
        }
        if self.tools.import_source.text.trim().is_empty() {
            self.tools.import_error = Some("a source is required".into());
            return;
        }
        self.tools.import_error = None;
        if self.desktop.supports_native_transfer() {
            self.sync_desktop_connections();
        }
        self.tools.import_step = 1;
    }

    pub fn import_finish(&mut self) {
        if !self.require_settings_import() {
            return;
        }
        if self.tools.import_target.text.trim().is_empty() {
            self.tools.import_error = Some("a target table is required".into());
            return;
        }
        self.tools.import_error = None;
        if self.desktop.supports_native_transfer() {
            self.start_csv_review();
        } else {
            self.tools.import_step = 2;
        }
    }

    pub(crate) fn current_backup_source(&self) -> Option<datazen_ui_api::NativeBackupSource> {
        if self.connection.connect_loading.is_some()
            || self.active != Section::Tools
            || !self.tools.native_tools_backup_open
        {
            return None;
        }
        let source = self.desktop.native_backup_source()?;
        (self.connection.desktop_connection.as_deref() == Some(source.connection_id.as_str()))
            .then_some(source)
    }

    pub(crate) fn backup_start_available(&self) -> bool {
        !self.tools.backup_picker_open
            && self.tools.backup_job.is_none_or(|job| {
                self.desktop.host_job_progress(job).is_some_and(|progress| {
                    matches!(progress.status.as_str(), "completed" | "failed" | "stopped")
                })
            })
            && self.current_backup_source().is_some()
    }

    pub fn begin_backup_form(&mut self, tx: &mut Tx) {
        if !self.backup_start_available() {
            return;
        }
        let Some(source) = self.current_backup_source() else {
            return;
        };
        self.tools.backup_picker_open = true;
        self.tools.backup_error = None;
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
        if !std::mem::take(&mut self.tools.backup_picker_open) {
            return;
        }
        let path = match result {
            Ok(Some(path)) => path,
            Ok(None) => {
                self.tools.backup_error = Some("the backup was cancelled; nothing was written".into());
                return;
            }
            Err(_) => {
                self.tools.backup_error =
                    Some("The save dialog is unavailable; nothing was written.".into());
                return;
            }
        };
        if self.current_backup_source().as_ref() != Some(source) {
            self.tools.backup_error =
                Some("The source connection changed. Choose the backup output again.".into());
            return;
        }
        match self.desktop.start_native_backup(source, &path) {
            Ok(job) => {
                self.tools.backup_job = Some(job);
                self.tools.backup_error = None;
                self.tools.backup_snapshot = self.desktop.host_job_progress(job);
            }
            Err(error) => self.tools.backup_error = Some(error),
        }
    }

    pub fn stop_backup(&mut self) {
        let Some(job) = self.tools.backup_job else { return };
        match self.desktop.stop_host_job(job) {
            Ok(()) => {
                self.tools.backup_error = None;
                self.tools.backup_snapshot = self.desktop.host_job_progress(job);
            }
            Err(error) => self.tools.backup_error = Some(error),
        }
    }

    pub fn refresh_backup_progress(&mut self) {
        if let Some(job) = self.tools.backup_job {
            self.tools.backup_snapshot = self.desktop.host_job_progress(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_import_without_capability_cannot_open_a_fake_wizard_or_finish() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let mut state = AppState::without_demo_data();
                assert!(!state.settings_table_import_available());
                state.tools.import_source = rune::TextEdit::new("/synthetic/input.csv");
                state.tools.import_target = rune::TextEdit::new("customers");
                state.import_next();
                assert_eq!(state.tools.import_step, 0);
                assert_eq!(
                    state.tools.import_error.as_deref(),
                    Some(SETTINGS_IMPORT_UNAVAILABLE)
                );

                state.tools.import_step = 1;
                state.import_finish();
                assert_eq!(state.tools.import_step, 0);
                assert_eq!(
                    state.tools.import_error.as_deref(),
                    Some(SETTINGS_IMPORT_UNAVAILABLE)
                );
                assert!(!state.tools.native_csv.busy());
                assert!(state.tools.native_csv.review.is_none());
                assert!(state.tools.native_csv.inserted.is_none());
                assert_eq!(state.tools.import_source.text, "/synthetic/input.csv");
                assert_eq!(state.tools.import_target.text, "customers");

                let mut runtime = rune::Runtime::new(
                    state,
                    crate::view,
                    (1440.0, 900.0),
                    rune::Env::new(false, 1.0),
                );
                runtime.state.open_settings(Some("dataBrowsing"));
                runtime.frame(0.0);
                runtime.settle_all();
                runtime.frame(0.0);
                assert!(runtime.find("import-unavailable").is_some());
                for key in [
                    "import-source-input",
                    "import-browse",
                    "import-next",
                    "import-target-input",
                    "import-finish",
                    "import-ready",
                ] {
                    assert!(runtime.find(key).is_none(), "unexpected {key}");
                }
                assert!(runtime.file_dialog().is_none());
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
