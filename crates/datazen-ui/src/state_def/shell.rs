use super::AppState;
use crate::views::RunningExecutionCloseRequest;
use std::cell::Cell;

pub struct ShellStore {
    pub(crate) app_archive: crate::native_app_archive::ArchiveDialog,
    pub(crate) detached_input: rune::TextEdit,
    pub collapsed: std::collections::BTreeSet<String>,
    pub(crate) titlebar_menu: crate::components::menu_bar::MenuBarState,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) native_sync_window: Option<crate::app::native_sync_window::OpenWindow>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) native_schema_window: Option<crate::app::native_sync_window::OpenWindow>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) native_transfer_window: Option<crate::app::native_sync_window::OpenWindow>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) native_sync_child_lifetime: Option<crate::app::native_sync_window::Lifetime>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) backup_window: Option<crate::app::native_backup_window::OpenWindow>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) restore_window: Option<crate::app::native_backup_window::OpenWindow>,
    pub splitter_preview: Option<(String, u32)>,
    pub running_close_request: Option<RunningExecutionCloseRequest>,
    pub running_close_epoch: u64,
    pub running_close_outcome: Option<(RunningExecutionCloseRequest, bool)>,
    pub(crate) running_close_sql_copied_until: Option<f64>,
    pub(crate) shell_feedback: crate::shell_feedback::ShellFeedback,
    pub(crate) app_approvals: crate::app_approvals::AppApprovals,
    pub system_dark: Cell<bool>,
}

impl Default for ShellStore {
    fn default() -> Self {
        Self {
            app_archive: Default::default(),
            detached_input: rune::TextEdit::new(String::new()),
            collapsed: Default::default(),
            titlebar_menu: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            native_sync_window: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            native_schema_window: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            native_transfer_window: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            native_sync_child_lifetime: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            backup_window: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            restore_window: Default::default(),
            splitter_preview: Default::default(),
            running_close_request: Default::default(),
            running_close_epoch: Default::default(),
            running_close_outcome: Default::default(),
            running_close_sql_copied_until: Default::default(),
            shell_feedback: Default::default(),
            app_approvals: Default::default(),
            system_dark: Cell::new(true),
        }
    }
}

impl ShellStore {
    pub fn ask_running_execution_close(&mut self, request: RunningExecutionCloseRequest) {
        self.running_close_request = Some(request);
        self.running_close_epoch = self.running_close_epoch.wrapping_add(1);
        self.running_close_outcome = None;
        self.running_close_sql_copied_until = None;
    }

    pub(crate) fn take_running_execution_close(&mut self) -> Option<RunningExecutionCloseRequest> {
        let request = self.running_close_request.take()?;
        self.running_close_sql_copied_until = None;
        Some(request)
    }
}
