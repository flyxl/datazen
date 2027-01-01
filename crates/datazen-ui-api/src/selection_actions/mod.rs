//! Row selection and the anchor for the next Shift interaction.
//! Cell rectangles and drag state are owned by the data grid.
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionOpts {
    pub multi: bool,
    pub range: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowSelection {
    pub rows: BTreeSet<u32>,
    pub anchor: Option<u32>,
}

impl RowSelection {
    pub fn select(&mut self, index: u32, opts: SelectionOpts) {
        if let Some(last) = self.anchor.filter(|_| opts.range) {
            self.rows.extend(last.min(index)..=last.max(index));
        } else if opts.multi {
            if !self.rows.remove(&index) {
                self.rows.insert(index);
            }
        } else if !opts.range && self.rows.len() == 1 && self.rows.contains(&index) {
            self.rows.clear();
            self.anchor = None;
            return;
        } else {
            self.rows.clear();
            self.rows.insert(index);
        }
        // Even a modifier-click that deselects a row moves the range anchor.
        self.anchor = Some(index);
    }

    pub fn toggle_all(&mut self, row_count: u32) {
        if self.rows.len() == row_count as usize {
            self.rows.clear();
        } else {
            self.rows = (0..row_count).collect();
        }
        self.anchor = None;
    }
}

#[cfg(test)]
mod tests;
