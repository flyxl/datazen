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
mod tests {
    use super::*;

    #[test]
    fn row_select_covers_range_multi_toggle_and_single_clear() {
        let mut item = RowSelection {
            anchor: Some(1),
            ..Default::default()
        };
        item.select(
            3,
            SelectionOpts {
                range: true,
                multi: false,
            },
        );
        assert_eq!(item.rows.iter().copied().collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(item.anchor, Some(3));

        let mut item = RowSelection::default();
        item.rows.insert(2);
        item.select(
            2,
            SelectionOpts {
                multi: true,
                range: false,
            },
        );
        assert!(item.rows.is_empty());
        assert_eq!(item.anchor, Some(2));

        let mut item = RowSelection::default();
        item.rows.insert(4);
        item.select(4, SelectionOpts::default());
        assert!(item.rows.is_empty());
        assert_eq!(item.anchor, None);

        let mut item = RowSelection::default();
        item.select(0, SelectionOpts::default());
        assert_eq!(item.rows.iter().copied().collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn toggle_all_selects_every_row_or_clears() {
        let mut item = RowSelection::default();
        item.toggle_all(5);
        assert_eq!(item.rows.len(), 5);
        item.toggle_all(5);
        assert!(item.rows.is_empty());
        let mut empty = RowSelection::default();
        empty.toggle_all(0);
        assert!(empty.rows.is_empty());
    }

    #[test]
    fn toggling_off_then_extending_uses_the_last_click_and_select_all_retires_it() {
        let mut item = RowSelection::default();
        let multi = SelectionOpts {
            multi: true,
            range: false,
        };
        let range = SelectionOpts {
            multi: true,
            range: true,
        };
        item.select(0, SelectionOpts::default());
        item.select(3, multi);
        item.select(3, multi);
        assert_eq!(item.rows, BTreeSet::from([0]));
        item.select(5, range);
        assert_eq!(item.rows, BTreeSet::from([0, 3, 4, 5]));
        item.toggle_all(6);
        assert_eq!(item.anchor, None);
        item.select(
            3,
            SelectionOpts {
                multi: false,
                range: true,
            },
        );
        assert_eq!(item.rows, BTreeSet::from([3]));
    }
}
