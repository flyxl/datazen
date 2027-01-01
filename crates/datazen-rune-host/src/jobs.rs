//! Desktop file-job progress and atomic publication. Backups run on private
//! workers; Settings exports use the live SQL worker and its open connection.

use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::jobs::CancelToken;
use datazen_driver_api::ConnectionConfig;
use datazen_driver_bundle::file::backup;
use datazen_ui_api::ProgressSnapshot;

mod server_backup;
pub(crate) use server_backup::ServerBackup;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tempfile::NamedTempFile;

pub(crate) struct FileJob(Mutex<ProgressSnapshot>, CancelToken);

pub(crate) const DESTINATION_EXISTS: &str =
    "The selected destination already exists. Choose a new file.";

struct StagedOutput {
    destination: PathBuf,
    file: NamedTempFile,
    create_only: bool,
}

impl FileJob {
    fn snapshot(&self) -> MutexGuard<'_, ProgressSnapshot> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn progress(&self, percent: u32, message: String) -> Result<(), String> {
        let mut snapshot = self.snapshot();
        if snapshot.status != "running" {
            return Err("stopped".into());
        }
        snapshot.percent = percent;
        snapshot.log.push(message);
        Ok(())
    }

    pub(crate) fn fail(&self, error: String) {
        let mut snapshot = self.snapshot();
        if snapshot.status == "running" {
            snapshot.status = "failed".into();
            snapshot.log.push(error);
        }
    }

    fn stop(&self) {
        let mut snapshot = self.snapshot();
        if snapshot.status == "running" {
            self.1.cancel();
            snapshot.status = "stopped".into();
            snapshot.log.push("stopped".into());
        }
    }

    pub(crate) fn cancel_token(&self) -> &CancelToken {
        &self.1
    }

    pub(crate) fn publish_export(
        &self,
        destination: &Path,
        file: NamedTempFile,
    ) -> Result<(), String> {
        self.publish(
            StagedOutput {
                destination: destination.to_owned(),
                file,
                create_only: true,
            },
            None,
        )
    }

    fn publish(&self, staged: StagedOutput, backup_source: Option<&str>) -> Result<(), String> {
        // Only publication and the terminal state share the lock with Stop.
        // A stopped job drops its temporary file and leaves the destination intact.
        let mut snapshot = self.snapshot();
        if snapshot.status == "running" {
            let StagedOutput {
                destination,
                file,
                create_only,
            } = staged;
            if create_only {
                file.persist_noclobber(&destination).map_err(|e| {
                    match (e.error.kind(), backup_source) {
                        (io::ErrorKind::AlreadyExists, None) => DESTINATION_EXISTS.to_owned(),
                        _ => e.error.to_string(),
                    }
                })?;
            } else {
                // Existing-output backup keeps the normal overwrite semantics
                // for a distinct file. Recheck the actual resolved destination
                // before publication, after the potentially slow staging.
                backup::verify_destination(&destination, backup_source)
                    .map_err(|e| e.to_string())?;
                file.persist(&destination)
                    .map_err(|e| e.error.to_string())?;
            }
            snapshot.status = "completed".into();
            snapshot.percent = 100;
            let name = destination
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            snapshot.log.push(format!("wrote {name}"));
        }
        Ok(())
    }
}

fn stage_backup(
    path: &Path,
    body: &str,
    backup_source: Option<&str>,
    compress: bool,
) -> io::Result<StagedOutput> {
    let (destination, permissions) = backup_destination(path, backup_source)?;
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    if compress {
        let mut gzip =
            flate2::write::GzEncoder::new(file.as_file_mut(), flate2::Compression::default());
        gzip.write_all(body.as_bytes())?;
        gzip.finish()?;
    } else {
        file.write_all(body.as_bytes())?;
    }
    let create_only = permissions.is_none();
    if let Some(permissions) = permissions {
        file.as_file().set_permissions(permissions)?;
    }

    Ok(StagedOutput {
        destination,
        file,
        create_only,
    })
}

