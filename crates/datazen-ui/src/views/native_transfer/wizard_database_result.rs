//! Native database-transfer terminal state using the React-ported verdict panel.
//!
//! Prefer the durable Job projection for drivers that support the shared Job
//! contract. Keep the compact receipt path for legacy and unsupported drivers;
//! never invent a Job id, recovery verdict, or commit evidence.

use crate::ui::layout;
use datazen_ui_api::native_database_transfer::{Applied, Outcome};
use rune::{text, El};

use crate::{
    components::migration::migration_job_verdict_panel::{
        CommitBoundary, JobProgress, MigrationJobVerdictPanel, PlanInfo, VerdictPanelVm,
    },
    i18n::t,
    state_def::AppState,
    ui::{copyable::CopyableError, kit::kit, theme::colors},
    views::data_transfer::{derive_migration_job_verdict, JobState, MigrationJobVerdictInput},
};

pub(super) fn view(state: &AppState, dark: bool) -> El {
    let form = &state.native_transfer.database_transfer;
    if form.running {
        return layout::full_column("data-transfer-result").child(
            crate::views::native_transfer::wizard_chrome::card(dark)
                .padding(24.0)
                .child(
                    text(t(if form.cancellation_requested {
                        "sync.cancellingExecution"
                    } else {
                        "transfer.executing"
                    }))
                    .color(colors(dark).fg_muted)
                    .role("status"),
                ),
        );
    }
    if let Some(applied) = &form.applied {
        return layout::full_column("data-transfer-result").child(
            MigrationJobVerdictPanel::<AppState>::new(verdict_panel_vm(applied)).build(dark),
        );
    }

    let mut panel = crate::views::native_transfer::wizard_chrome::card(dark)
        .key("data-transfer-result")
        .padding(24.0);
    if let Some(message) = &form.error {
        panel = panel.child(
            CopyableError::new("data-transfer-database-error", message)
                .build::<AppState>(kit(dark)),
        );
    }
    layout::full_column("data-transfer-result-root").child(panel)
}

fn verdict_panel_vm(applied: &Applied) -> VerdictPanelVm {
    if let Some(job) = &applied.job {
        return job_verdict_panel_vm(job);
    }
    let completed = !applied.tables.is_empty()
        && applied
            .tables
            .iter()
            .all(|table| table.outcome == Outcome::Committed);
    let unknown = applied
        .tables
        .iter()
        .any(|table| table.outcome == Outcome::Unknown);
    let partial = applied.tables.iter().any(|table| {
        matches!(
            table.outcome,
            Outcome::Committed | Outcome::PartiallyApplied
        )
    });
    let any_rollback = applied
        .tables
        .iter()
        .any(|table| table.outcome == Outcome::RolledBack);

    let effect_outcome = if unknown {
        "unknown"
    } else if completed {
        "completed"
    } else if partial {
        "partiallyApplied"
    } else if applied.cancelled && any_rollback {
        "rolledBack"
    } else if applied.cancelled {
        "notStarted"
    } else {
        "rolledBack"
    };

    let commit_boundaries = applied
        .tables
        .iter()
        .enumerate()
        .filter_map(|(index, table)| {
            let (stage_id, evidence) = match table.outcome {
                Outcome::Committed => (Some("data"), vec!["native-confirmed-commit".to_owned()]),
                Outcome::PartiallyApplied if table.confirmed_data_rows.unwrap_or(0) > 0 => {
                    (Some("data"), vec!["native-confirmed-commit".to_owned()])
                }
                Outcome::PartiallyApplied | Outcome::Unknown => (Some("unknown"), Vec::new()),
                Outcome::RolledBack | Outcome::NotStarted => (None, Vec::new()),
            };
            stage_id.map(|stage| CommitBoundary {
                stage_id: if index == 0 {
                    stage.to_owned()
                } else {
                    format!("{stage}-{}", index + 1)
                },
                committed_at: String::new(),
                evidence,
                operation_id: None,
            })
        })
        .collect::<Vec<_>>();

    let state = if completed {
        JobState::Succeeded
    } else if applied.cancelled {
        JobState::Cancelled
    } else {
        JobState::Failed
    };
    let input = MigrationJobVerdictInput {
        state,
        effect_outcome: Some(effect_outcome),
        cancel_requested: applied.cancelled,
        commit_boundaries: Some(&commit_boundaries),
        recovery_verdict: None,
        recovery_reason: None,
        error: None,
        committed_rows: Some(applied.progress.committed),
        unknown_rows: Some(applied.progress.unknown),
    };
    let verdict = derive_migration_job_verdict(&input);
    let progress = &applied.progress;
    VerdictPanelVm {
        verdict,
        progress: Some(JobProgress {
            read: Some(progress.read.to_string()),
            converted: Some(progress.converted.to_string()),
            attempted: Some(progress.attempted.to_string()),
            committed: Some(progress.committed.to_string()),
            unknown: Some(progress.unknown.to_string()),
        }),
        commit_boundaries,
        artifact_ids: Vec::new(),
        cancel_requested: applied.cancelled,
        cancel_acknowledged: applied.cancelled,
        replayed: false,
        recovery_verdict: None,
        recovery_reason: None,
        recovery_resume_through: None,
        error: applied.history_run_id.is_none().then(|| {
            "The transfer finished, but its outcome could not be saved to history.".to_owned()
        }),
        plan: Some(PlanInfo::default()),
        test_id_prefix: "data-transfer-job".to_owned(),
    }
}

fn job_verdict_panel_vm(
    job: &datazen_ui_api::native_database_transfer::TransferJobDetails,
) -> VerdictPanelVm {
    let state = job.state;
    let commit_boundaries = job
        .commit_boundaries
        .iter()
        .map(|boundary| CommitBoundary {
            stage_id: boundary.stage_id.clone(),
            committed_at: boundary.committed_at.clone(),
            evidence: boundary.evidence.clone(),
            operation_id: boundary.operation_id.clone(),
        })
        .collect::<Vec<_>>();
    let progress = &job.progress;
    let verdict = derive_migration_job_verdict(&MigrationJobVerdictInput {
        state,
        effect_outcome: Some(&job.effect_outcome),
        cancel_requested: job.cancel_requested,
        commit_boundaries: Some(&commit_boundaries),
        recovery_verdict: job.recovery_verdict.as_deref(),
        recovery_reason: job.recovery_reason.as_deref(),
        error: job.error.as_deref(),
        committed_rows: Some(progress.committed),
        unknown_rows: Some(progress.unknown),
    });
    VerdictPanelVm {
        verdict,
        progress: Some(JobProgress {
            read: Some(progress.read.to_string()),
            converted: Some(progress.converted.to_string()),
            attempted: Some(progress.attempted.to_string()),
            committed: Some(progress.committed.to_string()),
            unknown: Some(progress.unknown.to_string()),
        }),
        commit_boundaries,
        artifact_ids: job.artifact_ids.clone(),
        cancel_requested: job.cancel_requested,
        cancel_acknowledged: job.cancel_requested && state == JobState::Cancelled,
        replayed: job.replayed,
        recovery_verdict: job.recovery_verdict.clone(),
        recovery_reason: job.recovery_reason.clone(),
        recovery_resume_through: job.recovery_resume_through,
        error: job.error.clone(),
        plan: Some(PlanInfo {
            plan_id: job.plan_id.clone(),
            plan_digest: job.plan_digest.clone(),
            selection_revision: job.selection_revision,
        }),
        test_id_prefix: "data-transfer-job".to_owned(),
    }
}

#[cfg(test)]
mod tests;
