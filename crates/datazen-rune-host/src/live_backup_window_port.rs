//! The Backup window's private, capability-bound lane (T026 host). Like
//! `live_sync_child`, this port never reuses the main window's reply queue
//! or SQL session: the window's connects are fresh read-only opens and its
//! backup jobs go through the shared `HostJobs` lane, which re-verifies the
//! physical identity before any write.
//!
//! The port deliberately lists SQLite connections only — the one engine the
//! native host can actually dump today (`LiveAdapter::start_native_backup`
//! holds the same line for the embedded Tools pane).

use std::sync::Arc;

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen_ui_api::{
    BackupWindowSession, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, Setting,
    TablePage, ProgressSnapshot,
};

pub(super) struct BackupPort {
    profiles: Vec<ConnectionProfile>,
    settings: Vec<Setting>,
    service: Arc<ConnectionService>,
    registry: Arc<DriverRegistry>,
    host_jobs: Arc<crate::jobs::HostJobs>,
}

impl BackupPort {
    pub(super) fn new(
        profiles: Vec<ConnectionProfile>,
        settings: Vec<Setting>,
        service: Arc<ConnectionService>,
        registry: Arc<DriverRegistry>,
        host_jobs: Arc<crate::jobs::HostJobs>,
    ) -> Self {
        Self {
            profiles,
            settings,
            service,
            registry,
            host_jobs,
        }
    }

    fn plain_config(
        &self,
        connection_id: &str,
    ) -> Result<datazen_driver_api::ConnectionConfig, String> {
        let scope = crate::host_connection_scope();
        let config = futures_executor::block_on(self.service.get(&scope, connection_id))
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("no connection '{connection_id}' in the store"))?;
        crate::live_tunnels::require_direct_native_connection(&config)?;
        Ok(config)
    }
}

impl DesktopAdapter for BackupPort {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(self.profiles.clone())
    }

    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("the Backup window does not read table pages".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("the Backup window never writes cells".into())
    }

    fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
        Ok(self.settings.clone())
    }

    fn supports_native_backup(&self) -> bool {
        true
    }

    fn open_backup_window_session(
        &mut self,
        connection_id: &str,
        database: Option<&str>,
    ) -> Result<BackupWindowSession, String> {
        if !self.profiles.iter().any(|p| p.id == connection_id) {
            return Err(format!("no connection '{connection_id}' in the store"));
        }
        let mut config = self.plain_config(connection_id)?;
        if config.database_type != "sqlite" {
            return Err("The selected connection does not support native SQLite backup.".into());
        }
        config.read_only = true;
        let driver = futures_executor::block_on(self.registry.get(&config.database_type))
            .ok_or_else(|| format!("no driver for '{}'", config.database_type))?;
        let handle = futures_executor::block_on(driver.connect(&config))
            .map_err(|error| error.to_string())?;
        let databases = futures_executor::block_on(driver.get_databases(&handle))
            .map_err(|error| error.to_string())?;
        let database = match database.filter(|pick| databases.iter().any(|name| name == *pick)) {
            Some(pick) => pick.to_owned(),
            None => databases
                .first()
                .cloned()
                .ok_or_else(|| "the connection offered no database".to_owned())?,
        };
        let identity = futures_executor::block_on(
            driver.physical_database_identity(&handle, &database),
        )
        .ok()
        .flatten()
        .ok_or("Could not verify the SQLite backup source file.")?;
        let connection_name = self
            .profiles
            .iter()
            .find(|p| p.id == connection_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        Ok(BackupWindowSession {
            connection_id: connection_id.to_owned(),
            connection_name,
            databases,
            database,
            identity,
        })
    }

    fn start_backup_window_backup(
        &mut self,
        session: &BackupWindowSession,
        path: &std::path::Path,
    ) -> Result<u64, String> {
        if !path.is_absolute() {
            return Err("Choose an absolute backup destination.".into());
        }
        let config = self.plain_config(&session.connection_id)?;
        if config.database_type != "sqlite" {
            return Err("The selected connection does not support native SQLite backup.".into());
        }
        // The job re-verifies the session's identity on its own read-only
        // handle, so a swapped file is refused even after this check.
        Ok(self.host_jobs.spawn_backup(
            Arc::clone(&self.registry),
            config,
            session.database.clone(),
            session.identity.clone(),
            path.to_path_buf(),
        ))
    }

    fn host_job_progress(&self, job: u64) -> Option<ProgressSnapshot> {
        self.host_jobs.progress(job)
    }

    fn stop_host_job(&self, job: u64) -> Result<(), String> {
        self.host_jobs.stop(job)
    }
}
