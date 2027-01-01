//! Workflow retained-result export: explicit save, no query/session lookup.
use crate::ui::prelude::*;
use datazen_ui_api::{AdapterJob, WorkflowCsvTable};
use rune::FileDialogOptions;
use std::sync::Arc;

use super::super::step_result_utils::{
    step_row_layout, StepExecutionResult, StepRows, WorkflowExecutionResult,
};
use crate::{i18n::t, state_def::AppState, types::Section};

const INPUT_LIMIT: usize = 16 * 1024 * 1024;

#[derive(PartialEq, Eq)]
struct Owner {
    panel: String,
    step_index: usize,
    step_id: String,
}

// File-picker callbacks and worker deliveries run outside the active view's
// language scope. Keep semantic status here and translate when it is rendered.
enum Feedback {
    Saving,
    Saved,
    TooLarge,
    Unavailable,
    PickerUnavailable,
    WorkerUnavailable,
    HostError(String),
}

impl Feedback {
    fn message(&self) -> &str {
        t(match self {
            Self::Saving => "export.exporting",
            Self::Saved => "export.success",
            Self::TooLarge => "workflow.csvTooLarge",
            Self::Unavailable => "workflow.csvUnavailable",
            Self::PickerUnavailable => "workflow.csvPickerUnavailable",
            Self::WorkerUnavailable => return "The workflow export worker did not start.",
            Self::HostError(error) => return error,
        })
    }
}

#[derive(Default)]
pub(crate) struct WorkflowCsvState {
    sequence: u64,
    picking: Option<u64>,
    saving: Option<u64>,
    feedback: Option<Feedback>,
}

fn current(
    state: &AppState,
) -> Option<(Owner, &Arc<WorkflowExecutionResult>, &StepExecutionResult)> {
    if state.active != Section::Workflows {
        return None;
    }
    let panel = state.active_workflow_panel()?;
    let step_index = state.workflow_active_step?;
    let report = panel.execution_report()?;
    let step = report.steps.get(step_index)?;
    if state.workflow_step_chart.contains(&step.step_id) {
        return None;
    }
    Some((
        Owner {
            panel: panel.id().to_owned(),
            step_index,
            step_id: step.step_id.clone(),
        },
        report,
        step,
    ))
}

