//! The Backup window's private, capability-bound lane (T026 host). Like
//! `live_sync_child`, this port never reuses the main window's reply queue
//! or SQL session: the window's connects are fresh read-only opens and its
//! backup jobs go through the shared `HostJobs` lane, which re-verifies the
//! physical identity before any write.
//!
//! The detached window also supports profiles whose runtime provider exposes
//! streaming SQL backup. File sources keep their physical identity checks.

use datazen_driver_bundle::file as local_db;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
};

use super::live_restore::{RestoreHost, ReviewedTarget};

use datazen::backup::restore_input::{stage_native_input, StagedRestoreInput};
use datazen::connection::application::ConnectionService;
use datazen::execution::{
    application::RuntimeConnectionUseCases,
    runtime::driver_registry::DriverRegistry,
    target::{ExecutionTarget, NamespaceTarget},
};
use datazen_ui_api::{
    BackupWindowProfile, BackupWindowSession, ColumnFilter, ColumnSort, ConnectionProfile,
    DesktopAdapter, ProgressSnapshot, Setting, TablePage,
};

pub(super) struct BackupPort {
    profiles: Vec<BackupWindowProfile>,
    settings: Vec<Setting>,
    service: Arc<ConnectionService>,
    registry: Arc<DriverRegistry>,
    host_jobs: Arc<crate::jobs::HostJobs>,
    restore: Option<Arc<RestoreHost>>,
    server_backup: Option<(
        Arc<RuntimeConnectionUseCases>,
        Arc<crate::backend::HostProfiles>,
    )>,
    server_review: Option<(BackupWindowSession, u64)>,
    reviewed: Option<(BackupWindowSession, ReviewedTarget)>,
    staging: Option<mpsc::Receiver<Result<(PathBuf, StagedRestoreInput), String>>>,
    staged: Option<(PathBuf, StagedRestoreInput)>,
}

