//! Cell range, captured drag, focus navigation and Detail selection identity.
use super::{DataGrid, DragSelection, Selection};

impl DataGrid {
    pub fn focus(&self) -> (u32, u32) {
        self.focus
    }

    // The Detail owner depends on the logical row, not the selected column.
    // The separate HeaderLease already covers the page and column projection.
    pub(super) fn detail_owner_row(&self) -> Option<u32> {
        match self.selection {
            Selection::None => None,
            Selection::Rows => self.single_selected_row(),
            Selection::Cells if self.anchor.0 == self.focus.0 => Some(self.focus.0),
            Selection::Cells => None,
        }
        .filter(|row| *row < self.rows)
    }

    pub(super) fn bump_detail_selection_revision(&mut self) {
        self.detail_row_revision = self
            .detail_row_revision
            .checked_add(1)
            .expect("finite cell selection changes");
    }

    pub(super) fn mark_detail_owner_change(&mut self, before: Option<u32>) {
        if before != self.detail_owner_row() {
            self.bump_detail_selection_revision();
        }
    }

    pub(in crate::data_grid) fn detail_row_owner(&self) -> Option<(u32, u64)> {
        if !self.has_selection() {
            return None;
        }
        self.detail_owner_row()
            .map(|row| (row, self.detail_row_revision))
    }

    pub fn select(&mut self, row: u32, col: u32) {
        if self.is_projected() && self.displayed_index(col).is_none() {
            return;
        }
        self.drag_selection = None;
        if self.editing {
            self.commit_edit();
        }
        let row = row.min(self.rows.saturating_sub(1));
        let col = col.min(self.cols.saturating_sub(1));
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        self.anchor = (row, col);
        self.focus = (row, col);
        self.selection = if self.rows > 0 && self.cols > 0 {
            Selection::Cells
        } else {
            Selection::None
        };
        self.mark_detail_owner_change(before);
    }

    /// Extend an existing cell range from its original anchor. A row
    /// selection is not a cell anchor, so shift-click starts a new range.
    pub fn click_cell(&mut self, row: u32, col: u32, extend: bool) {
        if !extend
            || self.selection != Selection::Cells
            || self.editing
            || row >= self.rows
            || self.displayed_index(col).is_none()
        {
            self.select(row, col);
            return;
        }
        let before = self.detail_owner_row();
        self.focus = (row, col);
        self.mark_detail_owner_change(before);
    }

    /// Only a real drag (not a click or an inline edit) takes ownership of the
    /// cell selection. Save the previous selection so Escape can cancel it.
    pub(in crate::data_grid) fn begin_cell_drag(&mut self, row: u32, col: u32) -> bool {
        if self.editing || row >= self.rows || self.displayed_index(col).is_none() {
            return false;
        }
        if self.drag_selection.is_none() {
            let saved = DragSelection {
                selection: self.selection,
                anchor: self.anchor,
                focus: self.focus,
                scroll: (self.scroll_x.get(), self.table_scroll_y.get()),
            };
            self.select(row, col);
            self.drag_selection = Some(saved);
        }
        true
    }

    pub(in crate::data_grid) fn extend_cell_drag(&mut self, row: u32, col: u32) {
        if self.drag_selection.is_some() && row < self.rows && self.displayed_index(col).is_some() {
            let before = self.detail_owner_row();
            self.focus = (row, col);
            self.mark_detail_owner_change(before);
        }
    }

    pub(in crate::data_grid) fn finish_cell_drag(&mut self, cancelled: bool) {
        if let Some(saved) = self.drag_selection.take() {
            if cancelled {
                let before = self.detail_owner_row();
                self.selection = saved.selection;
                self.anchor = saved.anchor;
                self.focus = saved.focus;
                self.mark_detail_owner_change(before);
            }
        }
    }

    /// The scroll viewport deliberately cancels rather than extending through
    /// recycled cells. The app also calls this when the grid is unmounted.
    pub(crate) fn cancel_table_drag_if_needed(&mut self, mounted: bool) -> bool {
        let displaced = self.drag_selection.as_ref().is_some_and(|drag| {
            let (x, y) = drag.scroll;
            !mounted
                || (x - self.scroll_x.get()).abs() > 0.5
                || (y - self.table_scroll_y.get()).abs() > 0.5
        });
        if displaced {
            self.finish_cell_drag(true);
        }
        displaced
    }

    /// Row identities survive a hidden projection, but it has no selected cells.
    pub fn has_selection(&self) -> bool {
        self.rows > 0
            && self.displayed_count() > 0
            && (self.selection == Selection::Cells || self.has_row_selection())
    }

    pub(in crate::data_grid) fn all_selected(&self) -> bool {
        self.selection == Selection::Rows
            && self.rows > 0
            && self.row_selection.rows.len() == self.rows as usize
    }

    pub(in crate::data_grid) fn toggle_select_all(&mut self) {
        self.toggle_select_all_rows();
    }

    pub fn clear_selection(&mut self) {
        self.drag_selection = None;
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        self.selection = Selection::None;
        self.anchor = self.focus;
        self.mark_detail_owner_change(before);
    }

    pub fn nudge(&mut self, dr: i32, dc: i32, extend: bool) {
        let count = self.displayed_count();
        if self.editing || self.rows == 0 || count == 0 {
            return;
        }
        let row = self.selected_row().unwrap_or(self.focus.0);
        let r = (row as i32 + dr).clamp(0, self.rows as i32 - 1) as u32;
        let position = self.displayed_index(self.focus.1).unwrap_or(0);
        let next = (position as i32 + dc).clamp(0, count as i32 - 1) as u32;
        let Some(c) = self.displayed_raw(next) else {
            return;
        };
        let before = self.detail_owner_row();
        self.focus = (r, c);
        if !extend || self.selection != Selection::Cells {
            self.anchor = (r, c);
        }
        self.clear_row_selection_state();
        self.selection = Selection::Cells;
        self.mark_detail_owner_change(before);
        if !self.is_projected() {
            self.reveal_focus();
        }
    }

    pub fn rect(&self) -> (u32, u32, u32, u32) {
        if let Some(row) = self.selected_row() {
            return (row, row, 0, self.cols.saturating_sub(1));
        }
        if self.is_row_selection() {
            let first = self.row_selection.rows.first().copied().unwrap_or(0);
            let last = self.row_selection.rows.last().copied().unwrap_or(first);
            return (first, last, 0, self.cols.saturating_sub(1));
        }
        let r0 = self.anchor.0.min(self.focus.0);
        let r1 = self.anchor.0.max(self.focus.0);
        let c0 = self.anchor.1.min(self.focus.1);
        let c1 = self.anchor.1.max(self.focus.1);
        (r0, r1, c0, c1)
    }

    pub fn covers(&self, row: u32, col: u32) -> bool {
        if !self.has_selection() || self.displayed_index(col).is_none() {
            return false;
        }
        if self.is_row_selection() {
            return self.row_selection.rows.contains(&row);
        }
        let (r0, r1, c0, c1) = self.rect();
        row >= r0 && row <= r1 && col >= c0 && col <= c1
    }
}
