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
mod tests {
    use super::*;
    use crate::live::{host_registry, LiveAdapter};
    use crate::store::FileConnectionRepository;
    use datazen_driver_api::{ConnectionConfig, Value};
    use datazen_ui_api::ports::BackupPort;
    use std::time::Duration;

    #[test]
    fn sqlite_backup_window_writes_gzip_and_keeps_the_source_intact() {
        use std::io::Read;
        use std::time::Instant;

        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.sqlite");
        std::fs::File::create(&source).unwrap();
        let config = crate::store::test_support::sqlite_config(
            "source",
            Some(source.to_str().unwrap().into()),
        );
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let driver = host_registry().get(&"sqlite".into()).await.unwrap();
            let handle = driver.connect(&config).await.unwrap();
            driver
                .execute(
                    &handle,
                    "CREATE TABLE items(id INTEGER PRIMARY KEY, label TEXT)",
                )
                .await
                .unwrap();
            driver
                .execute(&handle, "INSERT INTO items VALUES (1, 'gzip fixture')")
                .await
                .unwrap();
            driver.disconnect(handle).await.unwrap();
            ConnectionService::new(repo.clone())
                .save(&crate::host_connection_scope(), config)
                .await
                .unwrap();
        });
        // A writable profile must not put a rollback-journal database into WAL
        // just because a backup reopens it on the worker thread.
        rusqlite::Connection::open(&source)
            .unwrap()
            .pragma_update(None, "journal_mode", "DELETE")
            .unwrap();
        let source_before = std::fs::read(&source).unwrap();
        let adapter = LiveAdapter::with_data_dir(repo, root.path());
        let mut backup = adapter.open_backup_window_port().unwrap();
        assert!(backup
            .open_backup_window_session("source", Some("wrong"))
            .is_err());
        let session = backup
            .open_backup_window_session("source", Some("main"))
            .unwrap();
        let wait = |port: &dyn DesktopAdapter, job| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let snapshot = port.host_job_progress(job).unwrap();
                if snapshot.status != "running" {
                    return snapshot;
                }
                assert!(Instant::now() < deadline, "backup worker did not finish");
                std::thread::sleep(Duration::from_millis(8));
            }
        };
        let output = root.path().join("backup.sql.gz");
        let job = backup
            .start_backup_window_backup(&session, &output, true, &[])
            .unwrap();
        let terminal = wait(backup.as_ref(), job);
        assert_eq!(terminal.status, "completed", "{:?}", terminal.log);
        let mut sql = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(&output).unwrap())
            .read_to_string(&mut sql)
            .unwrap();
        let replay = rusqlite::Connection::open_in_memory().unwrap();
        replay.execute_batch(&sql).unwrap();
        let label: String = replay
            .query_row("SELECT label FROM items WHERE id = 1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(label, "gzip fixture");
        let schema_only = root.path().join("schema.sql");
        let job = backup
            .start_backup_window_backup(&session, &schema_only, false, &["schema-only".into()])
            .unwrap();
        assert_eq!(wait(backup.as_ref(), job).status, "completed");
        let sql = std::fs::read_to_string(schema_only).unwrap();
        let replay = rusqlite::Connection::open_in_memory().unwrap();
        replay.execute_batch(&sql).unwrap();
        let rows: u32 = replay
            .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 0);
        let job = backup
            .start_backup_window_backup(&session, &source, true, &[])
            .unwrap();
        assert_eq!(wait(backup.as_ref(), job).status, "failed");
        let mode: String = rusqlite::Connection::open_with_flags(
            &source,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
        assert_eq!(mode, "delete", "backup changed journal mode");
        assert_eq!(std::fs::read(&source).unwrap(), source_before);
    }

    #[test]
    #[ignore = "requires an isolated PostgreSQL backup fixture"]
    fn postgres_backup_window_streams_only_the_selected_database() {
        server_backup_window_streams_selected_database(
            "postgresql",
            "DATAZEN_BACKUP_WINDOW_TEST_PG_PORT",
            Some("public"),
            None,
            false,
        );
    }

    #[test]
    #[ignore = "requires an isolated PostgreSQL fixture holding an exclusive lock on selected_only"]
    fn postgres_backup_cancellation_preserves_output_and_allows_retry() {
        server_backup_window_streams_selected_database(
            "postgresql",
            "DATAZEN_BACKUP_WINDOW_TEST_PG_PORT",
            Some("public"),
            None,
            true,
        );
    }

    #[test]
    #[ignore = "requires an isolated MySQL backup fixture"]
    fn mysql_backup_window_streams_only_the_selected_database() {
        assert!(
            matches!(
                std::env::var("DATAZEN_NATIVE_KEYRING").as_deref(),
                Ok("file")
            ),
            "The fixture requires the file key backend to avoid the system keychain.",
        );
        let password = std::env::var("DATAZEN_BACKUP_WINDOW_TEST_MYSQL_PASSWORD").unwrap();
        server_backup_window_streams_selected_database(
            "mysql",
            "DATAZEN_BACKUP_WINDOW_TEST_MYSQL_PORT",
            None,
            Some(&password),
            false,
        );
    }

    fn server_backup_window_streams_selected_database(
        engine: &str,
        port_env: &str,
        schema: Option<&str>,
        password: Option<&str>,
        cancel_while_locked: bool,
    ) {
        let fixture = std::path::PathBuf::from(
            std::env::var_os("DATAZEN_BACKUP_WINDOW_TEST_DIRECTORY").unwrap(),
        );
        let port = std::env::var(port_env).unwrap().parse::<u16>().unwrap();
        let root = tempfile::tempdir().unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "backup", "name": "Backup fixture", "databaseType": engine,
            "database": "backup_default", "schema": schema, "password": password,
            "host": "127.0.0.1", "port": port, "username": "datazen_e2e"
        }))
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let driver = host_registry().get(&engine.into()).await.unwrap();
            let handle = driver.connect(&config).await.unwrap();
            let marker = driver
                .query(&handle, "SELECT marker FROM rune_e2e_fixture")
                .await
                .unwrap();
            assert_eq!(
                marker.rows,
                [vec![Some(Value::String(
                    "datazen-backup-window-fixture".into()
                ))]]
            );
            driver.disconnect(handle).await.unwrap();
            ConnectionService::new(repo.clone())
                .save(&crate::host_connection_scope(), config.clone())
                .await
                .unwrap();
        });
        let adapter = LiveAdapter::with_data_dir(repo, root.path());
        let mut backup = adapter.open_backup_window_port().unwrap();
        assert_eq!(
            backup.list_backup_window_profiles().unwrap()[0]
                .database
                .as_deref(),
            Some("backup_default")
        );
        let session = backup
            .open_backup_window_session("backup", Some("backup_selected"))
            .unwrap();
        assert!(session.databases.contains(&"backup_default".into()));
        let output = fixture.join("export.sql.gz");
        let mut wrong = session.clone();
        wrong.database = "backup_default".into();
        assert!(backup
            .start_backup_window_backup(&wrong, &output, true, &[])
            .is_err());
        if cancel_while_locked {
            // The fixture holds ACCESS EXCLUSIVE before creating this marker.
            assert!(fixture.join("source-locked").is_file());
            let cancellation_dir = fixture.join("cancelled");
            std::fs::create_dir(&cancellation_dir).unwrap();
            let destination = cancellation_dir.join("existing.sql.gz");
            std::fs::write(&destination, b"previous backup").unwrap();
            let job = backup
                .start_backup_window_backup(&session, &destination, true, &[])
                .unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            runtime.block_on(async {
                let driver = host_registry().get(&engine.into()).await.unwrap();
                let mut observer_config = config.clone();
                // The observer's short-lived runtime must not own the backup's control pool.
                observer_config.id = "backup-fixture-observer".into();
                let observer = driver.connect(&observer_config).await.unwrap();
                loop {
                    let waiting = driver.query(&observer, "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = 'backup_selected' AND wait_event_type = 'Lock')").await.unwrap();
                    if waiting.rows == [vec![Some(Value::Bool(true))]] {
                        break;
                    }
                    assert!(std::time::Instant::now() < deadline, "backup never reached the locked table");
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                driver.disconnect(observer).await.unwrap();
            });
            backup.stop_host_job(job).unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            while std::fs::read_dir(&cancellation_dir).unwrap().count() != 1 {
                assert!(
                    std::time::Instant::now() < deadline,
                    "backup staging did not retire after cancellation"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(backup.host_job_progress(job).unwrap().status, "stopped");
            assert_eq!(std::fs::read(destination).unwrap(), b"previous backup");
            std::fs::write(fixture.join("release-source"), b"").unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !fixture.join("source-released").is_file() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "fixture did not release the source lock"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let blocked = fixture.join("not-a-file");
        std::fs::create_dir(&blocked).unwrap();
        for (destination, expected) in [(&blocked, "failed"), (&output, "completed")] {
            let job = backup
                .start_backup_window_backup(&session, destination, true, &[])
                .unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            loop {
                let snapshot = backup.host_job_progress(job).unwrap();
                if snapshot.status != "running" {
                    assert_eq!(snapshot.status, expected, "{:?}", snapshot.log);
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        assert!(blocked.is_dir());
        let mut sql = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(std::fs::File::open(output).unwrap()),
            &mut sql,
        )
        .unwrap();
        assert!(sql.contains("selected_only") && !sql.contains("default_only"));
        if engine == "mysql" {
            assert!(sql.contains("INSERT INTO `selected_only`"));
            assert!(!sql.contains("INSERT INTO `backup_selected`."));
        }
    }

    #[test]
    #[ignore = "requires an isolated PostgreSQL restore fixture"]
    fn postgres_restore_window_reports_success_and_unverified_failure() {
        let port = std::env::var("DATAZEN_RESTORE_WINDOW_TEST_PG_PORT")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("settings.json"), r#"{"safeMode":false}"#).unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "restore", "name": "Restore fixture", "databaseType": "postgresql",
            "database": "datazen_restore_window", "schema": "public",
            "host": "127.0.0.1", "port": port, "username": "datazen_e2e"
        }))
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let driver = host_registry().get(&"postgresql".into()).await.unwrap();
            let handle = driver.connect(&config).await.unwrap();
            let marker = driver
                .query(&handle, "SELECT marker FROM public.rune_e2e_fixture")
                .await
                .unwrap();
            assert_eq!(
                marker.rows,
                [vec![Some(Value::String(
                    "datazen-restore-window-fixture".into()
                ))]]
            );
            driver.disconnect(handle).await.unwrap();
            ConnectionService::new(repo.clone())
                .save(&crate::host_connection_scope(), config.clone())
                .await
                .unwrap();
        });
        let adapter = LiveAdapter::with_data_dir(repo, root.path());
        let mut restore = adapter.open_restore_window_port().unwrap();
        let good = root.path().join("good.sql");
        let bad = root.path().join("bad.sql");
        std::fs::write(&good, "CREATE TABLE public.restore_probe(id integer PRIMARY KEY); INSERT INTO public.restore_probe VALUES (1);").unwrap();
        std::fs::write(&bad, "CREATE TABLE public.restore_rollback_probe(id integer PRIMARY KEY); INSERT INTO public.restore_rollback_probe VALUES (1), (1);").unwrap();
        let mut tampered = restore.open_backup_window_session("restore", None).unwrap();
        tampered.database = "postgres".into();
        assert!(restore
            .stage_backup_window_restore_input(&tampered, &good)
            .is_err());
        assert!(restore
            .start_backup_window_restore(&tampered, good.clone(), false)
            .is_err());
        for (path, should_succeed) in [(good, true), (bad, false)] {
            let session = restore
                .open_backup_window_session("restore", Some("datazen_restore_window"))
                .unwrap();
            assert_eq!(session.database, "datazen_restore_window");
            restore
                .stage_backup_window_restore_input(&session, &path)
                .unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(staged) = restore.poll_backup_window_restore_input() {
                    staged.unwrap();
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
            if should_succeed {
                std::fs::write(&path, "CREATE TABLE public.unreviewed_input(id integer);").unwrap();
            }
            let result = restore
                .start_backup_window_restore(&session, path, false)
                .unwrap()
                .recv_timeout(Duration::from_secs(15))
                .unwrap();
            assert_eq!(result.is_ok(), should_succeed, "{result:?}");
            if let Err(message) = result {
                assert!(message.contains("could not be verified"), "{message}");
            }
        }
        runtime.block_on(async {
            let driver = host_registry().get(&"postgresql".into()).await.unwrap();
            let handle = driver.connect(&config).await.unwrap();
            let rows = driver
                .query(&handle, "SELECT id FROM public.restore_probe")
                .await
                .unwrap();
            assert_eq!(rows.rows, [vec![Some(Value::Integer(1))]]);
            let untouched = driver
                .query(&handle, "SELECT to_regclass('public.unreviewed_input')")
                .await
                .unwrap();
            assert_eq!(untouched.rows, [vec![None]]);
            driver.disconnect(handle).await.unwrap();
        });
    }
}
