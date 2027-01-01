//! Bridge the interactive Settings job to the shared streaming export use case.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use datazen::export::{DataFormat, ExportError, TableDataSource, TableExportInput};

use crate::jobs::{FileJob, DESTINATION_EXISTS};

use super::{
    live_table_targets::TableTarget, sql_jobs::Worker, table_export::Source, HostJob, LiveAdapter,
    LiveSession, QueuedSqlAdmission, QueuedSqlOwner,
};

const UNAVAILABLE: &str = "The table export worker is unavailable.";
const STALE: &str = "The source table or connection changed; nothing was written.";
const WRITE_FAILED: &str = "Could not write the selected export destination.";

impl LiveAdapter {
    pub(super) fn start_settings_table_export(
        &mut self,
        table: &str,
        format: &str,
        range: &str,
        picked: Option<&str>,
    ) -> Result<u64, String> {
        let (owner, target) = {
            let session = self.session.lock().map_err(|_| UNAVAILABLE)?;
            let owner = QueuedSqlAdmission::snapshot(&session)
                .ok_or("Open a SQL connection before exporting.")?;
            (owner, session.table_targets.resolve(table)?)
        };
        let path = match picked {
            Some(path) if Path::new(path).is_absolute() => path.into(),
            Some(_) => return Err("Choose an absolute export destination.".into()),
            None => {
                let table = table.replace(['/', '\\'], "-");
                let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
                self.data_dir
                    .join("exports")
                    .join(format!("export-{table}-{stamp}.{format}"))
            }
        };
        let jobs = self.jobs.get_mut().map_err(|_| UNAVAILABLE)?;
        let (id, job) = self
            .host_jobs
            .begin_file_job(format!("export {table} as {format}"));
        let work = Work {
            owner,
            target,
            table: table.into(),
            path,
            range: range.trim().into(),
            format: format.into(),
        };
        let worker_job = Arc::clone(&job);
        if jobs
            .send(HostJob::SqlCommand(Box::new(move |worker| match worker {
                Worker::Unavailable => worker_job.fail(UNAVAILABLE.into()),
                Worker::Ready(runtime, live) => {
                    let live = Arc::clone(live);
                    runtime.spawn(async move {
                        if let Err(error) = work.write(&live, &worker_job).await {
                            worker_job.fail(error);
                        }
                    });
                }
            })))
            .is_err()
        {
            job.fail(UNAVAILABLE.into());
        }
        Ok(id)
    }
}

struct Work {
    owner: QueuedSqlOwner,
    target: TableTarget,
    table: String,
    path: PathBuf,
    range: String,
    format: String,
}