impl BackupPort {
    pub(super) fn new(
        profiles: Vec<BackupWindowProfile>,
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
            restore: None,
            server_backup: None,
            server_review: None,
            reviewed: None,
            staging: None,
            staged: None,
        }
    }

    pub(super) fn with_restore(mut self, host: RestoreHost) -> Self {
        self.restore = Some(Arc::new(host));
        self
    }

    pub(super) fn with_server_backup(
        mut self,
        runtime: Arc<RuntimeConnectionUseCases>,
        profiles: Arc<crate::backend::HostProfiles>,
    ) -> Self {
        self.server_backup = Some((runtime, profiles));
        self
    }

    pub(super) fn with_reviewed_workspace_target(
        mut self,
        session: BackupWindowSession,
        review: ReviewedTarget,
    ) -> Self {
        self.reviewed = Some((session, review));
        self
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

datazen_ui_api::default_desktop_ports!(BackupPort, except BackupPort, PreferencesPort);

impl datazen_ui_api::ports::BackupPort for BackupPort {
    fn list_backup_window_profiles(&mut self) -> Result<Vec<BackupWindowProfile>, String> {
        Ok(self.profiles.clone())
    }

    fn supports_native_backup(&self) -> bool {
        true
    }

    fn open_backup_window_session(
        &mut self,
        connection_id: &str,
        database: Option<&str>,
    ) -> Result<BackupWindowSession, String> {
        let connection_name = self
            .profiles
            .iter()
            .find(|profile| profile.connection.id == connection_id)
            .ok_or_else(|| format!("no connection '{connection_id}' in the store"))?
            .connection
            .name
            .clone();
        self.reviewed = None;
        self.discard_backup_window_restore_input();
        let restore_review = self
            .restore
            .as_ref()
            .map(|host| futures_executor::block_on(host.review_configured(connection_id, database)))
            .transpose()?;
        let database = restore_review
            .as_ref()
            .map(|(name, _)| name.as_str())
            .or(database);
        self.server_review = None;
        let mut config = self.plain_config(connection_id)?;
        let file_source = local_db::supports(&config.database_type);
        let server_profiles = self.server_backup.as_ref().map(|(_, profiles)| profiles);
        if !file_source && server_profiles.is_none() && restore_review.is_none() {
            return Err("The selected connection does not support native backup.".into());
        }
        let revision = server_profiles.map(|profiles| profiles.revision_of(connection_id));
        config.read_only = true;
        let driver = futures_executor::block_on(self.registry.get(&config.database_type))
            .ok_or_else(|| format!("no driver for '{}'", config.database_type))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "Could not start the backup catalog runtime.")?;
        let session = runtime.block_on(async {
            let handle = driver
                .connect(&config)
                .await
                .map_err(|_| "Could not open the backup source.")?;
            let result: Result<BackupWindowSession, String> = async {
                let databases = driver
                    .get_databases(&handle)
                    .await
                    .map_err(|_| "Could not read the backup source catalog.")?;
                let database = match database {
                    Some(pick) if databases.iter().any(|name| name == pick) => pick.to_owned(),
                    Some(_) => return Err("The selected backup database is unavailable.".into()),
                    None => config
                        .database
                        .as_ref()
                        .filter(|name| databases.contains(name))
                        .or_else(|| databases.first())
                        .cloned()
                        .ok_or("The connection offered no database.")?,
                };
                let identity = if file_source {
                    local_db::backup::source_identity(driver.as_ref(), &handle, &database).await?
                } else {
                    uuid::Uuid::new_v4().to_string()
                };
                Ok(BackupWindowSession {
                    connection_id: connection_id.to_owned(),
                    connection_name,
                    databases,
                    database,
                    identity,
                })
            }
            .await;
            let closed = driver.disconnect(handle).await;
            let session = result?;
            closed.map_err(|_| "Could not close the backup catalog connection.")?;
            Ok::<_, String>(session)
        })?;
        if let Some((_, reviewed)) = restore_review {
            self.reviewed = Some((session.clone(), reviewed));
        } else if let Some(revision) = revision.filter(|_| !file_source) {
            self.server_review = Some((session.clone(), revision));
        }
        Ok(session)
    }

    fn start_backup_window_backup(
        &mut self,
        session: &BackupWindowSession,
        path: &std::path::Path,
        compress: bool,
        options: &[String],
    ) -> Result<u64, String> {
        if !path.is_absolute() {
            return Err("Choose an absolute backup destination.".into());
        }
        let config = self.plain_config(&session.connection_id)?;
        let options =
            datazen::backup::parse_backup_options(options).map_err(|error| error.to_string())?;
        if !local_db::supports(&config.database_type) {
            let (runtime, profiles) = self
                .server_backup
                .as_ref()
                .ok_or("Server backup is unavailable.")?;
            let (expected, revision) = self
                .server_review
                .as_ref()
                .ok_or("Select the backup source again.")?;
            if expected != session || profiles.revision_of(&session.connection_id) != *revision {
                return Err("The selected backup source changed. Select it again.".into());
            }
            let driver = futures_executor::block_on(self.registry.get(&config.database_type))
                .ok_or("The selected backup driver is unavailable.")?;
            let schema = datazen::services::schema_scope::metadata_schema(
                driver.as_ref(),
                None,
                None,
                config.schema.as_deref(),
            );
            let target = ExecutionTarget::new(
                datazen::shared::id::ConnectionId::new(&session.connection_id),
                NamespaceTarget::new(Some(session.database.clone()), None, schema, vec![]),
            );
            return Ok(self
                .host_jobs
                .spawn_server_backup(crate::jobs::ServerBackup {
                    runtime: runtime.clone(),
                    profiles: profiles.clone(),
                    target,
                    revision: *revision,
                    destination: path.to_owned(),
                    compress,
                    options,
                }));
        }
        // The job re-verifies the session's identity on its own read-only
        // handle, so a swapped file is refused even after this check.
        Ok(self.host_jobs.spawn_backup(
            Arc::clone(&self.registry),
            config,
            session.database.clone(),
            session.identity.clone(),
            path.to_path_buf(),
            compress,
            options,
        ))
    }

    fn stage_backup_window_restore_input(
        &mut self,
        session: &BackupWindowSession,
        path: &Path,
    ) -> Result<(), String> {
        self.discard_backup_window_restore_input();
        if !path.is_absolute()
            || self
                .reviewed
                .as_ref()
                .is_none_or(|(expected, _)| expected != session)
        {
            return Err("The selected restore input or target changed.".into());
        }
        let path = path.to_owned();
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("datazen-restore-input".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| "Could not start the restore worker.".to_owned())
                    .and_then(|runtime| {
                        runtime
                            .block_on(stage_native_input(&path))
                            .map_err(|error| error.to_string())
                    })
                    .map(|staged| (path, staged));
                let _ = sender.send(result);
            })
            .map_err(|_| "Could not start the restore worker.".to_owned())?;
        self.staging = Some(receiver);
        Ok(())
    }

    fn poll_backup_window_restore_input(&mut self) -> Option<Result<(), String>> {
        let result = match self.staging.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The restore worker stopped unexpectedly.".into())
            }
        };
        self.staging = None;
        Some(result.map(|input| self.staged = Some(input)))
    }

    fn discard_backup_window_restore_input(&mut self) {
        self.staging = None;
        self.staged = None;
    }

    fn start_backup_window_restore(
        &mut self,
        session: &BackupWindowSession,
        path: std::path::PathBuf,
        overwrite: bool,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        let host = self
            .restore
            .as_ref()
            .ok_or("Restore is unavailable.")?
            .clone();
        let (expected, reviewed) = self
            .reviewed
            .take()
            .ok_or("Select the restore target again.")?;
        if expected != *session || !path.is_absolute() {
            self.discard_backup_window_restore_input();
            return Err("The selected restore input or target changed.".into());
        }
        let (_, staged) = self
            .staged
            .take()
            .filter(|(selected, _)| selected == &path)
            .ok_or("The selected restore input or target changed.")?;
        let options = if overwrite {
            vec!["overwrite".to_owned()]
        } else {
            Vec::new()
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("datazen-restore".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| "Could not start the restore worker.".to_owned())
                    .and_then(|runtime| runtime.block_on(host.submit(reviewed, staged, options)));
                let _ = sender.send(result);
            })
            .map_err(|_| "Could not start the restore worker.".to_owned())?;
        Ok(receiver)
    }
}

impl datazen_ui_api::ports::ConnectionPort for BackupPort {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(self
            .profiles
            .iter()
            .map(|profile| profile.connection.clone())
            .collect())
    }
}

impl datazen_ui_api::ports::PreferencesPort for BackupPort {
    fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
        Ok(self.settings.clone())
    }
}

impl datazen_ui_api::ports::TablePort for BackupPort {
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
}

impl DesktopAdapter for BackupPort {
    fn host_job_progress(&self, job: u64) -> Option<ProgressSnapshot> {
        self.host_jobs.progress(job)
    }

    fn stop_host_job(&self, job: u64) -> Result<(), String> {
        self.host_jobs.stop(job)
    }
}

#[cfg(test)]
#[path = "live_backup_window_port/tests.rs"]
mod tests;
