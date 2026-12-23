//! Native row selection uses the same range and toggle rules as the shared React grid.
use datazen_ui_api::{
    apply_row_select, apply_toggle_select_all, SelectionOpts, TableStateForSelection,
};

use super::{DataGrid, Selection};

impl DataGrid {
    fn row_selection_state(&self) -> TableStateForSelection {
        TableStateForSelection {
            rows_count: self.rows as usize,
            selected_rows: self.selected_rows.iter().map(|&row| row as usize).collect(),
            last_selected_index: self.last_selected_row.map(|row| row as usize),
            ..TableStateForSelection::default()
        }
    }

    fn apply_row_selection(
        &mut self,
        selected: impl IntoIterator<Item = usize>,
        last: Option<usize>,
    ) {
        self.selected_rows = selected
            .into_iter()
            .filter_map(|row| u32::try_from(row).ok())
            .filter(|&row| row < self.rows)
            .collect();
        self.last_selected_row = last
            .and_then(|row| u32::try_from(row).ok())
            .filter(|&row| row < self.rows);
        self.selection = if self.selected_rows.is_empty() {
            Selection::None
        } else {
            Selection::Rows
        };
    }

    pub(super) fn clear_row_selection_state(&mut self) {
        self.selected_rows.clear();
        self.last_selected_row = None;
    }

    /// Select a row with React's single, Command/Ctrl-toggle, and Shift-range behavior.
    pub(crate) fn select_row_with_modifiers(&mut self, row: u32, multi: bool, range: bool) {
        if row >= self.rows || self.cols == 0 {
            return;
        }
        if self.editing {
            self.commit_edit();
        }
        self.drag_selection = None;
        let before = self.detail_owner_row();
        let patch = apply_row_select(
            &self.row_selection_state(),
            row as usize,
            Some(SelectionOpts { multi, range }),
        );
        if let Some(selected) = patch.selected_rows {
            let last = patch
                .last_selected_index
                .unwrap_or(self.last_selected_row.map(|value| value as usize));
            self.apply_row_selection(selected, last);
        }
        self.mark_detail_owner_change(before);
    }

    pub fn select_row(&mut self, row: u32) {
        self.select_row_with_modifiers(row, false, false);
    }

    pub fn selected_row(&self) -> Option<u32> {
        match self.selection {
            Selection::Rows => self.single_selected_row(),
            Selection::None | Selection::Cells => None,
        }
    }

    pub(super) fn single_selected_row(&self) -> Option<u32> {
        (self.selected_rows.len() == 1)
            .then(|| self.selected_rows.first().copied())
            .flatten()
    }

    pub(crate) fn is_row_selection(&self) -> bool {
        self.selection == Selection::Rows
    }

    pub(crate) fn has_row_selection(&self) -> bool {
        self.is_row_selection() && !self.selected_rows.is_empty()
    }

    pub(crate) fn is_row_selected(&self, row: u32) -> bool {
        self.is_row_selection() && self.selected_rows.contains(&row)
    }

    pub(crate) fn selected_row_indices(&self) -> Option<Vec<u32>> {
        self.is_row_selection()
            .then(|| self.selected_rows.iter().copied().collect())
    }

    pub(crate) fn selected_row_count(&self) -> usize {
        if self.is_row_selection() {
            self.selected_rows.len()
        } else {
            0
        }
    }

    pub(crate) fn row_selection_focus(&self) -> Option<u32> {
        self.is_row_selection()
            .then_some(self.last_selected_row)
            .flatten()
    }

    pub(crate) fn toggle_select_all_rows(&mut self) {
        if self.rows == 0 || self.cols == 0 {
            return;
        }
        let before = self.detail_owner_row();
        let patch = apply_toggle_select_all(&self.row_selection_state());
        if let Some(selected) = patch.selected_rows {
            let last = patch
                .last_selected_index
                .unwrap_or(self.last_selected_row.map(|value| value as usize));
            self.apply_row_selection(selected, last);
        }
        self.mark_detail_owner_change(before);
    }

    pub(crate) fn clear_selected_rows(&mut self) {
        if !self.is_row_selection() && self.selected_rows.is_empty() {
            return;
        }
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        if self.selection == Selection::Rows {
            self.selection = Selection::None;
        }
        self.mark_detail_owner_change(before);
    }
}
