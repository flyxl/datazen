use super::{backup_destination, FileJob, HostJobs, StagedOutput};
use datazen::{
    backup::{backup_to_path, BackupEvents, BackupOutputBinder, BackupOutputGuard},
    execution::{
        application::{BackupOutputBinding, RuntimeConnectionUseCases},
        target::ExecutionTarget,
        BackupOutput, SessionHandle,
    },
    shared::{context::RequestContext, error::ApiError},
};
use datazen_driver_api::{BackupDumpOptions, DumpPhase, DumpProgress};
use datazen_ui_api::{BackupProgress, BackupProgressPhase};
use std::{path::PathBuf, sync::Arc};
use tempfile::{NamedTempFile, TempPath};

pub(crate) struct ServerBackup {
    pub runtime: Arc<RuntimeConnectionUseCases>,
    pub profiles: Arc<crate::backend::HostProfiles>,
    pub target: ExecutionTarget,
    pub revision: u64,
    pub destination: PathBuf,
    pub compress: bool,
    pub options: BackupDumpOptions,
}

impl HostJobs {
    pub(crate) fn spawn_server_backup(&self, request: ServerBackup) -> u64 {
        self.spawn_file_job("backup", "Preparing database backup".into(), move |job| {
            request.run(job)
        })
    }
}

impl ServerBackup {
    fn run(self, job: &Arc<FileJob>) -> Result<(), String> {
        let (destination, permissions) = backup_destination(&self.destination, None)
            .map_err(|_| "Choose a writable destination for this backup.")?;
        let parent = destination.parent().ok_or("Choose a backup directory.")?;
        let staging = tempfile::tempdir_in(parent)
            .map_err(|_| "Could not create a temporary backup file.")?;
        let output = staging.path().join("backup");
        let create_only = permissions.is_none();
        let host_runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "Could not start the backup worker.")?;
        let binder = Arc::new(Bindings {
            runtime: self.runtime.clone(),
            profiles: self.profiles,
            revision: self.revision,
        });
        host_runtime
            .block_on(backup_to_path(
                self.runtime,
                binder,
                crate::host_request_context(),
                self.target,
                self.options,
                &output,
                self.compress,
                Some(Arc::new(Progress(job.clone()))),
                &job.1,
            ))
            .map_err(|_| {
                "Could not back up the selected database. Check the source and try again."
            })?;
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&output)
            .map_err(|_| "Could not finalize the backup file.")?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)
                .map_err(|_| "Could not preserve the destination permissions.")?;
        }
        let path =
            TempPath::try_from_path(output).map_err(|_| "Could not finalize the backup file.")?;
        job.publish(
            StagedOutput {
                destination,
                file: NamedTempFile::from_parts(file, path),
                create_only,
            },
            None,
        )
    }
}

struct Bindings {
    runtime: Arc<RuntimeConnectionUseCases>,
    profiles: Arc<crate::backend::HostProfiles>,
    revision: u64,
}

#[async_trait::async_trait]
impl BackupOutputBinder for Bindings {
    async fn bind(
        &self,
        ctx: &RequestContext,
        handle: &SessionHandle,
        target: &ExecutionTarget,
        callback: BackupOutput,
    ) -> Result<Box<dyn BackupOutputGuard>, ApiError> {
        if self.profiles.revision_of(target.connection_id.as_str()) != self.revision {
            return Err(ApiError::new(
                datazen::shared::error::ApiErrorCode::ContextConflict,
                "The selected backup connection changed.",
            ));
        }
        let output = self
            .runtime
            .bind_backup_output(ctx, handle, target, callback)
            .await?;
        Ok(Box::new(Guard { _binding: output }))
    }
}

struct Guard {
    _binding: BackupOutputBinding,
}
impl BackupOutputGuard for Guard {}

struct Progress(Arc<FileJob>);
impl BackupEvents for Progress {
    fn backup_progress(&self, progress: DumpProgress) {
        self.0.report_backup_progress(progress);
    }

    fn restore_progress(&self, _: DumpProgress) {}
}

impl FileJob {
    pub(super) fn report_backup_progress(&self, progress: DumpProgress) {
        let (phase, percent) = match progress.phase {
            DumpPhase::Object => (
                BackupProgressPhase::Object,
                progress
                    .current
                    .saturating_mul(90)
                    .checked_div(progress.total)
                    .unwrap_or(0)
                    .min(90),
            ),
            DumpPhase::Writing => (BackupProgressPhase::Writing, 95),
            // The core finishes its staging file before the host publishes it.
            DumpPhase::Done => return,
        };
        let mut snapshot = self.snapshot();
        if snapshot.status == "running" {
            snapshot.percent = percent;
            snapshot.backup_progress = Some(BackupProgress {
                current: u64::from(progress.current),
                total: u64::from(progress.total),
                object_name: progress.object_name,
                phase,
            });
            snapshot.log.push(format!(
                "Backed up {} of {} objects",
                progress.current, progress.total
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen::jobs::CancelToken;
    use datazen_ui_api::ProgressSnapshot;
    use std::sync::Mutex;

    #[test]
    fn reports_driver_object_and_defers_done_until_publication() {
        let job = Arc::new(FileJob(
            Mutex::new(ProgressSnapshot {
                job: 1,
                status: "running".into(),
                percent: 0,
                log: Vec::new(),
                backup_progress: None,
            }),
            CancelToken::new(),
        ));
        let sink = Progress(job.clone());
        let event = DumpProgress {
            current: 1,
            total: 2,
            object_name: "customers".into(),
            phase: DumpPhase::Object,
        };
        sink.backup_progress(event.clone());
        assert_eq!(job.snapshot().percent, 45);
        assert_eq!(
            job.snapshot().backup_progress,
            Some(BackupProgress {
                current: 1,
                total: 2,
                object_name: "customers".into(),
                phase: BackupProgressPhase::Object,
            })
        );

        sink.backup_progress(DumpProgress {
            phase: DumpPhase::Writing,
            ..event.clone()
        });
        assert_eq!(job.snapshot().percent, 95);
        sink.backup_progress(DumpProgress {
            phase: DumpPhase::Done,
            ..event
        });
        assert_eq!(job.snapshot().status, "running");
        assert_eq!(job.snapshot().percent, 95);
    }
}