fn validate_rows(step: &StepExecutionResult) -> Result<(), Feedback> {
    struct Budget(usize);
    impl std::io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or_else(|| std::io::Error::other("Workflow export size"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    serde_json::to_writer(Budget(INPUT_LIMIT), &step.result).map_err(|_| Feedback::TooLarge)?;
    let rows = step_row_layout(step).ok_or(Feedback::Unavailable)?;
    if rows
        .len()
        .checked_mul(rows.columns.len())
        .is_none_or(|cells| cells > 262_144)
    {
        return Err(Feedback::TooLarge);
    }
    if rows.named() {
        // Duplicate column names may replicate a large value in the export.
        let mut budget = Budget(INPUT_LIMIT);
        for value in (0..rows.len()).flat_map(|index| rows.row(index)).flatten() {
            serde_json::to_writer(&mut budget, value).map_err(|_| Feedback::TooLarge)?;
        }
    }
    if rows.is_empty() || !rows.is_projectable() {
        return Err(Feedback::Unavailable);
    }
    Ok(())
}

fn materialize(rows: StepRows<'_>) -> WorkflowCsvTable {
    let data = (0..rows.len())
        .map(|row| {
            (0..rows.columns.len())
                .map(|column| rows.cell(row, column).cloned().unwrap_or_default())
                .collect()
        })
        .collect();
    WorkflowCsvTable {
        columns: rows.headers().map(|(name, _)| name.to_owned()).collect(),
        rows: data,
    }
}

pub(super) fn button(state: &AppState, k: &Kit) -> Option<El> {
    let busy = state.workflow_csv.picking.is_some() || state.workflow_csv.saving.is_some();
    current(state)
        .map(|(owner, ..)| owner)
        .filter(|_| state.desktop.supports_workflow_csv())
        .map(|owner| {
            let button = button::small(format!("{} CSV", t("export.export")), ButtonVariant::Ghost)
                .disabled(busy)
                .help("Choose a new .csv file. Existing files are not overwritten.")
                .build_keyed(k, "workflow-result-export-csv");
            if busy {
                button
            } else {
                button.on_press(move |s: &mut AppState, tx: &mut rune::Tx| begin(s, tx, &owner))
            }
        })
}

pub(super) fn status(state: &AppState, k: &Kit) -> Option<El> {
    state.workflow_csv.feedback.as_ref().map(|status| {
        k.muted_text(status.message().to_owned(), k.ty.text_xsmall)
            .role("status")
            .key("workflow-result-export-csv-status")
    })
}

fn begin(state: &mut AppState, tx: &mut Tx, owner: &Owner) {
    if state.workflow_csv.picking.is_some()
        || state.workflow_csv.saving.is_some()
        || !state.desktop.supports_workflow_csv()
    {
        return;
    }
    let Some((current_owner, report, step)) = current(state) else {
        return;
    };
    if &current_owner != owner {
        return;
    }
    if let Err(error) = validate_rows(step) {
        state.workflow_csv.feedback = Some(error);
        return;
    }
    // Hold the already validated, immutable report, not a duplicate export table.
    let source = Arc::clone(report);
    let Some(id) = state.workflow_csv.sequence.checked_add(1) else {
        return;
    };
    state.workflow_csv.sequence = id;
    state.workflow_csv.picking = Some(id);
    state.workflow_csv.feedback = None;
    let options = FileDialogOptions {
        title: "Save loaded Workflow rows as a new CSV file".into(),
        file_name: Some("workflow_result.csv".into()),
        ..Default::default()
    }
    .filter("CSV", &["csv"]);
    tx.save_file(options, move |state: &mut AppState, answer, _| {
        if state.workflow_csv.picking != Some(id) {
            return;
        }
        state.workflow_csv.picking = None;
        let Some((owner, report, step)) = current(state) else {
            return;
        };
        if owner != current_owner || !Arc::ptr_eq(report, &source) {
            return;
        }

        match answer {
            Ok(Some(destination)) => {
                let Some(rows) = step_row_layout(step) else {
                    return;
                };
                if state.desktop.begin_job(AdapterJob::SaveWorkflowCsv {
                    export_id: id,
                    table: materialize(rows),
                    destination,
                }) {
                    // The user-confirmed picker answer is the commit point.
                    state.workflow_csv.saving = Some(id);
                    state.workflow_csv.feedback = Some(Feedback::Saving);
                } else {
                    state.workflow_csv.feedback = Some(Feedback::WorkerUnavailable);
                }
            }
            Ok(None) => {}
            Err(_) => state.workflow_csv.feedback = Some(Feedback::PickerUnavailable),
        }
    });
}

impl AppState {
    pub(crate) fn retire_unmounted_workflow_csv(&mut self) -> bool {
        if self.active != Section::Workflows
            && (self.workflow_csv.picking.is_some() || self.workflow_csv.feedback.is_some())
        {
            self.retire_workflow_csv_picker();
            return true;
        }
        false
    }

    pub(crate) fn retire_workflow_csv_picker(&mut self) {
        self.workflow_csv.picking = None;
        self.workflow_csv.feedback = None;
    }

    pub(crate) fn finish_workflow_csv(&mut self, export_id: u64, result: Result<(), String>) {
        if self.workflow_csv.saving != Some(export_id) {
            return;
        }
        self.workflow_csv.saving = None;
        if self.workflow_csv.feedback.is_some() && current(self).is_some() {
            self.workflow_csv.feedback = Some(match result {
                Ok(()) => Feedback::Saved,
                Err(error) => Feedback::HostError(error),
            });
        }
    }
}

#[cfg(test)]
#[path = "result_csv/tests.rs"]
mod tests;

#[cfg(test)]
mod localization_tests {
    use super::Feedback;
    use crate::i18n::with_language;
    use datazen_ui_api::BuiltinLanguage;

    #[test]
    fn retained_workflow_csv_status_resolves_in_the_view_language() {
        let delivered = Feedback::Saved;
        assert_eq!(
            with_language(BuiltinLanguage::English, || delivered.message()),
            "Export completed successfully"
        );
        assert_eq!(
            with_language(BuiltinLanguage::SimplifiedChinese, || delivered.message()),
            "导出成功"
        );
        let worker_unavailable = Feedback::WorkerUnavailable;
        let errors = [
            "Choose a new .csv file.",
            "The loaded workflow rows are too large to save as CSV.",
            "Could not save the result. Choose a new writable .csv file.",
            "The result export worker did not start.",
        ];
        for language in [BuiltinLanguage::English, BuiltinLanguage::SimplifiedChinese] {
            assert_eq!(
                with_language(language, || worker_unavailable.message()),
                "The workflow export worker did not start."
            );
            for error in errors {
                let status = Feedback::HostError(error.to_owned());
                assert_eq!(with_language(language, || status.message()), error);
            }
        }
        let failures = [
            Feedback::TooLarge,
            Feedback::Unavailable,
            Feedback::PickerUnavailable,
        ];
        for status in failures {
            assert_ne!(
                with_language(BuiltinLanguage::English, || status.message()),
                with_language(BuiltinLanguage::SimplifiedChinese, || status.message())
            );
        }
    }
}
