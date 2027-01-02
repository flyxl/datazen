
use rune::El;

use super::DataGrid;
use crate::{
    state_def::AppState,
    ui::temporal_input::{validation_error, TemporalKind, TemporalValueInput},
};

const EDITOR: &str = "grid-temporal-editor";
pub(super) const INPUT: &str = "grid-temporal-editor-input";
const GRID: &str = "data-grid-scroll";

pub(super) fn kind(grid: &DataGrid, (row, column): (u32, u32)) -> Option<TemporalKind> {
    let kind = match grid
        .column_type(column)?
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "DATE" => TemporalKind::Date,
        "TIME" | "TIME WITHOUT TIME ZONE" => TemporalKind::Time,
        "DATETIME" | "TIMESTAMP" | "TIMESTAMP WITHOUT TIME ZONE" => TemporalKind::DateTime,
        _ => return None,
    };
    validation_error(kind, &grid.original(row, column), true)
        .is_none()
        .then_some(kind)
}

pub(super) fn nullable(state: &AppState, grid: &DataGrid, name: &str) -> bool {
    let structure = match state.selected_bound_table() {
        Some(bound) => state
            .schema.bound_structure
            .as_ref()
            .and_then(|(_, owner, result)| {
                (owner == bound)
                    .then(|| result.as_ref()?.as_ref().ok())
                    .flatten()
            }),
        None => state
            .schema.structures
            .get(grid.table_label())
            .and_then(|entry| entry.data.as_ref()),
    };
    structure
        .and_then(|value| value.columns.iter().find(|c| c.name == name))
        .is_none_or(|column| column.nullable)
}

pub(super) fn editor(
    state: &AppState,
    grid: &DataGrid,
    column: u32,
    width: f32,
    row_height: f32,
    dark: bool,
) -> Option<El> {
    let kind = kind(grid, grid.focus())?;
    let name = grid.column_name(column)?;
    Some(
        TemporalValueInput::new(EDITOR, &grid.editor, kind)
            .label(name)
            .nullable(nullable(state, grid, name))
            .height(row_height - 4.0)
            .width((width - 16.0).max(24.0))
            .hint(None)
            .return_to(GRID)
            .tab_to(GRID)
            .on_actions(
                |state: &mut AppState| &mut state.table.active.grid.editor,
                |state, value| state.table.active.grid.commit_temporal_edit(value),
                |state| state.table.active.grid.cancel_edit(),
            )
            .build(dark),
    )
}
