//! Workflow retained-result export: explicit save, no query/session lookup.
use datazen_ui_api::{AdapterJob, WorkflowCsvTable};
use rune::{text, El, FileDialogOptions, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::super::step_result_utils::{
    extract_step_column_names, step_to_statement_result, StepExecutionResult,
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

fn current(state: &AppState) -> Option<(Owner, &StepExecutionResult)> {
    if state.active != Section::Workflows {
        return None;
    }
    let panel = state.active_workflow_panel()?;
    let step_index = state.workflow_active_step?;
    let step = panel.execution_result()?.steps.get(step_index)?;
    if state.workflow_step_chart.contains(&step.step_id) {
        return None;
    }
    Some((
        Owner {
            panel: panel.id().to_owned(),
            step_index,
            step_id: step.step_id.clone(),
        },
        step,
    ))
}

fn snapshot(step: &StepExecutionResult) -> Result<WorkflowCsvTable, Feedback> {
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
    let raw = step.result.as_ref().ok_or(Feedback::Unavailable)?;
    let view = raw
        .get("rows")
        .filter(|slot| slot.is_object())
        .unwrap_or(raw);
    let raw_rows = view
        .get("rows")
        .and_then(serde_json::Value::as_array)
        .ok_or(Feedback::Unavailable)?;
    let fields = extract_step_column_names(view);
    if raw_rows
        .len()
        .checked_mul(fields.len())
        .is_none_or(|cells| cells > 262_144)
    {
        return Err(Feedback::TooLarge);
    }
    if raw_rows.first().is_some_and(serde_json::Value::is_object) {
        // Object projection may duplicate a large cell for duplicate column
        // names. Check that expanded projection before cloning any cells.
        let mut budget = Budget(INPUT_LIMIT);
        for row in raw_rows.iter().filter_map(serde_json::Value::as_object) {
            for value in fields.iter().filter_map(|field| row.get(&field.name)) {
                serde_json::to_writer(&mut budget, value).map_err(|_| Feedback::TooLarge)?;
            }
        }
    }
    let statement = step_to_statement_result(step)
        .filter(|statement| !statement.columns.is_empty() && !statement.rows.is_empty())
        .ok_or(Feedback::Unavailable)?;
    let columns: Vec<_> = statement.columns.into_iter().map(|c| c.name).collect();
    let rows = statement
        .rows
        .into_iter()
        .map(|mut row| {
            // Same column count as the rendered table: absent cells are blank
            // and any values beyond the displayed columns are not exported.
            row.resize_with(columns.len(), || None);
            row.into_iter().map(Option::unwrap_or_default).collect()
        })
        .collect();
    Ok(WorkflowCsvTable { columns, rows })
}

pub(super) fn button(state: &AppState, k: &Kit) -> Option<El> {
    let busy = state.workflow_csv.picking.is_some() || state.workflow_csv.saving.is_some();
    current(state)
        .map(|(owner, _)| owner)
        .filter(|_| state.desktop.supports_workflow_csv())
        .map(|owner| {
            let button = Button::new(format!("{} CSV", t("export.export")))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(busy)
                .help("Choose a new .csv file. Existing files are not overwritten.")
                .build(k)
                .key("workflow-result-export-csv");
            if busy {
                button
            } else {
                button.on_press_tx(move |s: &mut AppState, tx| begin(s, tx, &owner))
            }
        })
}

pub(super) fn status(state: &AppState, k: &Kit) -> Option<El> {
    state.workflow_csv.feedback.as_ref().map(|status| {
        text(status.message().to_owned())
            .role("status")
            .key("workflow-result-export-csv-status")
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
    })
}

fn begin(state: &mut AppState, tx: &mut Tx, owner: &Owner) {
    if state.workflow_csv.picking.is_some()
        || state.workflow_csv.saving.is_some()
        || !state.desktop.supports_workflow_csv()
    {
        return;
    }
    let Some((current_owner, step)) = current(state) else {
        return;
    };
    if &current_owner != owner {
        return;
    }
    let table = match snapshot(step) {
        Ok(table) => table,
        Err(error) => {
            state.workflow_csv.feedback = Some(error);
            return;
        }
    };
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
        let Some((owner, step)) = current(state) else {
            return;
        };
        if owner != current_owner {
            return;
        }

        match answer {
            Ok(Some(destination)) => {
                if !snapshot(step).is_ok_and(|now| now == table) {
                    return;
                }
                if state.desktop.begin_job(AdapterJob::SaveWorkflowCsv {
                    export_id: id,
                    table,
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
