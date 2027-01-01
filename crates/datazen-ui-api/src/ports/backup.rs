use super::*;

/// Identity of the live source the backup picker was opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeBackupSource {
    pub connection_id: String,
    pub database: String,
    pub session_generation: u32,
}

/// Saved connection details displayed in the Backup and Restore windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupWindowProfile {
    pub connection: ConnectionProfile,
    pub database: Option<String>,
    pub group: Option<String>,
    pub pinned: bool,
}

/// The Backup window's own read-only connect result: the databases the
/// connection offered, the chosen database, and the physical identity the
/// backup job re-verifies before it writes. The session lives only in the
/// window's state; no live SQL session is shared with the main window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupWindowSession {
    pub connection_id: String,
    pub connection_name: String,
    pub databases: Vec<String>,
    pub database: String,
    pub identity: String,
}

pub trait BackupPort: ConnectionPort {
    desktop_fallback! {
        None;
        /// The Backup window's own lane: like the migration ports, no existing
        /// adapter is shareable across two runtimes. The port serves the
        /// window's read-only connects and its backup jobs only.
        fn open_backup_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
        fn open_restore_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
        fn poll_backup_window_restore_input(&mut self) -> Option<Result<(), String>>;
        /// Snapshot the live source while the user chooses the output path.
        fn native_backup_source(&self) -> Option<NativeBackupSource>;
    }

    desktop_fallback! {
        false;
        fn supports_native_restore(&self) -> bool;
        /// This host has a real backup provider. This does not imply Restore or
        /// support for the currently open driver.
        fn supports_native_backup(&self) -> bool;
    }

    fn list_backup_window_profiles(&mut self) -> Result<Vec<BackupWindowProfile>, String> {
        self.list_connections().map(|profiles| {
            profiles
                .into_iter()
                .map(|connection| BackupWindowProfile {
                    connection,
                    database: None,
                    group: None,
                    pinned: false,
                })
                .collect()
        })
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn stage_backup_window_restore_input(
            &mut self,
            _session: &BackupWindowSession,
            _path: &std::path::Path,
        ) -> Result<(), String>;
        fn start_backup_window_restore(
            &mut self,
            _session: &BackupWindowSession,
            _path: std::path::PathBuf,
            _overwrite: bool,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        /// The Backup window's read-only connect: snapshot the offered
        /// databases and the physical identity of the chosen one. Synchronous
        /// and bounded — a file-backed connect only.
        fn open_backup_window_session(
            &mut self,
            _connection_id: &str,
            _database: Option<&str>,
        ) -> Result<BackupWindowSession, String>;
        /// Start the Backup window's backup through the shared job lane. The
        /// job re-verifies the session's identity before it writes.
        fn start_backup_window_backup(
            &mut self,
            _session: &BackupWindowSession,
            _path: &std::path::Path,
            _compress: bool,
            _options: &[String],
        ) -> Result<u64, String>;
        /// Start only the exact still-open source and explicitly picked path.
        fn start_native_backup(
            &mut self,
            _source: &NativeBackupSource,
            _path: &std::path::Path,
        ) -> Result<u64, String>;
    }

    fn discard_backup_window_restore_input(&mut self) {}
}

#[cfg(test)]
mod tests;
