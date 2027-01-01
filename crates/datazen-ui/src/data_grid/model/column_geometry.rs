//! Column widths, projected coordinates and horizontal viewport windows.
//! Raw identity remains in the display projection; no cell data or edit
//! state is copied to compute geometry.
use super::{DataGrid, COL_W, COL_WINDOW, MIN_COL_W};

impl DataGrid {
    pub fn origin_col(&self) -> u32 {
        self.origin_col
    }

    pub fn scroll_x(&self) -> rune::Live<f32> {
        self.scroll_x.clone()
    }

    pub(in crate::data_grid) fn table_scroll_y(&self) -> rune::Live<f32> {
        self.table_scroll_y.clone()
    }

    /// A4: width of one data column in points (persisted per table).
    pub fn col_w(&self, col: u32) -> f32 {
        self.col_widths
            .get(col as usize)
            .copied()
            .unwrap_or(COL_W as u32) as f32
    }

    /// A4: set one column width in points.
    pub fn set_col_w(&mut self, col: u32, width: u32) {
        let width = width.max(MIN_COL_W);
        if self.col_widths.len() < self.cols as usize {
            self.col_widths.resize(self.cols as usize, COL_W as u32);
        }
        if let Some(slot) = self.col_widths.get_mut(col as usize) {
            *slot = width;
        }
    }

    /// A4: all column widths in order (length = cols).
    pub fn column_widths(&self) -> Vec<u32> {
        let count = self.cols as usize;
        let mut widths = Vec::with_capacity(count);
        widths.extend_from_slice(&self.col_widths[..self.col_widths.len().min(count)]);
        widths.resize(count, COL_W as u32);
        widths
    }

    /// A4: replace column widths (by index), clamped to cols.
    pub fn set_column_widths(&mut self, mut widths: Vec<u32>) {
        let count = self.cols as usize;
        widths.truncate(count);
        for width in &mut widths {
            *width = (*width).max(MIN_COL_W);
        }
        widths.resize(count, COL_W as u32);
        // Preserve the incoming allocation for real same-schema reloads,
        // without retaining a grossly oversized discarded preference.
        if widths.capacity() > count.saturating_mul(2) {
            widths.shrink_to_fit();
        }
        self.col_widths = widths;
    }

    pub(in crate::data_grid) fn table_viewport_width(&self) -> rune::Live<f32> {
        self.table_viewport_width.clone()
    }

    /// A4: x offset of a displayed data column's left edge.
    pub fn x_of_col(&self, col: u32) -> f32 {
        self.span_width(0, col)
    }

    /// A4: total width of all data columns.
    pub fn sheet_data_width(&self) -> f32 {
        self.x_of_col(self.displayed_count())
    }

    /// A4: width of a contiguous span of data columns [from, to).
    pub fn span_width(&self, from: u32, to: u32) -> f32 {
        if to <= from {
            return 0.0;
        }
        let count = self.displayed_count();
        (from.min(count)..to.min(count))
            .map(|at| self.displayed_width(at))
            .sum()
    }

    pub(super) fn displayed_width(&self, position: u32) -> f32 {
        self.displayed_raw(position)
            .map_or(0.0, |raw| self.col_w(raw))
    }

    /// Move the column window to the horizontal scroll offset. True when the window changed,
    /// so the view has to build different cells.
    pub fn sync_scroll(&mut self) -> bool {
        let x = self.scroll_x.get().max(0.0);
        let mut origin = 0u32;
        let mut acc = 0.0f32;
        let count = self.displayed_count();
        if count == 0 {
            return false;
        }
        for c in 0..count {
            let next = acc + self.displayed_width(c);
            if next > x + 0.5 {
                origin = c;
                break;
            }
            acc = next;
            origin = c.saturating_add(1).min(count.saturating_sub(1));
        }
        let origin = origin.min(count.saturating_sub(1));
        if origin == self.origin_col {
            false
        } else {
            self.origin_col = origin;
            true
        }
    }

    pub(super) fn reveal_focus(&mut self) {
        let Some(col) = self.displayed_index(self.focus.1) else {
            return;
        };
        let end = self.origin_col.saturating_add(COL_WINDOW);
        if col < self.origin_col || col >= end {
            self.origin_col = col.saturating_sub(COL_WINDOW / 2);
            self.scroll_x.set(self.x_of_col(self.origin_col));
        }
    }

    pub(in crate::data_grid) fn projected_key_reveal(
        &self,
        pinned: u32,
        gutter: f32,
        viewport: f32,
        current: f32,
    ) -> Option<f32> {
        if !self.is_projected() || viewport <= 0.0 {
            return None;
        }
        let position = self.displayed_index(self.focus.1)?;
        if position < pinned {
            return None;
        }
        let visible_left = if pinned > 0 {
            gutter + self.x_of_col(pinned)
        } else {
            0.0
        };
        let left = gutter + self.x_of_col(position);
        let right = left + self.displayed_width(position);
        if left < current + visible_left {
            Some((left - visible_left).max(0.0))
        } else if right > current + viewport {
            Some((right - viewport).max(0.0))
        } else {
            None
        }
    }
    /// Legacy Query/Sync/demo shape: the first column and the existing window.
    pub fn built_columns(&self) -> Vec<u32> {
        self.built_columns_with_pin(1, None)
    }

    /// Sorted union of leading displayed positions and the virtual window.
    /// The renderer resolves each position to its raw identity before binding.
    pub(in crate::data_grid) fn built_columns_with_pin(&self, pinned: u32, viewport: Option<f32>) -> Vec<u32> {
        let count = self.displayed_count();
        let pinned = pinned.min(count);
        let origin = self.origin_col.min(count.saturating_sub(1));
        // A measured viewport can fit more than twelve 40pt persisted columns.
        // Keep the partially visible end plus one column of horizontal overscan.
        let window = viewport.map_or(COL_WINDOW, |width| {
            (((width.max(0.0) / MIN_COL_W as f32).ceil() as u32).saturating_add(2)).max(COL_WINDOW)
        });
        let start = origin.max(pinned);
        let end = origin.saturating_add(window).min(count);
        (0..pinned).chain(start..end).collect()
    }
}

#[cfg(test)]
mod tests;
