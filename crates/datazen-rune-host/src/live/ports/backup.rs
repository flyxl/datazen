use super::*;
use datazen_ui_api::ports::PreferencesPort;

impl datazen_ui_api::ports::BackupPort for LiveAdapter {
    fn supports_native_restore(&self) -> bool {
        true
    }

    fn open_restore_window_port(&self) -> Option<Box<dyn DesktopAdapter>> {
        let host = live_restore::RestoreHost {
            service: self.service.clone(),
            profiles: self.profiles.clone(),
            runtime: self.runtime.clone(),
            registry: self.registry.clone(),
            directory: self.data_dir.clone(),
        };
        let profiles = futures_executor::block_on(host.list_profiles()).ok()?;
        Some(Box::new(
            live_backup_window_port::BackupPort::new(
                profiles,
                self.read_ui_settings().unwrap_or_default(),
                self.service.clone(),
                self.registry.clone(),
                self.host_jobs.clone(),
            )
            .with_restore(host),
        ))
    }

    fn open_backup_window_port(&self) -> Option<Box<dyn DesktopAdapter>> {
        let worker = self.jobs.lock().ok()?.clone();
        if worker.is_closed() {
            return None;
        }
        let profiles =
            futures_executor::block_on(self.service.list_redacted(&crate::host_connection_scope()))
                .ok()?
                .into_iter()
                .filter(|config| {
                    local_db::supports(&config.database_type)
                        || futures_executor::block_on(
                            self.registry.resource_provider(&config.database_type),
                        )
                        .is_ok_and(|provider| {
                            provider.capabilities().snapshot.confirmed.contains_key(
                                datazen_driver_api::sql_dump::stream::BACKUP_CAPABILITY,
                            )
                        })
                })
                .map(|config| datazen_ui_api::BackupWindowProfile {
                    group: config.group,
                    pinned: config.pinned,
                    connection: ConnectionProfile {
                        id: config.id,
                        name: config.name,
                        engine: config.database_type.clone(),
                        host: config.host,
                    },
                    database: if local_db::supports(&config.database_type) {
                        config
                            .database
                            .as_deref()
                            .and_then(|path| std::path::Path::new(path).file_name())
                            .map(|name| name.to_string_lossy().into_owned())
                    } else {
                        config.database
                    },
                })
                .collect();
        Some(Box::new(
            live_backup_window_port::BackupPort::new(
                profiles,
                self.read_ui_settings().unwrap_or_default(),
                Arc::clone(&self.service),
                Arc::clone(&self.registry),
                Arc::clone(&self.host_jobs),
            )
            .with_server_backup(self.runtime.clone(), self.profiles.clone()),
        ))
    }

    fn supports_native_backup(&self) -> bool {
        true
    }

    fn native_backup_source(&self) -> Option<datazen_ui_api::NativeBackupSource> {
        self.session.lock().ok()?.backup_source()
    }

    fn start_native_backup(
        &mut self,
        expected: &datazen_ui_api::NativeBackupSource,
        path: &Path,
    ) -> Result<u64, String> {
        if !path.is_absolute() {
            return Err("Choose an absolute backup destination.".into());
        }
        if self.native_backup_source().as_ref() != Some(expected) {
            return Err("The source connection changed. Choose the backup output again.".into());
        }
        let config = self.plain_config(&expected.connection_id)?;
        if !local_db::supports(&config.database_type) {
            return Err(local_db::backup::UNSUPPORTED.into());
        }
        // Hold the live generation check through dispatch. The immutable file
        // identity is checked again on the worker's own read-only handle.
        let session = self
            .session
            .lock()
            .map_err(|_| "The live source is unavailable.")?;
        if session.backup_source().as_ref() != Some(expected) {
            return Err("The source connection changed. Choose the backup output again.".into());
        }
        let identity = session
            .opened_file_identity
            .clone()
            .ok_or(local_db::backup::NO_IDENTITY)?;
        Ok(self.host_jobs.spawn_backup(
            Arc::clone(&self.registry),
            config,
            local_db::CATALOG.into(),
            identity,
            path.to_path_buf(),
            false,
            Default::default(),
        ))
    }
}
