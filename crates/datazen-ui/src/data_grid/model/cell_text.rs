//! Cell text for display, search and copying. Only generated values need
//! owned storage while scanning a page.
use super::DataGrid;
use std::{borrow::Cow, ops::Range};

impl DataGrid {
    pub fn cell(&self, row: u32, col: u32) -> String {
        self.cell_text(row, col).into_owned()
    }

    pub(crate) fn cell_text(&self, row: u32, col: u32) -> Cow<'_, str> {
        if let Some(edit) = self.binary_edits.get(&(row, col)) {
            return Cow::Owned(
                crate::i18n::t("detail.binaryByteCount")
                    .replace("{count}", &edit.replacement.len().to_string()),
            );
        }
        if let Some(value) = self.edits.get(&(row, col)) {
            return Cow::Borrowed(value.as_deref().unwrap_or_default());
        }
        self.source_text(self.original_row(row), col)
    }

    /// The loaded page's value at a cell, or the demo fallback.
    pub fn original(&self, row: u32, col: u32) -> String {
        self.unfiltered_cell(self.original_row(row), col)
    }

    pub(crate) fn unfiltered_cell(&self, row: usize, col: u32) -> String {
        self.source_text(row, col).into_owned()
    }

    fn source_text(&self, row: usize, col: u32) -> Cow<'_, str> {
        match self
            .source
            .as_ref()
            .and_then(|rows| rows.get(row))
            .and_then(|record| record.get(col as usize))
        {
            Some(cell) => Cow::Borrowed(cell),
            None => Cow::Owned(format!("r{row}c{col}")),
        }
    }

    pub fn copy_tsv(&self) -> String {
        if !self.has_selection() {
            return String::new();
        }
        if self.is_row_selection() {
            return self.rows_tsv(
                self.row_selection.rows.iter().copied(),
                0..self.displayed_count(),
            );
        }
        let (r0, r1, c0, c1) = self.rect();
        self.rows_tsv(r0..=r1, self.displayed_range(c0, c1))
    }

    fn rows_tsv(&self, rows: impl Iterator<Item = u32>, positions: Range<u32>) -> String {
        let columns: Vec<_> = positions.filter_map(|at| self.displayed_raw(at)).collect();
        let mut output = String::new();
        for (i, row) in rows.enumerate() {
            if i > 0 {
                output.push('\n');
            }
            for (j, &col) in columns.iter().enumerate() {
                if j > 0 {
                    output.push('\t');
                }
                output.push_str(&self.cell_text(row, col));
            }
        }
        output
    }
}
