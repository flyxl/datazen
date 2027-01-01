//! Stage row-major replacements against the displayed cells without cloning a whole grid.
use super::super::result_find_bar::PlanItemVm;
use crate::data_grid::result_edit;
use crate::{data_grid::DataGrid, AppState};

pub(crate) fn replace_plan(state: &AppState, grid: &DataGrid) -> Vec<PlanItemVm> {
    let query = &state.results.find.query;
    let replacement = &state.results.find.replacement.text;
    let mut plan = Vec::new();
    if query.needle.is_empty() || &query.needle == replacement || !state.query_result_writable() {
        return plan;
    }
    let matcher = query.matcher();
    for row in 0..grid.rows {
        for column in 0..grid.cols {
            let Some(name) = grid
                .column_name(column)
                .filter(|name| matcher.accepts_column(name))
            else {
                continue;
            };
            let Some(value) = matcher.replacement(&grid.cell_text(row, column), replacement) else {
                continue;
            };
            let Some(raw) = grid.column_index(name) else {
                continue;
            };
            if result_edit::editable_type(state, raw).is_some()
                && result_edit::pending_text(state, row, raw).is_none()
                && grid.cell_text(row, raw) != value
            {
                plan.push(PlanItemVm {
                    row: grid.original_row(row),
                    column: name.to_owned(),
                    value,
                });
            }
        }
    }
    plan
}

pub(crate) fn apply_replacement(state: &mut AppState, item: PlanItemVm) {
    if let Some(column) = state
        .results
        .grid
        .as_ref()
        .and_then(|grid| grid.column_index(&item.column))
    {
        result_edit::stage(state, item.row, column, &item.value);
    }
}
