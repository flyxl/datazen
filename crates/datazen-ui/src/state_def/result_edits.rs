//! Retained query edits are keyed by original row and column, independent of the visible filter.
use super::QueryResultTab;
use crate::{data_grid::DataGrid, i18n::t};
use datazen_ui_api::{NativeQueryEdit, NativeQueryEdits, NativeQueryEditsOutcome};
use serde_json::Value;
use std::collections::BTreeMap;

/// React `PlannedStatement`, reduced to the two fields the preview reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlannedStatement {
    pub sql_template: String,
    pub parameter_summary: Vec<String>,
}

/// React `ChangeWarning`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeWarning {
    pub code: String,
    pub message: String,
}

/// The `RowChangePlan` fields `PendingPlanDialog` reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowChangePlanVm {
    pub plan_id: String,
    pub fingerprint: String,
    /// `plan.table.table`.
    pub table: String,
    pub inserts: Vec<PlannedStatement>,
    pub updates: Vec<PlannedStatement>,
    pub deletes: Vec<PlannedStatement>,
    pub warnings: Vec<ChangeWarning>,
}

#[derive(Debug)]
pub(crate) struct Preview {
    pub(crate) epoch: u64,
    pub(crate) ring: bool,
    pub(crate) plan: RowChangePlanVm,
}

#[derive(Debug)]
pub(crate) enum EditJob {
    Preview { epoch: u64, ring: bool, show: bool },
    Commit(Vec<(usize, u32)>),
}

#[derive(Debug)]
pub(crate) struct RunningEdit {
    pub(crate) execution_id: String,
    pub(crate) job: EditJob,
}

#[derive(Debug, Default)]
pub(crate) struct ResultEdits {
    pub(crate) pending: BTreeMap<(usize, u32), Value>,
    pub(crate) editor: Option<(u32, u32)>,
    pub(crate) running: Option<RunningEdit>,
    pub(crate) preview: Option<Preview>,
    preview_sequence: u32,
    pub(crate) error: Option<String>,
    pub(crate) committed: bool,
}

impl ResultEdits {
    pub(crate) fn dismiss(&mut self) {
        self.editor = None;
        self.preview = None;
        if let Some(RunningEdit {
            job: EditJob::Preview { show, .. },
            ..
        }) = &mut self.running
        {
            *show = false;
        }
    }
}

pub(crate) fn display_value(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

pub(crate) fn finish_preview(
    edits: &mut ResultEdits,
    epoch: u64,
    ring: bool,
    outcome: NativeQueryEditsOutcome,
) {
    if let Some(error) = outcome.error {
        edits.error = Some(error);
        return;
    }
    let Some(plan) = outcome.plan.filter(|plan| !plan.updates.is_empty()) else {
        edits.error = Some(t("tableData.noPendingChanges").into());
        return;
    };
    edits.preview = Some(Preview {
        epoch,
        ring,
        plan: RowChangePlanVm {
            table: plan.table,
            fingerprint: plan.fingerprint,
            updates: plan
                .updates
                .into_iter()
                .map(|(sql_template, parameter_summary)| PlannedStatement {
                    sql_template,
                    parameter_summary,
                })
                .collect(),
            ..Default::default()
        },
    });
}

impl QueryResultTab {
    pub(crate) fn edit_request(&self, grid: &DataGrid, preview: bool) -> Option<NativeQueryEdits> {
        let edits = &self.result_edits;
        if edits.running.is_some() || edits.pending.is_empty() {
            return None;
        }
        let source = self.artifact.as_ref()?;
        let cells = edits
            .pending
            .iter()
            .map(|(&(row, column), value)| {
                Some(NativeQueryEdit {
                    row,
                    column: grid.column_name(column)?.to_owned(),
                    value: value.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(NativeQueryEdits {
            result_id: self.id,
            execution_id: source.execution_id.clone(),
            preview,
            cells,
        })
    }
}

impl ResultEdits {
    pub(crate) fn submitted(
        &mut self,
        id: u32,
        execution_id: String,
        preview: bool,
        ring: bool,
        accepted: bool,
    ) {
        self.committed = false;
        self.preview = None;
        if !accepted {
            self.error = Some("The query write worker did not start.".into());
            return;
        }
        self.error = None;
        let job = if preview {
            self.preview_sequence = self.preview_sequence.wrapping_add(1);
            EditJob::Preview {
                epoch: (u64::from(id) << 32) | u64::from(self.preview_sequence),
                ring,
                show: true,
            }
        } else {
            EditJob::Commit(self.pending.keys().copied().collect())
        };
        self.running = Some(RunningEdit { execution_id, job });
    }

    pub(crate) fn apply(
        &mut self,
        mut grid: Option<&mut DataGrid>,
        cells: Vec<(usize, u32)>,
        outcome: NativeQueryEditsOutcome,
    ) {
        for key @ (row, column) in cells.into_iter().take(outcome.applied) {
            if let (Some(value), Some(grid)) = (self.pending.remove(&key), grid.as_deref_mut()) {
                let text = if value.is_null() {
                    String::new()
                } else {
                    display_value(&value)
                };
                grid.patch_result_cell(row, column, text, value.is_null());
            }
        }
        self.committed = outcome.applied > 0 && outcome.error.is_none();
        self.error = outcome.error;
    }
}