impl Work {
    fn current<'a>(
        &self,
        live: &'a Mutex<LiveSession>,
    ) -> Result<MutexGuard<'a, LiveSession>, String> {
        let session = live.lock().map_err(|_| UNAVAILABLE)?;
        if QueuedSqlAdmission::snapshot(&session).as_ref() != Some(&self.owner)
            || session.table_targets.resolve(&self.table).as_ref() != Ok(&self.target)
        {
            return Err(STALE.into());
        }
        Ok(session)
    }

    async fn write(self, live: &Mutex<LiveSession>, job: &FileJob) -> Result<(), String> {
        job.progress(10, "connected".into())?;
        if !self.range.is_empty() && self.range != "all" {
            return Err(format!(
                "the native host exports the whole table; '{}' is not a range it can serve",
                self.range
            ));
        }
        let data_format = match self.format.as_str() {
            "csv" => DataFormat::Csv,
            "json" => DataFormat::Json,
            format => {
                return Err(format!(
                    "the native host exports csv and json; '{format}' is not wired"
                ));
            }
        };
        let (driver, handle) = {
            let session = self.current(live)?;
            (
                session.driver.clone().ok_or(STALE)?,
                session.handle.clone().ok_or(STALE)?,
            )
        };
        let table = TableExportInput {
            table_name: self.table.clone(),
            schema: None,
            columns: Vec::new(),
            ddl: None,
            primary_key: None,
            source: TableDataSource::quoted_table(&self.table, driver.as_ref()),
        };
        let staged = Source::new(driver, handle, job.cancel_token().clone())
            .stage_table(
                self.target.clone(),
                table,
                data_format,
                &self.path,
                None,
                true,
            )
            .await
            .map_err(|error| match error {
                ExportError::Io(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    DESTINATION_EXISTS
                }
                ExportError::Io(_) => WRITE_FAILED,
                _ => "Could not export the selected table.",
            })?;
        job.progress(50, format!("{} rows read", staged.rows))?;
        self.publish(live, job, staged.file)
    }

    fn publish(
        &self,
        live: &Mutex<LiveSession>,
        job: &FileJob,
        file: tempfile::NamedTempFile,
    ) -> Result<(), String> {
        // Keep the matching attachment locked across the atomic publication;
        // Stop shares the completion lock in FileJob. No SQL runs under either lock.
        let _attachment = self.current(live)?;
        job.publish_export(&self.path, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::tests::opened_sqlite_adapter;
    use datazen_driver_api::{TableInfo, TableType};
    use datazen_ui_api::ports::ExportPort;

    fn work(adapter: &LiveAdapter, path: &Path) -> Work {
        let session = adapter.session.lock().unwrap();
        Work {
            owner: QueuedSqlAdmission::snapshot(&session).unwrap(),
            target: session.table_targets.resolve("users").unwrap(),
            table: "users".into(),
            path: path.to_owned(),
            range: "all".into(),
            format: "csv".into(),
        }
    }

    #[test]
    fn late_publication_refuses_a_successor_session_or_ambiguous_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let adapter = opened_sqlite_adapter(dir.path(), "live.db", true);
        let output = dir.path().join("picked.csv");
        let (_, job) = adapter.host_jobs.begin_file_job("fixture".into());
        let export = work(&adapter, &output);
        assert!(export.current(&adapter.session).is_ok());

        adapter.session.lock().unwrap().generation += 1;
        let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let staged = file.path().to_owned();
        assert_eq!(
            export.publish(&adapter.session, &job, file),
            Err(STALE.into())
        );
        assert!(!output.exists() && !staged.exists());

        let export = work(&adapter, &output);
        let other = TableInfo {
            name: "users".into(),
            schema: Some("other".into()),
            table_type: TableType::Table,
            row_count: None,
        };
        adapter
            .session
            .lock()
            .unwrap()
            .table_targets
            .remember("other", &other);
        let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let staged = file.path().to_owned();
        assert_eq!(
            export.publish(&adapter.session, &job, file),
            Err(STALE.into())
        );
        assert!(!output.exists() && !staged.exists());
    }

    #[test]
    fn real_sqlite_read_failure_never_publishes_partial_file_or_leaves_staging() {
        let dir = tempfile::tempdir().unwrap();
        let mut adapter = opened_sqlite_adapter(dir.path(), "live.db", true);
        let source = dir.path().join("live.db");
        rusqlite::Connection::open(&source)
            .unwrap()
            .execute_batch("DROP TABLE users")
            .unwrap();
        let before = std::fs::read(source).unwrap();
        let out = tempfile::tempdir().unwrap();
        let path = out.path().join("nothing.csv");
        let id = adapter
            .start_export("users", "csv", "all", path.to_str())
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let snapshot = adapter.host_jobs.progress(id).unwrap();
            if snapshot.status != "running" {
                assert_eq!(snapshot.status, "failed", "{:?}", snapshot.log);
                assert!(snapshot
                    .log
                    .iter()
                    .any(|line| line == "Could not export the selected table."));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "export still running");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
        assert_eq!(std::fs::read(dir.path().join("live.db")).unwrap(), before);
    }
}