fn backup_destination(
    path: &Path,
    backup_source: Option<&str>,
) -> io::Result<(PathBuf, Option<std::fs::Permissions>)> {
    // A save to an existing link still targets its file. Check write access
    // before staging: rename alone only requires access to the directory.
    let mut destination = path.to_owned();
    let permissions = match std::fs::symlink_metadata(path) {
        Ok(_) => {
            destination = path.canonicalize()?;
            let metadata = std::fs::metadata(&destination)?;
            if !metadata.is_file() || metadata.permissions().readonly() {
                return Err(io::Error::other("Choose a writable file for this job."));
            }
            backup::verify_destination(&destination, backup_source)?;
            std::fs::OpenOptions::new().write(true).open(&destination)?;
            Some(metadata.permissions())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    Ok((destination, permissions))
}

/// Preserve the chosen filename including an explicit extension, like the desktop exporter.
pub(super) fn save_history_sql(path: &Path, body: &str) -> io::Result<()> {
    if path.extension().is_some() {
        save_new_file(path, body)
    } else {
        save_new_file(&path.with_extension("sql"), body)
    }
}

#[cfg(test)]
#[test]
fn history_export_appends_an_extension_but_never_replaces_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let stem = dir.path().join("查询");
    let file = stem.with_extension("sql");
    save_history_sql(&stem, "SELECT '测';\n").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "SELECT '测';\n");
    assert_eq!(
        save_history_sql(&file, "replacement").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "SELECT '测';\n");
    let explicit = dir.path().join("queries.txt");
    save_history_sql(&explicit, "SELECT 2;").unwrap();
    assert_eq!(std::fs::read_to_string(explicit).unwrap(), "SELECT 2;");
}

/// Results require a user-picked destination, and cannot replace an existing
/// file. Atomic no-clobber applies even if the path changes after selection.
pub(super) fn save_new_file(path: &Path, body: &str) -> io::Result<()> {
    save_new_bytes(path, body.as_bytes())
}

pub(super) fn save_new_bytes(path: &Path, body: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing save directory"))?;
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(body)?;
    staged
        .persist_noclobber(path)
        .map_err(|error| error.error)?;
    Ok(())
}

pub struct HostJobs {
    next: AtomicU64,
    states: Mutex<HashMap<u64, Arc<FileJob>>>,
}

impl HostJobs {
    pub fn new() -> Self {
        Self {
            next: AtomicU64::new(1),
            states: Mutex::default(),
        }
    }

