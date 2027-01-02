//! Effective pending-change counts and commit DTO projection, in row order.
use super::{DataGrid, PendingDisplayCounts};
use std::collections::{BTreeMap, HashSet};

impl DataGrid {
    /// Count changed cells and staged row deletions. A deleted row replaces
    /// its cell drafts in this count until its deletion is undone.
    pub fn dirty_cells(&self) -> u32 {
        let edits = self.edits.iter().filter(|((row, col), value)| {
            !self.deleted_rows.contains_key(row)
                && self.original_edit_text(*row, *col).as_deref() != value.value.as_deref()
        });
        let binary = self
            .binary_edits
            .keys()
            .filter(|(row, _)| !self.deleted_rows.contains_key(row));
        (edits.count() + binary.count() + self.deleted_rows.len()) as u32
    }

    /// Count the same effective rows as commit_batch without creating write
    /// DTOs, original/PK Strings or binary replacements on each paint.
    /// Invalid/missing columns suppress the summary just as the batch does.
    pub(crate) fn pending_display_counts(&self) -> Option<PendingDisplayCounts> {
        if self.table_label().is_empty() || !self.source_complete {
            return None;
        }
        let mut updated = HashSet::new();
        let mut dirty = self.deleted_rows.len();
        for (&(row, col), value) in &self.edits {
            if self.deleted_rows.contains_key(&row) {
                continue;
            }
            self.column_name(col)?;
            if self.original_edit_text(row, col).as_deref() != value.value.as_deref() {
                updated.insert(row);
                dirty += 1;
            }
        }
        for &(row, _) in self.binary_edits.keys() {
            if !self.deleted_rows.contains_key(&row) {
                updated.insert(row);
                dirty += 1;
            }
        }
        // stage_row_deletions verifies the actual RowEdit, keyed by its index;
        // a staged deletion therefore suppresses that same row's cell drafts.
        let delete_rows = self
            .deleted_rows
            .values()
            .filter(|row| row.delete_originals.is_some())
            .count();
        let update_rows = updated.len() + self.deleted_rows.len() - delete_rows;
        (update_rows + delete_rows > 0).then_some(PendingDisplayCounts {
            update_rows,
            delete_rows,
            dirty_cells: dirty as u32,
        })
    }

    /// The staged edits as one batch for the commit use case: (row, column
    /// name, value), rows numbered as the loaded page numbers them.
    pub fn staged_edits(&self) -> Vec<(u32, String, String)> {
        if !self.source_complete {
            return Vec::new();
        }
        let mut edits: Vec<(u32, String, String)> = self
            .edits
            .iter()
            .filter_map(|((row, col), value)| {
                self.column_name(*col)
                    .zip(value.value.as_ref())
                    .map(|(column, value)| (*row, column.to_owned(), value.clone()))
            })
            .collect();
        edits.sort_by_key(|(row, _, _)| *row);
        edits
    }

    /// The staged edits as one commit batch (N6): each edited row addressed
    /// by the primary-key values the page showed, each change carrying the
    /// original the page loaded, to preserve the exact reviewed snapshot.
    /// A live non-key compare-and-swap is a separate Core write contract.
    pub fn commit_batch(&self) -> Option<datazen_ui_api::CellEditBatch> {
        let table = self.table_label().to_owned();
        if table.is_empty() || !self.source_complete {
            return None;
        }
        let mut staged: Vec<_> = self.edits.iter().collect();
        staged.sort_by_key(|(&cell, _)| cell);
        let mut rows = self.deleted_rows.clone();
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
            let entry = self.row_edit_entry(&mut rows, row);
            requires_typed_page |= value.requires_typed_page;
            entry.changes.push((column, original, value.value.clone()));
        }
        for (&(row, _), edit) in &self.binary_edits {
            if !self.deleted_rows.contains_key(&row) {
                self.row_edit_entry(&mut rows, row)
                    .binary_changes
                    .push(edit.clone());
            }
        }
        if rows.is_empty() {
            return None;
        }
        Some(datazen_ui_api::CellEditBatch {
            table,
            page: self.page,
            page_size: self.page_size,
            sort: self.sort_name(),
            filter: None,
            rows: rows.into_values().collect(),
            requires_typed_page,
        })
    }

    fn row_edit_entry<'a>(
        &self,
        rows: &'a mut BTreeMap<u32, datazen_ui_api::RowEdit>,
        row: u32,
    ) -> &'a mut datazen_ui_api::RowEdit {
        rows.entry(row).or_insert_with(|| {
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
            datazen_ui_api::RowEdit {
                index: row,
                identity,
                changes: Vec::new(),
                delete_originals: None,
                binary_changes: Vec::new(),
            }
        })
    }
}
