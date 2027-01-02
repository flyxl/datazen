
use std::{borrow::Cow, rc::Rc};

use crate::ui::prelude::*;

use crate::ui::badge::{Badge, BadgeTone};
use crate::ui::copyable::CopyableError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VerdictSeverity {
    Ok,
    #[default]
    Partial,
    Uncertain,
    Failed,
}

impl VerdictSeverity {
    crate::ui::choice_labels! {
        pub fn as_str;
        pub fn key;
        {
            Ok => ("ok", "migration.verdict.ok"),
            Partial => ("partial", "migration.verdict.partial"),
            Uncertain => ("uncertain", "migration.verdict.uncertain"),
            Failed => ("failed", "migration.verdict.failed"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CancelDisposition {
    #[default]
    None,
    NotStarted,
    RequestedInFlight,
    SettledPartially,
    SettledRolledBack,
    SettledCompleted,
    SettledUnknown,
}

impl CancelDisposition {
    crate::ui::choice_labels! {
        pub fn as_str;
        pub fn key;
        {
            None => ("none", "migration.cancel.none"),
            NotStarted => ("notStarted", "migration.cancel.notStarted"),
            RequestedInFlight => ("requestedInFlight", "migration.cancel.requestedInFlight"),
            SettledPartially => ("settledPartially", "migration.cancel.settledPartially"),
            SettledRolledBack => ("settledRolledBack", "migration.cancel.settledRolledBack"),
            SettledCompleted => ("settledCompleted", "migration.cancel.settledCompleted"),
            SettledUnknown => ("settledUnknown", "migration.cancel.settledUnknown"),
        }
    }
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum UncertaintyReason {
        #[default]
        None => "none",
        NoCheckpoint => "noCheckpoint",
        RecoveryRejected => "recoveryRejected",
        EffectOutcomeUnknown => "effectOutcomeUnknown",
        MissingEvidence => "missingEvidence",
        ManualReviewRequired => "manualReviewRequired",
    }
    pub fn as_str;
}

impl UncertaintyReason {
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::NoCheckpoint => Some("migration.uncertainty.noCheckpoint"),
            Self::RecoveryRejected => Some("migration.uncertainty.recoveryRejected"),
            Self::EffectOutcomeUnknown => Some("migration.uncertainty.effectOutcomeUnknown"),
            Self::MissingEvidence => Some("migration.uncertainty.missingEvidence"),
            Self::ManualReviewRequired => Some("migration.uncertainty.manualReviewRequired"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MigrationJobVerdict {
    pub severity: VerdictSeverity,
    pub cancel_disposition: CancelDisposition,
    pub completed: bool,
    pub verified_boundaries: u64,
    pub unverified_boundaries: u64,
    pub uncertainty: UncertaintyReason,
    pub requires_reconcile: bool,
}

pub type JobProgress = super::progress::Progress;

pub use datazen_ui_api::native_database_transfer::TransferJobCommitBoundary as CommitBoundary;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanInfo<'a> {
    pub plan_id: Option<Cow<'a, str>>,
    pub plan_digest: Option<Cow<'a, str>>,
    pub selection_revision: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct VerdictPanelVm<'a> {
    pub verdict: MigrationJobVerdict,
    pub progress: Option<JobProgress>,
    pub commit_boundaries: Cow<'a, [CommitBoundary]>,
    pub artifact_ids: Cow<'a, [String]>,
    pub cancel_requested: bool,
    pub cancel_acknowledged: bool,
    pub replayed: bool,
    pub recovery_verdict: Option<Cow<'a, str>>,
    pub recovery_reason: Option<Cow<'a, str>>,
    pub recovery_resume_through: Option<u64>,
    pub error: Option<Cow<'a, str>>,
    pub plan: Option<PlanInfo<'a>>,
    pub test_id_prefix: Option<Cow<'a, str>>,
}

type CopyCallback<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

pub struct MigrationJobVerdictPanel<'a, S: 'static> {
    vm: VerdictPanelVm<'a>,
    copied: bool,
    on_copy: Option<CopyCallback<S>>,
}

impl<'a, S: 'static> MigrationJobVerdictPanel<'a, S> {
    pub fn new(vm: VerdictPanelVm<'a>) -> Self {
        Self {
            vm,
            copied: false,
            on_copy: None,
        }
    }

    crate::ui::setters! {
        pub copied: bool;
    }

    pub fn on_copy_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k: &'static Kit = crate::ui::kit::kit(dark);
        let Self {
            vm,
            copied,
            on_copy,
        } = self;
        let prefix = vm.test_id_prefix.as_deref().unwrap_or("migration-job");
        let verdict = vm.verdict;

        let mut root = crate::ui::layout::stack(format!("{prefix}-verdict"), 12.0)
            .radius(8.0)
            .border(1.0, k.c.border_base)
            .border_layout()
            .fill(k.c.layer_02)
            .padding(24.0);

        root = root.child(data_attrs(prefix, &vm));

        let tone = match verdict.severity {
            VerdictSeverity::Ok => k.c.success.fg,
            VerdictSeverity::Partial | VerdictSeverity::Uncertain => k.c.warning.fg,
            VerdictSeverity::Failed => k.c.danger.fg,
        };
        root = root.child(
            text(t(verdict.severity.key()))
                .key(format!("{prefix}-verdict-status"))
                .role("status")
                .font(TextStyle::new(16.0, 500.0).lh(24.0))
                .color(tone),
        );

        root = root.child(
            k.muted_text(
                t(verdict.cancel_disposition.key()),
                crate::ui::typography::BODY,
            )
            .key(format!("{prefix}-cancel"))
            .wrap(),
        );
        root.push_if(vm.cancel_requested && !vm.cancel_acknowledged, || {
            k.warning_text(
                t("migration.cancel.unknownJob"),
                crate::ui::typography::BODY,
            )
            .key(format!("{prefix}-cancel-unknown-job"))
            .wrap()
        });

        if let Some(progress) = vm.progress.as_ref() {
            let counts = format!(
                "{}: {}",
                t("migration.progress.counts"),
                progress.counts(),
            );
            root = root.child(
                k.base_text(counts, crate::ui::typography::BODY)
                    .key(format!("{prefix}-progress"))
                    .wrap(),
            );
        }

        let committed_rows = vm
            .progress
            .as_ref()
            .and_then(|progress| progress.committed);
        let rows_line = format!(
            "{}: {}",
            t("migration.verdict.committedRows"),
            super::progress::CounterLabel(committed_rows),
        );
        root = root.child(
            k.base_text(rows_line, crate::ui::typography::BODY)
                .key(format!("{prefix}-rows")),
        );

        root.push_if(vm.replayed, || {
            k.muted_text(
                t("migration.verdict.replayedReceipt"),
                crate::ui::typography::BODY,
            )
            .key(format!("{prefix}-replayed"))
            .wrap()
        });

        root = build_boundaries(root, k, prefix, &vm);

        if !vm.artifact_ids.is_empty() {
            let mut list = col().key(format!("{prefix}-artifacts")).gap(4.0).min_w(0.0);
            for artifact_id in vm.artifact_ids.iter() {
                list = list.child(
                    crate::ui::typography::compact(k, artifact_id.clone())
                        .key(format!("{prefix}-artifact"))
                        .wrap_anywhere(),
                );
            }
            root = root.child(list);
        }

        root = build_recovery(root, k, prefix, &vm);

        root.push_some(verdict.uncertainty.key(), |key| {
            Badge::new(format!("{prefix}-uncertainty"), t(key))
                .tone(BadgeTone::Warning)
                .build(dark)
        });

        root.push_if(verdict.requires_reconcile, || {
            k.warning_text(
                t("migration.verdict.requiresReconcile"),
                crate::ui::typography::BODY,
            )
            .key(format!("{prefix}-reconcile"))
            .wrap()
        });

        if let Some(message) = vm.error.as_deref() {
            let error_key = format!("{prefix}-error");
            let mut error = CopyableError::new(error_key, message).copy_button(true);
            error = error.copied(copied);
            if let Some(on_copy) = on_copy.clone() {
                error = error.on_copy_tx(move |s: &mut S, tx: &mut Tx| on_copy(s, tx));
            }
            root = root.child(error.build::<S>(k));
        }

        root
    }
}

fn build_boundaries(mut root: El, k: &'static Kit, prefix: &str, vm: &VerdictPanelVm<'_>) -> El {
    if !vm.commit_boundaries.is_empty() {
        let mut list = col()
            .key(format!("{prefix}-boundaries"))
            .gap(4.0)
            .min_w(0.0);
        for boundary in vm.commit_boundaries.iter() {
            let verified = !boundary.evidence.is_empty();
            let verdict_key = if verified {
                "migration.boundary.verified"
            } else {
                "migration.boundary.unverified"
            };
            let verdict_tone = if verified {
                k.c.success.fg
            } else {
                k.c.warning.fg
            };

            let mut row_el = crate::ui::layout::control_group(
                format!("{prefix}-boundary-{}", boundary.stage_id),
                2.0,
            )
            .radius(4.0)
            .border(1.0, k.c.border_base)
            .border_layout()
            .fill(k.c.layer_02)
            .px(8.0)
            .py(8.0)
            .min_w(0.0)
            .child(k.base_text(
                boundary.stage_id.clone(),
                crate::ui::typography::SMALL_MEDIUM,
            ))
            .child(k.muted_text("·", crate::ui::typography::SMALL))
            .child(styled_text(t(verdict_key), crate::ui::typography::SMALL, verdict_tone).wrap());
            row_el = row_el.child(
                row()
                    .key(format!(
                        "{prefix}-boundary-{}-verified-{}",
                        boundary.stage_id, verified
                    ))
                    .size(0.0, 0.0)
                    .absolute(0.0, 0.0)
                    .a11y_hidden(),
            );
            row_el = row_el.child(
                row()
                    .key(format!(
                        "{prefix}-boundary-{}-committed-at",
                        boundary.stage_id
                    ))
                    .size(0.0, 0.0)
                    .absolute(0.0, 0.0)
                    .a11y_hidden()
                    .label(boundary.committed_at.clone()),
            );
            if let Some(operation_id) = boundary.operation_id.as_ref() {
                row_el = row_el
                    .child(k.muted_text("·", crate::ui::typography::SMALL))
                    .child(
                        k.muted_text(operation_id.clone(), crate::ui::typography::SMALL)
                            .wrap_anywhere(),
                    );
            }
            list = list.child(row_el);
        }
        root = root.child(list);
    } else {
        let evidence_gap = vm.verdict.uncertainty == UncertaintyReason::MissingEvidence;
        root = root.child(
            text(t("migration.verdict.noBoundaries"))
                .key(format!("{prefix}-boundaries-empty"))
                .font(crate::ui::typography::BODY)
                .color(if evidence_gap {
                    k.c.warning.fg
                } else {
                    k.c.text_muted
                })
                .wrap(),
        );
        if evidence_gap {
            root = root.child(
                row()
                    .key(format!("{prefix}-boundaries-empty-attrs-true"))
                    .size(0.0, 0.0)
                    .absolute(0.0, 0.0)
                    .a11y_hidden(),
            );
        }
    }
    root
}

fn build_recovery<'a>(mut root: El, k: &'static Kit, prefix: &str, vm: &VerdictPanelVm<'_>) -> El {
    if let Some(recovery_verdict) = vm.recovery_verdict.as_deref() {
        let shown = if recovery_verdict == "notExecuted" {
            t("migration.verdict.notExecuted")
        } else {
            recovery_verdict
        };
        root = root.child(
            k.base_text(
                format!("{}: {}", t("migration.verdict.recoveryLabel"), shown),
                crate::ui::typography::BODY,
            )
            .key(format!("{prefix}-recovery-verdict"))
            .wrap(),
        );
    }

    if let Some(recovery_reason) = vm.recovery_reason.as_deref() {
        let restart_before_dispatch = vm.recovery_verdict.as_deref() == Some("notExecuted")
            && recovery_reason == "notDispatchedAfterRestart";
        let shown = if restart_before_dispatch {
            t("migration.verdict.notDispatchedAfterRestart")
        } else {
            recovery_reason
        };
        root = root.child(
            k.muted_text(shown, crate::ui::typography::BODY)
                .key(format!("{prefix}-recovery-reason"))
                .wrap(),
        );
    }

    if vm.recovery_verdict.is_some() {
        root.push_some(vm.recovery_resume_through, |through| {
            k.muted_text(
                format!("{}: {}", t("migration.verdict.resumeThrough"), through),
                crate::ui::typography::BODY,
            )
            .key(format!("{prefix}-recovery-resume-through"))
        });
    }
    root
}

fn data_attrs(prefix: &str, vm: &VerdictPanelVm<'_>) -> El {
    let plan_id = vm
        .plan
        .as_ref()
        .and_then(|p| p.plan_id.as_deref())
        .unwrap_or_default();
    let plan_digest = vm
        .plan
        .as_ref()
        .and_then(|p| p.plan_digest.as_deref())
        .unwrap_or_default();
    let revision = vm
        .plan
        .as_ref()
        .and_then(|p| p.selection_revision)
        .map(|n| n.to_string())
        .unwrap_or_default();
    let label = format!(
        "severity={}|cancel={}|uncertainty={}|verified={}|unverified={}|cancel_requested={}|cancel_acknowledged={}|plan_id={}|plan_digest={}|selection_revision={}",
        vm.verdict.severity.as_str(),
        vm.verdict.cancel_disposition.as_str(),
        vm.verdict.uncertainty.as_str(),
        vm.verdict.verified_boundaries,
        vm.verdict.unverified_boundaries,
        vm.cancel_requested,
        vm.cancel_acknowledged,
        plan_id,
        plan_digest,
        revision,
    );
    row()
        .key(format!("{prefix}-verdict-attrs"))
        .size(0.0, 0.0)
        .absolute(0.0, 0.0)
        .a11y_hidden()
        .label(label)
}