    fn job(&self, id: u64) -> Option<Arc<FileJob>> {
        self.states
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&id)
            .cloned()
    }

    pub fn progress(&self, id: u64) -> Option<ProgressSnapshot> {
        Some(self.job(id)?.snapshot().clone())
    }

    pub fn stop(&self, id: u64) -> Result<(), String> {
        self.job(id).ok_or_else(|| format!("no job {id}"))?.stop();
        Ok(())
    }

    fn spawn_file_job(
        &self,
        name: &'static str,
        first_log: String,
        run: impl FnOnce(&Arc<FileJob>) -> Result<(), String> + Send + 'static,
    ) -> u64 {
        let (id, job) = self.begin_file_job(first_log);
        let worker = Arc::clone(&job);
        let thread = std::thread::Builder::new()
            .name(format!("datazen-{name}"))
            .spawn(move || {
                if let Err(error) = run(&worker) {
                    worker.fail(error);
                }
            });
        if let Err(error) = thread {
            job.fail(format!("the {name} thread did not start: {error}"));
        }
        id
    }

    pub(crate) fn begin_file_job(&self, first_log: String) -> (u64, Arc<FileJob>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let job = Arc::new(FileJob(
            Mutex::new(ProgressSnapshot {
                job: id,
                status: "running".into(),
                percent: 0,
                log: vec![first_log],
                backup_progress: None,
            }),
            CancelToken::new(),
        ));
        self.states
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, Arc::clone(&job));
        (id, job)
    }

    pub fn spawn_backup(
        &self,
        registry: Arc<DriverRegistry>,
        mut config: ConnectionConfig,
        database: String,
        expected_identity: String,
        path: PathBuf,
        compress: bool,
        options: datazen_driver_api::BackupDumpOptions,
    ) -> u64 {
        // Both entry points reopen the source. Even a writable profile must
        // leave the database and its journal mode untouched during a dump.
        config.read_only = true;
        let first_log = format!("backup {}", config.name);
        self.spawn_file_job("backup", first_log, move |job| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("the backup runtime did not start: {error}"))?;
            let dump = runtime.block_on(async {
                let driver = registry
                    .get(&config.database_type)
                    .await
                    .ok_or_else(|| format!("no driver for '{}'", config.database_type))?;
                let handle = driver.connect(&config).await.map_err(|e| e.to_string())?;
                let result = async {
                    job.progress(30, "connected".into())?;
                    let identity =
                        backup::source_identity(driver.as_ref(), &handle, &database).await?;
                    if identity != expected_identity {
                        return Err(backup::SOURCE_CHANGED.into());
                    }
                    driver
                        .dump_database_with_progress(
                            &handle,
                            &database,
                            &options,
                            &mut |progress| {
                                job.report_backup_progress(progress);
                            },
                        )
                        .await
                        .map_err(|error| error.to_string())
                }
                .await;
                let closed = driver.disconnect(handle).await;
                let dump = result?;
                closed.map_err(|e| e.to_string())?;
                Ok::<_, String>(dump)
            })?;
            if job.cancel_token().is_cancelled() {
                return Ok(());
            }
            let source = Some(expected_identity.as_str());
            let staged = stage_backup(&path, &dump, source, compress).map_err(|e| e.to_string())?;
            job.publish(staged, source)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> FileJob {
        FileJob(
            Mutex::new(ProgressSnapshot {
                job: 1,
                status: "running".into(),
                percent: 70,
                log: vec!["read".into()],
                backup_progress: None,
            }),
            CancelToken::new(),
        )
    }

    fn export_stage(dir: &Path, body: &str) -> NamedTempFile {
        let mut staged = NamedTempFile::new_in(dir).unwrap();
        staged.write_all(body.as_bytes()).unwrap();
        staged
    }

    #[cfg(unix)]
    #[test]
    fn overwriting_a_picked_link_respects_its_destination_and_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        std::fs::write(&source, "source identity fixture").unwrap();
        let backup_source = datazen_driver_bundle::file::identity(&source).unwrap();
        let target = dir.path().join("target");
        let link = dir.path().join("picked");
        std::fs::write(&target, "original").unwrap();
        symlink(&target, &link).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();
        let backup = || stage_backup(&link, "saved", Some(&backup_source), false);
        assert!(backup().is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original");

        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
        running()
            .publish(backup().unwrap(), Some(&backup_source))
            .unwrap();
        assert!(link.is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "saved");
        assert_eq!(
            target.metadata().unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[test]
    fn new_sqlite_backup_never_overwrites_an_entry_that_appears_before_publish() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("live.db");
        let chosen = dir.path().join("new.sql");
        std::fs::write(&source, "source file identity fixture").unwrap();
        let identity = datazen_driver_bundle::file::identity(&source).unwrap();
        let staged = stage_backup(&chosen, "dump", Some(&identity), false).unwrap();
        std::fs::write(&chosen, "an intervening file").unwrap();

        assert!(running().publish(staged, Some(&identity)).is_err());
        assert_eq!(
            std::fs::read_to_string(&chosen).unwrap(),
            "an intervening file"
        );
    }

    #[test]
    fn existing_sqlite_backup_rechecks_aliases_before_publish() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("live.db");
        let chosen = dir.path().join("old.sql");
        std::fs::write(&source, "source file identity fixture").unwrap();
        std::fs::write(&chosen, "a previous dump").unwrap();
        let identity = datazen_driver_bundle::file::identity(&source).unwrap();
        let staged = stage_backup(&chosen, "dump", Some(&identity), false).unwrap();
        std::fs::remove_file(&chosen).unwrap();
        std::fs::hard_link(&source, &chosen).unwrap();

        let error = running().publish(staged, Some(&identity)).unwrap_err();
        assert!(error.contains("different from the SQLite source"));
        assert_eq!(
            std::fs::read_to_string(&source).unwrap(),
            "source file identity fixture"
        );
        assert_eq!(
            std::fs::read_to_string(&chosen).unwrap(),
            "source file identity fixture"
        );
    }

    #[test]
    fn stopping_before_or_after_publication_preserves_the_winning_result() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chosen.csv");
        std::fs::write(&file, "original").unwrap();

        let stopped = running();
        let staged = export_stage(dir.path(), "discarded");
        stopped.stop();
        stopped.publish_export(&file, staged).unwrap();
        stopped.fail("late failure".into());
        assert_eq!(stopped.snapshot().status, "stopped");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        let completed = running();
        let new_output = dir.path().join("new.csv");
        completed
            .publish_export(&new_output, export_stage(dir.path(), "published"))
            .unwrap();
        completed.stop();
        assert_eq!(completed.snapshot().status, "completed");
        assert_eq!(std::fs::read_to_string(new_output).unwrap(), "published");
    }

    #[test]
    fn settings_export_never_replaces_or_leaks_staging_after_a_late_collision() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("picked.csv");
        let staged = export_stage(dir.path(), "the new content");
        std::fs::write(&chosen, "the existing content").unwrap();

        assert_eq!(
            running().publish_export(&chosen, staged),
            Err(DESTINATION_EXISTS.into())
        );
        assert_eq!(
            std::fs::read_to_string(chosen).unwrap(),
            "the existing content"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
