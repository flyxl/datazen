//! Original cell, column, typing, NULL and copy provenance of loaded snapshots.
use super::{bounded_detail_text, DataGrid};
use datazen_ui_api::NativeCellCopyKind;

impl DataGrid {
    pub(crate) fn original_row(&self, row: u32) -> usize {
        self.result_rows
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .copied()
            .unwrap_or(row as usize)
    }

    /// No generated demo fallback: metadata actions must be attached to an actual loaded cell.
    pub(in crate::data_grid) fn has_loaded_cell(&self, row: u32, column: u32) -> bool {
        self.source
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .and_then(|cells| cells.get(column as usize))
            .is_some()
    }

    pub(in crate::data_grid) fn has_detail_provenance(&self) -> bool {
        self.cell_copy_kinds.iter().any(|row| !row.is_empty())
    }

    pub(in crate::data_grid) fn detail_value(
        &self,
        row: u32,
        col: u32,
    ) -> crate::components::data_table::detail_panel::OwnedValue<'_> {
        use crate::components::data_table::detail_panel::OwnedValue;
        let value = self
            .source
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .and_then(|cells| cells.get(col as usize));
        let kind = self
            .cell_copy_kinds
            .get(row as usize)
            .and_then(|cells| cells.get(col as usize));
        if let Some(draft) = self.edits.get(&(row, col)) {
            // The selected TEXT draft is visible as a draft, never as a
            // confirmed transport value (no Quick Look or raw copy authority).
            let confirmed_text = matches!(kind, Some(NativeCellCopyKind::Text))
                || matches!(kind, Some(NativeCellCopyKind::Null))
                    && value.is_some_and(String::is_empty);
            if self
                .table_detail_row()
                .is_some_and(|owner| owner.row == row)
                && self.is_editable()
                && self.read_only.is_none()
                && value.is_some()
                && confirmed_text
                && self
                    .column_type(col)
                    .is_some_and(|ty| ty.eq_ignore_ascii_case("TEXT"))
            {
                return match &draft.value {
                    Some(draft) if bounded_detail_text(draft) => OwnedValue::StagedText(draft),
                    None => OwnedValue::StagedNull,
                    _ => OwnedValue::Unavailable,
                };
            }
            return OwnedValue::Unavailable;
        }
        match (kind, value) {
            (Some(NativeCellCopyKind::Text), Some(value)) => OwnedValue::Text(value),
            (Some(NativeCellCopyKind::Scalar), Some(value)) => OwnedValue::Scalar(value),
            (Some(NativeCellCopyKind::BinaryPreview(bytes)), Some(_))
                if self
                    .column_type(col)
                    .is_some_and(|ty| ty.eq_ignore_ascii_case("BLOB"))
                    && bytes.len() <= datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES =>
            {
                OwnedValue::BinarySize(bytes.len())
            }
            (Some(NativeCellCopyKind::Null), Some(value)) if value.is_empty() => OwnedValue::Null,
            _ => OwnedValue::Unavailable,
        }
    }

    /// Query results' raw ordinal and original row are authoritative even
    /// when the result grid is filtered. A missing cell or missing NULL
    /// evidence for an empty string is not a fabricated value.
    pub(in crate::data_grid) fn query_detail_value(
        &self,
        original_row: usize,
        raw: u32,
    ) -> crate::components::data_table::detail_panel::OwnedValue<'_> {
        use crate::components::data_table::detail_panel::OwnedValue;
        let Some(value) = self
            .source
            .as_ref()
            .and_then(|rows| rows.get(original_row))
            .and_then(|row| row.get(raw as usize))
        else {
            return OwnedValue::Unavailable;
        };
        match self
            .result_nulls
            .get(original_row)
            .and_then(|row| row.get(raw as usize))
        {
            Some(true) => OwnedValue::Null,
            Some(false) => OwnedValue::Scalar(value),
            None if !value.is_empty() => OwnedValue::Scalar(value),
            None => OwnedValue::Unavailable,
        }
    }

    /// Only original bytes on a claimed selected row/visible raw column;
    /// no fallback to the grid's display conversion or clipboard channel.
    pub(in crate::data_grid) fn detail_binary(
        &self,
        row: u32,
        revision: u64,
        raw: u32,
    ) -> Option<&[u8]> {
        if self.detail_row_owner() != Some((row, revision)) {
            return None;
        }
        self.grid_binary(row, raw)
    }

    // Grid Middle has its own clicked-cell generation proof; this accessor
    // intentionally does not substitute or move the Detail selection.
    pub(in crate::data_grid) fn grid_binary(&self, row: u32, raw: u32) -> Option<&[u8]> {
        if self.displayed_index(raw).is_none()
            || self.edits.contains_key(&(row, raw))
            || self.binary_edits.contains_key(&(row, raw))
            || !self.has_loaded_cell(row, raw)
            || !self
                .column_type(raw)
                .is_some_and(|ty| ty.eq_ignore_ascii_case("BLOB"))
        {
            return None;
        }
        let NativeCellCopyKind::BinaryPreview(bytes) =
            self.cell_copy_kinds.get(row as usize)?.get(raw as usize)?
        else {
            return None;
        };
        (bytes.len() <= datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES).then_some(bytes.as_ref())
    }

    #[cfg(test)]
    pub(in crate::data_grid) fn temporal_paint_has_typed_page(&self) -> bool {
        self.result_rows.is_none()
            && self.rows > 0
            && self.cols > 0
            && self.cell_copy_kinds.len() == self.rows as usize
    }

    pub(in crate::data_grid) fn temporal_paint_source_text(
        &self,
        row: u32,
        col: u32,
    ) -> Option<&str> {
        if self.edits.contains_key(&(row, col))
            || self.displayed_index(col).is_none()
            || !matches!(
                self.cell_copy_kinds.get(row as usize)?.get(col as usize)?,
                NativeCellCopyKind::Text
            )
        {
            return None;
        }
        self.source
            .as_ref()?
            .get(row as usize)?
            .get(col as usize)
            .map(String::as_str)
    }

    pub(in crate::data_grid) fn copy_source_cell(&self, row: u32, col: u32) -> Option<&str> {
        if self.edits.contains_key(&(row, col)) || self.binary_edits.contains_key(&(row, col)) {
            return None;
        }
        let raw = self.source.as_ref()?.get(row as usize)?.get(col as usize)?;
        match self.cell_copy_kinds.get(row as usize)?.get(col as usize)? {
            NativeCellCopyKind::Text => Some(raw.as_str()),
            // React's explicit Copy maps SQL NULL to empty clipboard text, not "NULL".
            NativeCellCopyKind::Null if raw.is_empty() => Some(""),
            _ => None,
        }
    }

    pub(in crate::data_grid) fn primary_key_columns(&self) -> &[String] {
        &self.pk
    }

    pub fn column_name(&self, col: u32) -> Option<&str> {
        self.columns.get(col as usize).map(String::as_str)
    }

    /// Only the current native table delivery can supply declared types.
    pub(crate) fn column_type(&self, col: u32) -> Option<&str> {
        self.column_types
            .get(col as usize)
            .map(String::as_str)
            .filter(|ty| !ty.trim().is_empty())
    }

    /// The exact driver type from the selected native query receipt, without
    /// any inference from rendered text. Legacy and malformed results give None.
    pub fn query_column_type(&self, col: u32) -> Option<&str> {
        self.query_column_types
            .get(col as usize)
            .map(String::as_str)
            .filter(|name| !name.trim().is_empty())
    }

    pub(crate) fn set_query_column_types(&mut self, types: Vec<String>) {
        // Do not attach a partial header by position.
        self.query_column_types = if types.len() == self.columns.len() {
            types
        } else {
            Vec::new()
        };
    }

    pub(crate) fn is_declared_numeric(&self, col: u32) -> bool {
        self.numeric_columns
            .get(col as usize)
            .copied()
            .unwrap_or(false)
    }

    /// The column's index on the loaded page, by name.
    pub(crate) fn column_index(&self, name: &str) -> Option<u32> {
        self.columns
            .iter()
            .position(|column| column == name)
            .map(|index| index as u32)
    }

    pub(crate) fn set_result_nulls(&mut self, nulls: Vec<Vec<bool>>) {
        self.result_nulls = nulls;
    }

    pub(crate) fn is_result_null(&self, row: usize, column: u32) -> bool {
        self.result_nulls
            .get(row)
            .and_then(|cells| cells.get(column as usize))
            .copied()
            .unwrap_or(false)
    }

    pub(crate) fn patch_result_cell(&mut self, row: usize, col: u32, value: String, is_null: bool) {
        if let Some(cell) = self
            .source
            .as_mut()
            .and_then(|rows| rows.get_mut(row))
            .and_then(|cells| cells.get_mut(col as usize))
        {
            *cell = value;
        }
        if let Some(cell) = self
            .result_nulls
            .get_mut(row)
            .and_then(|cells| cells.get_mut(col as usize))
        {
            *cell = is_null;
        }
    }
}
