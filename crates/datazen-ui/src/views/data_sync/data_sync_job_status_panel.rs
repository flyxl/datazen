//! T148: `windows/data-sync/DataSyncJobStatusPanel.tsx` ported to Rune.
//!
//! The status strip the Data Sync window mounts above its wizard: the
//! pending-verification banner, the hydration-error banner, the
//! not-executed banner, and the durable job history list with the
//! verify-recovery and cancel buttons per job.
//!
//! ## React source facts preserved
//!
//! * The four blocks are **independent**: each renders on its own truthiness
//!   (count > 0, error present, jobs non-empty), so any subset can appear.
//! * The history list shows **at most the first 5 jobs** (`slice(0, 5)`),
//!   scrolls at `max-h-24` (96pt), and drops entirely when the vector is
//!   empty — React's `durableJobs.length ? … : null`.
//! * The per-row state label prefers the recovery verdict: `notExecuted`
//!   renders `migrationJob.notExecutedJob`, `pendingVerification` renders
//!   `migrationJob.pendingVerificationHint`, anything else (no recovery, or
//!   the other three verdicts) falls through to the raw wire job state.
//! * The native Host resolves the first committed domain counter (including
//!   zero), falling back to the progress count. This panel borrows that
//!   authoritative receipt and preserves a missing count.
//! * The verify-recovery button mounts only when the verdict is
//!   `pendingVerification`; the cancel button mounts only while the job is
//!   `queued` or `running`. Disabled states and label swaps mirror the
//!   React ternaries exactly.
//!
//! ## Keys
//!
//! React gives the history list a `data-testid` and each button a
//! `data-testid` with the job id embedded; the banners, the rows and the
//! three spans per row carry no test id, so they take internal names
//! (the convention of this crate, see T074):
//!
//! | part | key |
//! |---|---|
//! | root (renders nothing itself) | `data-sync-job-status-panel` |
//! | pending-verification banner | `data-sync-pending-hint` |
//! | hydration-error banner | `data-sync-hydration-error` |
//! | not-executed banner | `data-sync-not-executed-hint` |
//! | history list (React test id) | `data-sync-job-history` |
//! | job row | `data-sync-durable-job-<jobId>` |
//! | kind span | `…-kind` |
//! | state span | `…-state` |
//! | committed span | `…-committed` |
//! | verify-recovery button (React test id) | `data-sync-verify-recovery-<jobId>` |
//! | cancel button (React test id) | `data-sync-cancel-job-<jobId>` |
//!
//! ## Documented deviations from React
//!
//! * **`text-amber-400` renders as the kit warning foreground.** The crate
//!   maps amber hints onto `k.c.warning.fg` (same choice as T073's
//!   cancel-requested note); no new color literal is introduced.
//! * **`max-h-24 overflow-auto` becomes a 96pt max height with a vertical
//!   scroll viewport.** React's `overflow-auto` is two-axes, but the list's
//!   content can only grow vertically, so a y-only viewport is the same
//!   rendered behaviour.
//! * Receipt counters keep their exact native `u64` values; an absent count is
//!   rendered as a dash, distinct from a confirmed zero. No JavaScript-number
//!   conversion is needed in the native receipt path.
//! * **A disabled button carries no press handler at all**, per the
//!   `El::disabled` contract (same as T073): while the press stays off, the
//!   guard is the disabled flag itself.
//! * **The hydration-error banner treats an empty string as falsy.** React's
//!   `hydrationError ? … : null` hides an empty string along with `null`;
//!   the Rust model filters both the same way (the count banners and the
//!   job list are numeric/length truthiness, which a `usize > 0` /
//!   `!is_empty()` check mirrors exactly).
//! * **The row retains the horizontal `justify_between` order.** Long state
//!   and exact receipt text can wrap within their cells at narrow window
//!   sizes, keeping both action buttons inside the scroll viewport.

// The Data Sync wizard mounts this panel with authoritative native job receipts.

use std::rc::Rc;

use crate::ui::prelude::*;
use rune::ScrollSpec;

use crate::components::migration::progress::CounterLabel;
use datazen_ui_api::native_data_sync::ApplyJobReceipt;

pub use datazen_ui_api::native_data_sync::JobRecoveryVerdict;

/// The per-row state label: the recovery verdict wins over the raw job
/// state for the two verdicts React names, everything else (including no
/// receipt) falls through to the wire state spelling.
pub fn durable_job_state_label(details: &ApplyJobReceipt) -> String {
    match details.recovery_verdict {
        Some(JobRecoveryVerdict::NotExecuted) => t("migrationJob.notExecutedJob").to_owned(),
        Some(JobRecoveryVerdict::PendingVerification) => {
            t("migrationJob.pendingVerificationHint").to_owned()
        }
        _ => details.state.as_str().to_owned(),
    }
}

/// Borrow the same receipt and control state the wizard owns. A live receipt
/// precedes the retained history, and the panel only renders the first five.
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

/// The status strip builder. `S` is the host state that owns the
/// verify-recovery and cancel actions.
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

    /// The selected exact job id and durable CAS version are the only input
    /// needed by the actual recovery action, which re-queries the receipt.
    pub fn on_verify_recovery(mut self, f: impl Fn(&mut S, String, Option<u64>) + 'static) -> Self {
        self.on_verify_recovery = Some(Rc::new(f));
        self
    }

    crate::ui::tx_callbacks! {
        /// React `onCancelJob(jobId)`.
        on_cancel_job(value: String)
        pub(crate) on_cancel_job_tx;
    }

    /// The strip: a column root (React returns a fragment; the column
    /// mounts nothing visible itself) with the three banners and the
    /// history list as children.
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
        // React's truthiness: a present-but-empty error string is falsy
        // and renders nothing, exactly like `null`.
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

    /// The history list: `max-h-24 overflow-auto border-b border-edge px-6
    /// py-2 text-xs text-fg-muted`, at most the first five jobs.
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

    /// One history row: `flex items-center justify-between gap-3 py-0.5`
    /// with the kind, the state label, the committed count, and at most
    /// the verify-recovery and cancel buttons.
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

    /// The verify-recovery button: only a `pendingVerification` verdict
    /// mounts it; disabled while this job's verify is in flight, with the
    /// label swapping to `migrationJob.verifyingRecovery`.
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

    /// The cancel button: only a `queued` or `running` job mounts it;
    /// disabled while a cancel was requested (backend flag or in-flight
    /// local cancel), with the label swapping to
    /// `migrationJob.cancellingJob`.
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

/// One banner: `border-b border-edge px-6 py-2 text-xs text-amber-400`,
/// wrapping like a CSS block.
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
