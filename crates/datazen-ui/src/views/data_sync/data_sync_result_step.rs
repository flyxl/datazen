//! T247: `windows/data-sync/DataSyncResultStep.tsx` ported to Rune.
//!
//! Last step of the Data Sync wizard: the outcome of the execution and
//! the comparison that follows it. The outcome derivation is React's own
//! chain — `lastExecutionResult?.outcome ?? (rolledBack ? 'rolled_back' :
//! 'committed')` — with the amber/green verdict line (the reason text or
//! its pack word, the skipped-conflicts aside, and the re-compare button)
//! above the compare summary strip.
//!
//! ## What maps where
//!
//! | React | here |
//! |---|---|
//! | Native execution result | the authoritative ApplyResult |
//! | the amber/green class split | the verdict color: warning fg vs the kit success/accent |
//!
//! ## Keys
//!
//! | part | key |
//! |---|---|
//! | root (React test id) | `data-sync-result` |
//! | verdict row (React test id) | `data-sync-execute-done` |
//! | verdict span (internal) | `…-verdict` |
//! | re-compare button (React test id) | `data-sync-re-compare` |
//! | the compare summary | `CompareSummary`'s own keys |
//!
//! ## Deviations
//!
//! * `text-amber-700 dark:text-amber-400` vs `text-green-700
//!   dark:text-green-400` — the kit warning vs the crate's green mapping
//!   for success text (the job-status panel's committed green
//!   precedent) — no new color literals.
//! * `flex-wrap` — the verdict row is a wrapping row with the gaps React
//!   names; Rune rows do not wrap, so the gaps carry the layout (the
//!   960pt minimum still fits the row).

use crate::ui::prelude::*;

use crate::views::data_sync::compare_summary::CompareSummary;
use crate::views::data_sync::mapping_view::CompareSummaryStats;

pub use datazen_ui_api::native_data_sync::ApplyResult as DataSyncExecutionResult;
pub use datazen_ui_api::DataSyncExecutionOutcome;

/// The step builder. `S` is the host state that owns the report and the
/// explain/re-compare actions.
pub struct DataSyncResultStep<S: 'static> {
    outcome: DataSyncExecutionOutcome,
    cancelled_rollback: bool,
    stats: CompareSummaryStats,
    explain_loading: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for DataSyncResultStep<S> {
        /// `onCopyReport` — passed to the compare summary.
        on_copy_report(&mut S);
        /// `onCopyReport` for native hosts that need the event transaction to
        /// write the clipboard.
        on_copy_report_tx(&mut S, &mut Tx);
        /// `onExplainDiff` — passed to the compare summary.
        on_explain_diff(&mut S);
        /// `onReCompare`.
        on_re_compare(&mut S);
        /// `onReCompare` for native hosts that need to restore focus after the
        /// wizard step changes.
        on_re_compare_tx(&mut S, &mut Tx);
    }
}

impl<S: 'static> DataSyncResultStep<S> {
    pub fn new(
        result: Option<&DataSyncExecutionResult>,
        stats: CompareSummaryStats,
    ) -> Self {
        let outcome = result.map_or(DataSyncExecutionOutcome::NotStarted, |result| result.outcome);
        let cancelled_rollback = outcome == DataSyncExecutionOutcome::RolledBack
            && result
                .and_then(|result| result.job.as_ref())
                .is_some_and(|job| job.state == datazen_ui_api::JobState::Cancelled);
        Self {
            outcome,
            cancelled_rollback,
            stats,
            explain_loading: false,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        /// `explainLoading` — the explain button's loading gate.
        pub explain_loading: bool;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        // Only a confirmed commit earns the successful verdict colour.
        let verdict_color = if self.outcome == DataSyncExecutionOutcome::Committed {
            k.c.success.fg
        } else {
            k.c.warning.fg
        };
        let verdict_text = match self.outcome {
            DataSyncExecutionOutcome::NotStarted => t("migration.verdict.notExecuted"),
            DataSyncExecutionOutcome::Unknown => t("sync.executionUnknown"),
            DataSyncExecutionOutcome::PartiallyApplied => t("migration.verdict.partial"),
            DataSyncExecutionOutcome::RolledBack if self.cancelled_rollback => {
                "Data Sync apply job was cancelled."
            }
            DataSyncExecutionOutcome::RolledBack => t("sync.rolledBack"),
            DataSyncExecutionOutcome::Committed => t("sync.executeDone"),
        };
        let mut verdict = crate::ui::layout::aligned_row("data-sync-execute-done", 12.0)
            .role("status")
            .child(
                styled_text(verdict_text, k.ty.text_small, verdict_color)
                    .key("data-sync-execute-done-verdict"),
            )
            .wrap();
        if let Some(callback) = self.callbacks.on_re_compare_tx.clone() {
            let label = t("sync.reCompare");
            verdict = verdict.child(
                Button::new(label)
                    .label_with(move |_, ink| {
                        styled_text(label, crate::ui::typography::SMALL_SEMIBOLD, ink)
                    })
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut S, tx: &mut Tx| callback(s, tx))
                    .build_keyed(&k, "data-sync-re-compare")
                    .h(28.0),
            );
        } else if let Some(callback) = self.callbacks.on_re_compare.clone() {
            let label = t("sync.reCompare");
            verdict = verdict.child(
                Button::new(label)
                    .label_with(move |_, ink| {
                        styled_text(label, crate::ui::typography::SMALL_SEMIBOLD, ink)
                    })
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut S| callback(s))
                    .build_keyed(&k, "data-sync-re-compare")
                    .h(28.0),
            );
        }

        let mut summary = CompareSummary::<S>::new(self.stats);
        if let Some(callback) = self.callbacks.on_copy_report_tx.clone() {
            summary = summary.on_copy_report_tx(move |s: &mut S, tx: &mut Tx| callback(s, tx));
        } else if let Some(callback) = self.callbacks.on_copy_report.clone() {
            summary = summary.on_copy_report(move |s| callback(s));
        }
        if let Some(callback) = self.callbacks.on_explain_diff.clone() {
            summary = summary.on_explain_diff(move |s| callback(s));
        }
        summary = summary.explain_loading(self.explain_loading);

        crate::ui::layout::stack("data-sync-result", 16.0)
            .framed(k, 8.0, k.c.surface_weak)
            .px(25.0)
            .py(25.0)
            .child(verdict)
            .child(summary.build(dark))
    }
}
