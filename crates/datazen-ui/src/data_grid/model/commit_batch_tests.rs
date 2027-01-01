//! Historical ordered write DTO is the oracle; the comparison does not
//! confer write authority or replace actual Host/Core review.
use super::{
    pending_counts_tests::{loaded, median, staged},
    DataGrid,
};
use std::hint::black_box;

impl DataGrid {
    pub(super) fn legacy_commit_batch(&self) -> Option<datazen_ui_api::CellEditBatch> {
        let table = self.table_label().to_owned();
        if table.is_empty() || !self.source_complete {
            return None;
        }
        let mut staged: Vec<_> = self.edits.iter().collect();
        staged.sort_by_key(|(&cell, _)| cell);
        let mut rows: Vec<_> = self.deleted_rows.values().cloned().collect();
        let mut requires_typed_page = false;
        for (&(row, col), value) in staged {
            if self.deleted_rows.contains_key(&row) {
                continue;
            }
            let column = self.column_name(col)?.to_owned();
            let original = self.original_edit_value(row, col);
            if original == value.value {
                continue;
            }
            let entry = self.legacy_row_edit_entry(&mut rows, row);
            requires_typed_page |= value.requires_typed_page;
            entry.changes.push((column, original, value.value.clone()));
        }
        for (&(row, _), edit) in &self.binary_edits {
            if !self.deleted_rows.contains_key(&row) {
                self.legacy_row_edit_entry(&mut rows, row)
                    .binary_changes
                    .push(edit.clone());
            }
        }
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|row| row.index);
        Some(datazen_ui_api::CellEditBatch {
            table,
            page: self.page,
            page_size: self.page_size,
            sort: self.sort_name(),
            filter: None,
            rows,
            requires_typed_page,
        })
    }

    fn legacy_row_edit_entry<'a>(
        &self,
        rows: &'a mut Vec<datazen_ui_api::RowEdit>,
        row: u32,
    ) -> &'a mut datazen_ui_api::RowEdit {
        let at = match rows.iter().position(|edit| edit.index == row) {
            Some(at) => at,
            None => {
                let identity = self
                    .pk
                    .iter()
                    .map(|name| {
                        let value = self
                            .column_index(name)
                            .map(|index| self.original(row, index))
                            .unwrap_or_default();
                        (name.clone(), value)
                    })
                    .collect();
                rows.push(datazen_ui_api::RowEdit {
                    index: row,
                    identity,
                    changes: Vec::new(),
                    delete_originals: None,
                    binary_changes: Vec::new(),
                });
                rows.len() - 1
            }
        };
        &mut rows[at]
    }
}

#[test]
fn indexed_commit_batch_matches_prior_ordered_dto_for_actual_model() {
    for size in [25, 500, 5000] {
        let mut grid = staged(size);
        // A second deletion checks sorted interleaving with updates, rather
        // than treating deletion rows as a special prefix/suffix.
        grid.select_row(1);
        let deletion = grid.deletion_candidates().unwrap();
        assert!(grid.stage_row_deletions(deletion));
        let expected = grid.legacy_commit_batch().unwrap();
        assert_eq!(grid.commit_batch(), Some(expected.clone()));
        assert!(expected
            .rows
            .windows(2)
            .all(|rows| rows[0].index < rows[1].index));
        assert_eq!(
            expected
                .rows
                .iter()
                .filter(|row| row.delete_originals.is_some())
                .count(),
            2
        );
        assert!(expected
            .rows
            .iter()
            .any(|row| !row.binary_changes.is_empty()));
        assert!(expected.requires_typed_page);
    }
}

#[test]
fn indexed_commit_batch_preserves_composite_keys_raw_null_empty_and_invalid_gates() {
    let mut grid = loaded(25);
    grid.pk = vec!["id".into(), "other".into()];
    grid.store_draft((3, 1), Some(String::new()), true);
    grid.store_draft((0, 1), Some(String::new()), false);
    grid.store_draft((2, 1), None, false);
    let expected = grid.legacy_commit_batch().unwrap();
    assert_eq!(grid.commit_batch(), Some(expected.clone()));
    assert_eq!(
        expected.rows[0].identity,
        vec![
            ("id".into(), "0".into()),
            ("other".into(), "other-0".into())
        ]
    );
    assert_eq!(
        expected.rows[0].changes,
        vec![("note".into(), None, Some(String::new()))]
    );
    assert!(expected.rows[1]
        .changes
        .iter()
        .any(|(_, _, value)| value.is_none()));
    assert!(expected.requires_typed_page);
    grid.store_draft((0, 999), Some("invalid".into()), true);
    assert_eq!(grid.commit_batch(), grid.legacy_commit_batch());
    assert!(grid.commit_batch().is_none());
    grid.source_complete = false;
    assert_eq!(grid.commit_batch(), grid.legacy_commit_batch());
    let mut grid = loaded(25);
    grid.table = Some(String::new());
    grid.store_draft((0, 1), Some("filled".into()), false);
    assert_eq!(grid.commit_batch(), grid.legacy_commit_batch());
    assert!(grid.commit_batch().is_none());
}

#[test]
#[ignore = "explicit isolated same-build commit DTO grouping microbenchmark; not a functional gate"]
fn measure_commit_batch_indexed_row_grouping() {
    for size in [25, 500, 5000] {
        let grid = staged(size);
        let expected = grid.legacy_commit_batch().unwrap();
        assert_eq!(grid.commit_batch(), Some(expected.clone()));
        let before = median(|| {
            black_box(black_box(&grid).legacy_commit_batch());
        });
        let after = median(|| {
            black_box(black_box(&grid).commit_batch());
        });
        println!(
            "rows={size} output_rows={} before_median_us={:.3} after_median_us={:.3}",
            expected.rows.len(),
            before.as_secs_f64() * 1e6,
            after.as_secs_f64() * 1e6
        );
    }
}
