//! Native row selection uses the same range and toggle rules as the shared React grid.
use super::{DataGrid, Selection};
use datazen_ui_api::SelectionOpts;

impl DataGrid {
    fn finish_row_selection(&mut self, previous_owner: Option<u32>, was_bulk: bool) {
        self.row_selection.rows.retain(|&row| row < self.rows);
        self.row_selection.anchor = self.row_selection.anchor.filter(|&row| row < self.rows);
        self.selection = if self.row_selection.rows.is_empty() {
            Selection::None
        } else {
            Selection::Rows
        };
        // A bulk input owns the complete selected membership, not just the
        // representative row. Even a retained representative must retire an
        // older draft when the row-selection operation changes its membership.
        if was_bulk || self.row_selection.rows.len() > 1 {
            self.bump_detail_selection_revision();
        } else {
            self.mark_detail_owner_change(previous_owner);
        }
    }

    pub(super) fn clear_row_selection_state(&mut self) {
        if self.row_selection.rows.len() > 1 {
            self.bump_detail_selection_revision();
        }
        self.row_selection.rows.clear();
        self.row_selection.anchor = None;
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
        let was_bulk = self.row_selection.rows.len() > 1;
        self.row_selection
            .select(row, SelectionOpts { multi, range });
        self.finish_row_selection(before, was_bulk);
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
        (self.row_selection.rows.len() == 1)
            .then(|| self.row_selection.rows.first().copied())
            .flatten()
    }

    pub(crate) fn is_row_selection(&self) -> bool {
        self.selection == Selection::Rows
    }

    pub(crate) fn has_row_selection(&self) -> bool {
        self.is_row_selection() && !self.row_selection.rows.is_empty()
    }

    pub(crate) fn is_row_selected(&self, row: u32) -> bool {
        self.is_row_selection() && self.row_selection.rows.contains(&row)
    }

    pub(crate) fn selected_row_indices(&self) -> Option<Vec<u32>> {
        self.is_row_selection()
            .then(|| self.row_selection.rows.iter().copied().collect())
    }

    pub(crate) fn selected_row_count(&self) -> usize {
        if self.is_row_selection() {
            self.row_selection.rows.len()
        } else {
            0
        }
    }

    pub(crate) fn row_selection_focus(&self) -> Option<u32> {
        self.is_row_selection()
            .then_some(self.row_selection.anchor)
            .flatten()
    }

    pub(crate) fn toggle_select_all_rows(&mut self) {
        if self.rows == 0 || self.cols == 0 {
            return;
        }
        let before = self.detail_owner_row();
        let was_bulk = self.row_selection.rows.len() > 1;
        self.row_selection.toggle_all(self.rows);
        self.finish_row_selection(before, was_bulk);
    }
}
