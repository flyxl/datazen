//! Durable Data Sync recovery state: selected receipt version, read-back and
//! controlled action feedback, separate from the regular comparison editor.
use super::{record_terminal_job, FormalSync, RequestKind};
use crate::{i18n::t, native_transfer_state::MigrationStep, state_def::AppState};
use datazen_ui_api::native_data_sync::{
    ApplyJobReceipt, JobRecoveryVerdict, RecoveryEndpoint, RecoveryEvidence, Request,
};

impl FormalSync {
    pub(crate) fn verifying_recovery_job(&self) -> Option<&str> {
        match self.pending.as_ref() {
            Some(RequestKind::VerifyRecovery { job_id, .. }) => Some(job_id),
            _ => None,
        }
    }
}

impl AppState {
    pub(crate) fn verify_formal_sync_recovery(
        &mut self,
        job_id: String,
        state_version: Option<u64>,
    ) {
        if !self.desktop.supports_native_data_sync() {
            return;
        }
        let focus = format!("data-sync-verify-recovery-{job_id}");
        if self.native_transfer.formal_sync.busy() {
            self.native_transfer.formal_sync.show_error(
                "Wait for the current Data Sync operation to finish.".into(),
                focus,
            );
            return;
        }
        let current = self.native_transfer.sync_jobs.iter().any(|job| {
            job.id == job_id
                && job.state_version == state_version
                && job.recovery_verdict == Some(JobRecoveryVerdict::PendingVerification)
        });
        let Some(state_version) = state_version.filter(|_| current) else {
            self.native_transfer.formal_sync.show_error(
                "The Data Sync recovery candidate is unavailable or has changed.".into(),
                focus,
            );
            return;
        };
        let selected = self.native_sync_catalogs().map(|(source, target)| {
            (
                RecoveryEndpoint::from(source),
                RecoveryEndpoint::from(target),
            )
        });
        let Some((source, target)) = selected else {
            self.native_transfer
                .formal_sync
                .show_error(t("migrationJob.recoverySelectEndpoints").to_owned(), focus);
            return;
        };
        self.request_formal_sync(Request::VerifyRecovery {
            job_id,
            state_version,
            source,
            target,
        });
    }

    pub(crate) fn read_formal_sync_jobs(&mut self, result: Result<Vec<ApplyJobReceipt>, String>) {
        let native = &mut self.native_transfer;
        match result {
            Ok(mut jobs) => {
                // The child worker processes catalog / job requests serially.
                // Adopt its authoritative recent order, but never replace a
                // newer known verification version with an older receipt.
                for job in &mut jobs {
                    if let Some(newer) = native
                        .sync_jobs
                        .iter_mut()
                        .find(|old| old.id == job.id && old.state_version > job.state_version)
                    {
                        std::mem::swap(job, newer);
                    }
                }
                jobs.truncate(5);
                native.sync_jobs = jobs;
                native.sync_jobs_error = None;
            }
            Err(error) => native.sync_jobs_error = Some(error),
        }
    }
}

pub(super) fn finish(
    form: &mut FormalSync,
    jobs: &mut Vec<ApplyJobReceipt>,
    step: &mut MigrationStep,
    job: ApplyJobReceipt,
    request: RequestKind,
) {
    let RequestKind::VerifyRecovery {
        job_id,
        state_version,
    } = request
    else {
        return;
    };
    if job.id == job_id
        && job
            .state_version
            .is_some_and(|version| version > state_version)
        && job.recovery_verdict == Some(JobRecoveryVerdict::RequireManualReview)
    {
        record_terminal_job(jobs, &job);
        // Recovery verifies endpoints, not old row effects. Retire
        // any existing review and require a new comparison.
        form.retire_comparison();
        if matches!(
            *step,
            MigrationStep::Compare | MigrationStep::Preview | MigrationStep::Result
        ) {
            *step = MigrationStep::Objects;
        }
        form.recovery_notice = job.recovery_evidence == Some(RecoveryEvidence::ScopeReauthorized);
        if !form.recovery_notice {
            let focus = if *step == MigrationStep::Objects {
                "native-sync-compare"
            } else {
                "data-sync-next"
            };
            form.show_error(
                "Data Sync recovery verification is unavailable. Compare current data before applying anything.".into(),
                focus,
            );
        }
    } else {
        form.show_error(
            "The Data Sync recovery candidate is unavailable or has changed.".into(),
            format!("data-sync-verify-recovery-{job_id}"),
        );
    }
}
