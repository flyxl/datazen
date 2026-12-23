//! Binary drafts keep the exact loaded and replacement bytes separate from grid text.
use std::sync::Arc;

use super::DataGrid;
use crate::support::cell_types::{resolve_cell_type, CellType};
use datazen_ui_api::{BinaryCellEdit, BinaryCellOriginal, NativeCellCopyKind};

impl DataGrid {
    pub(in crate::data_grid) fn binary_edit_source(
        &self,
        row: u32,
        column: u32,
    ) -> Option<(String, BinaryCellOriginal)> {
        let name = self.column_name(column)?;
        if !self.is_editable()
            || self.read_only_reason().is_some()
            || self.primary_key_columns().is_empty()
            || self.is_primary_key(name)
            || self.has_staged_row_deletion(row)
            || !self.has_loaded_cell(row, column)
            || self.edits.contains_key(&(row, column))
            || resolve_cell_type(self.column_type(column), None) != CellType::Bytes
        {
            return None;
        }
        let original = match self
            .cell_copy_kinds
            .get(self.original_row(row))?
            .get(column as usize)?
        {
            NativeCellCopyKind::Null => BinaryCellOriginal::Null,
            NativeCellCopyKind::BinaryPreview(bytes) => {
                BinaryCellOriginal::Bytes(Arc::clone(bytes))
            }
            _ => BinaryCellOriginal::Unavailable,
        };
        Some((name.to_owned(), original))
    }

    pub(in crate::data_grid) fn staged_binary(&self, row: u32, column: u32) -> Option<&Arc<[u8]>> {
        self.binary_edits
            .get(&(row, column))
            .map(|edit| &edit.replacement)
    }

    pub(in crate::data_grid) fn stage_binary_file(
        &mut self,
        row: u32,
        column: u32,
        replacement: Arc<[u8]>,
    ) {
        let Some((name, original)) = self.binary_edit_source(row, column) else {
            return;
        };
        if matches!(&original, BinaryCellOriginal::Bytes(bytes) if bytes == &replacement) {
            self.binary_edits.remove(&(row, column));
        } else {
            self.binary_edits.insert(
                (row, column),
                BinaryCellEdit {
                    column: name,
                    original,
                    replacement,
                },
            );
        }
    }

    pub(crate) fn has_binary_edits(&self) -> bool {
        !self.binary_edits.is_empty()
    }
}
