use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeBackupSource {
    pub connection_id: String,
    pub database: String,
    pub session_generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupWindowProfile {
    pub connection: ConnectionProfile,
    pub database: Option<String>,
    pub group: Option<String>,
    pub pinned: bool,
}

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
        fn open_backup_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
        fn open_restore_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
        fn poll_backup_window_restore_input(&mut self) -> Option<Result<(), String>>;
        fn native_backup_source(&self) -> Option<NativeBackupSource>;
    }

    desktop_fallback! {
        false;
        fn supports_native_restore(&self) -> bool;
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
        fn open_backup_window_session(
            &mut self,
            _connection_id: &str,
            _database: Option<&str>,
        ) -> Result<BackupWindowSession, String>;
        fn start_backup_window_backup(
            &mut self,
            _session: &BackupWindowSession,
            _path: &std::path::Path,
            _compress: bool,
            _options: &[String],
        ) -> Result<u64, String>;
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
