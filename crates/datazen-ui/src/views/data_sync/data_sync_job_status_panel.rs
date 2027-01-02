

use std::rc::Rc;

use crate::ui::prelude::*;
use rune::ScrollSpec;

use crate::components::migration::progress::CounterLabel;
use datazen_ui_api::native_data_sync::ApplyJobReceipt;

pub use datazen_ui_api::native_data_sync::JobRecoveryVerdict;

pub fn durable_job_state_label(details: &ApplyJobReceipt) -> String {
    match details.recovery_verdict {
        Some(JobRecoveryVerdict::NotExecuted) => t("migrationJob.notExecutedJob").to_owned(),
        Some(JobRecoveryVerdict::PendingVerification) => {
            t("migrationJob.pendingVerificationHint").to_owned()
        }
        _ => details.state.as_str().to_owned(),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DataSyncJobStatusPanelVm<'a> {
    pub pending_verification_count: usize,
    pub hydration_error: Option<&'a str>,
    pub not_executed_count: usize,
    pub active_job: Option<&'a ApplyJobReceipt>,
    pub durable_jobs: &'a [ApplyJobReceipt],
    pub verifying_recovery_job: Option<&'a str>,
    pub cancelling_durable_job: Option<&'a str>,
}

pub struct DataSyncJobStatusPanel<'a, S: 'static> {
    vm: DataSyncJobStatusPanelVm<'a>,
    on_verify_recovery: Option<Rc<dyn Fn(&mut S, String, Option<u64>)>>,
    on_cancel_job: Option<Rc<dyn Fn(&mut S, String, &mut Tx)>>,
}

impl<'a, S: 'static> DataSyncJobStatusPanel<'a, S> {
    pub fn new(vm: DataSyncJobStatusPanelVm<'a>) -> Self {
        Self {
            vm,
            on_verify_recovery: None,
            on_cancel_job: None,
        }
    }

    pub fn on_verify_recovery(mut self, f: impl Fn(&mut S, String, Option<u64>) + 'static) -> Self {
        self.on_verify_recovery = Some(Rc::new(f));
        self
    }

    crate::ui::tx_callbacks! {
        on_cancel_job(value: String)
        pub(crate) on_cancel_job_tx;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let vm = &self.vm;
        let mut root = col().key("data-sync-job-status-panel");
        root.push_if(vm.pending_verification_count > 0, || {
            banner(
                &k,
                "data-sync-pending-hint",
                t("migrationJob.pendingVerificationHint"),
            )
        });
        if let Some(error) = vm.hydration_error.filter(|e| !e.is_empty()) {
            root = root.child(banner(&k, "data-sync-hydration-error", error));
        }
        root.push_if(vm.not_executed_count > 0, || {
            banner(
                &k,
                "data-sync-not-executed-hint",
                t("migrationJob.notExecutedHint"),
            )
        });
        root.push_if(
            vm.active_job.is_some() || !vm.durable_jobs.is_empty(),
            || self.job_history(&k),
        );
        root
    }

    fn job_history(&self, k: &Kit) -> El {
        let mut history = layout::full_column("data-sync-job-history")
            .min_w(0.0)
            .max_h(96.0)
            .scroll(ScrollSpec::default())
            .px(24.0)
            .pt(8.0)
            .pb(9.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
        for details in self
            .vm
            .active_job
            .into_iter()
            .chain(self.vm.durable_jobs)
            .take(5)
        {
            history = history.child(self.job_row(k, details));
        }
        history
    }

    fn job_row(&self, k: &Kit, details: &ApplyJobReceipt) -> El {
        let base = format!("data-sync-durable-job-{}", details.id);
        let mut row_el = layout::flexible_row(base.clone())
            .items_center()
            .justify_between()
            .gap(12.0)
            .py(2.0)
            .child(
                k.muted_text(details.kind.clone(), crate::ui::typography::SMALL)
                    .key(format!("{base}-kind")),
            )
            .child(
                k.muted_text(
                    durable_job_state_label(details),
                    crate::ui::typography::SMALL,
                )
                .key(format!("{base}-state"))
                .min_w(0.0)
                .shrink()
                .wrap(),
            )
            .child(
                k.muted_text(
                    format!(
                        "{}: {}",
                        t("migration.verdict.committedRows"),
                        CounterLabel(details.committed)
                    ),
                    crate::ui::typography::SMALL,
                )
                .key(format!("{base}-committed"))
                .min_w(0.0)
                .shrink()
                .wrap_anywhere(),
            );
        row_el.extend_children(self.verify_recovery_button(k, details));
        row_el.extend_children(self.cancel_button(k, details));
        row_el
    }

    fn verify_recovery_button(&self, k: &Kit, details: &ApplyJobReceipt) -> Option<El> {
        if details.recovery_verdict != Some(JobRecoveryVerdict::PendingVerification) {
            return None;
        }
        let verifying = self.vm.verifying_recovery_job == Some(details.id.as_str());
        let label = if verifying {
            t("migrationJob.verifyingRecovery")
        } else {
            t("migrationJob.verifyRecovery")
        };
        let mut button = button::small(label, ButtonVariant::Ghost).disabled(verifying);
        if !verifying {
            if let Some(on_verify) = &self.on_verify_recovery {
                let id = details.id.clone();
                let version = details.state_version;
                let on_verify = on_verify.clone();
                button = button.on_press(move |s: &mut S| on_verify(s, id.clone(), version));
            }
        }
        Some(button.build_keyed(k, format!("data-sync-verify-recovery-{}", details.id)))
    }

    fn cancel_button(&self, k: &Kit, details: &ApplyJobReceipt) -> Option<El> {
        if !details.state.is_active() {
            return None;
        }
        let cancelling =
            details.cancel_requested || self.vm.cancelling_durable_job == Some(details.id.as_str());
        let label = if cancelling {
            t("migrationJob.cancellingJob")
        } else {
            t("migrationJob.cancelJob")
        };
        let mut button = button::small(label, ButtonVariant::Ghost).disabled(cancelling);
        if !cancelling {
            if let Some(on_cancel) = &self.on_cancel_job {
                let job_id = details.id.clone();
                let on_cancel = on_cancel.clone();
                button = button
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| on_cancel(s, job_id.clone(), tx));
            }
        }
        Some(button.build_keyed(k, format!("data-sync-cancel-job-{}", details.id)))
    }
}

fn banner(k: &Kit, key: &str, message: &str) -> El {
    layout::full_column(key)
        .px(24.0)
        .py(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(
            crate::ui::typography::warning_caption(k, message.to_owned())
                .key(format!("{key}-text"))
                .wrap(),
        )
}
