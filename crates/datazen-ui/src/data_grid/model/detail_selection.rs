//! Actual Table Details selection and local TEXT staging. The strict
//! single-row owner used by Query Details, Quick Look and row export is
//! deliberately separate from this Table-only representative.
use super::{bounded_detail_text, DataGrid};
use crate::components::data_table::detail_panel::OwnedValue;
use datazen_ui_api::NativeCellCopyKind;
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(in crate::data_grid) struct TableDetailRow {
    pub row: u32,
    pub revision: u64,
    pub count: usize,
    anchored: bool,
}

impl DataGrid {
    pub(in crate::data_grid) fn table_detail_row(&self) -> Option<TableDetailRow> {
        if let Some((row, revision)) = self.detail_row_owner() {
            return Some(TableDetailRow {
                row,
                revision,
                count: 1,
                anchored: true,
            });
        }
        let count = self.selected_row_count();
        if count < 2 || !self.has_selection() {
            return None;
        }
        // A toggle-off or Select All can leave no currently selected anchor.
        // Show a deterministic selected row, but do not authorize a bulk edit
        // from an ambiguous or removed representative.
        let anchor = self
            .row_selection
            .anchor
            .filter(|row| self.row_selection.rows.contains(row));
        let row = anchor.or_else(|| self.row_selection.rows.first().copied())?;
        Some(TableDetailRow {
            row,
            revision: self.detail_row_revision,
            count,
            anchored: anchor.is_some(),
        })
    }

    /// An exact set of real, non-NULL original primary keys is necessary for
    /// a bulk copy. Verify the complete loaded page so a selected key does
    /// not silently address an identical unselected row. Borrow the values;
    /// this proof does not create a second row/identity store.
    pub(in crate::data_grid) fn detail_inline_keys_valid(&self, row: u32, revision: u64) -> bool {
        let Some(owner) = self
            .table_detail_row()
            .filter(|owner| owner.row == row && owner.revision == revision)
        else {
            return false;
        };
        if owner.count == 1 {
            return true; // Preserve the existing strict single-row path.
        }
        if !owner.anchored
            || !self.source_complete
            || self.result_rows.is_some()
            || self.pk.is_empty()
        {
            return false;
        }
        let Some(source) = self.source.as_ref() else {
            return false;
        };
        let Some(keys) = self
            .pk
            .iter()
            .map(|name| {
                let index = self.column_index(name)?;
                (self.columns.iter().filter(|column| *column == name).count() == 1).then_some(index)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if keys.iter().copied().collect::<HashSet<_>>().len() != keys.len() {
            return false;
        }
        // A staged PK edit or row deletion is not fresh source authority.
        if self.row_selection.rows.iter().any(|&row| {
            row as usize >= source.len()
                || self.has_staged_row_deletion(row)
                || keys.iter().any(|&column| {
                    self.edits.contains_key(&(row, column))
                        || self.binary_edits.contains_key(&(row, column))
                })
        }) {
            return false;
        }
        let mut identities = HashSet::with_capacity(source.len());
        for (row, values) in source.iter().enumerate() {
            let Some(identity) = keys
                .iter()
                .map(|&column| {
                    let kind = self.cell_copy_kinds.get(row)?.get(column as usize)?;
                    if !matches!(kind, NativeCellCopyKind::Text | NativeCellCopyKind::Scalar) {
                        return None;
                    }
                    values.get(column as usize).map(String::as_str)
                })
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            if !identities.insert(identity) {
                return false;
            }
        }
        true
    }

    fn inline_row_source(&self, row: u32, raw: u32) -> Option<Option<&str>> {
        if self.has_staged_row_deletion(row)
            || self.edits.contains_key(&(row, raw))
            || self.binary_edits.contains_key(&(row, raw))
        {
            return None;
        }
        match self.detail_value(row, raw) {
            OwnedValue::Text(text) if bounded_detail_text(text) => Some(Some(text)),
            OwnedValue::Null => Some(None),
            _ => None,
        }
    }

    /// Outer None is no writable evidence; inner None is a delivered SQL NULL.
    /// All members must be valid before any of them receives a local draft.
    pub(in crate::data_grid) fn owned_inline_text_source(
        &self,
        row: u32,
        revision: u64,
        raw: u32,
    ) -> Option<Option<&str>> {
        let owner = self.table_detail_row()?;
        let name = self.column_name(raw)?;
        if owner.row != row
            || owner.revision != revision
            || !owner.anchored
            || !self.is_editable()
            || self.read_only.is_some()
            || self.editing
            || self.displayed_index(raw).is_none()
            || self.pk.is_empty()
            || name.is_empty()
            || self.is_primary_key(name)
            || !self
                .column_type(raw)
                .is_some_and(|ty| ty.eq_ignore_ascii_case("TEXT"))
        {
            return None;
        }
        if owner.count > 1
            && self
                .row_selection
                .rows
                .iter()
                .any(|&member| self.inline_row_source(member, raw).is_none())
        {
            return None;
        }
        self.inline_row_source(row, raw)
    }

    /// React's unchanged/empty/null behavior is applied to the selected
    /// representative; a changed value is copied into the exact set of valid
    /// selected rows only. All validation precedes local staging, so a failed
    /// member cannot create a partial write intent. The ordinary Pending
    /// Changes commit path still owns every database write.
    pub(in crate::data_grid) fn stage_owned_inline_text(
        &mut self,
        row: u32,
        revision: u64,
        raw: u32,
        name: &str,
        expected: Option<&str>,
        replacement: String,
    ) -> bool {
        if self.column_name(raw) != Some(name)
            || self.owned_inline_text_source(row, revision, raw) != Some(expected)
            || !self.detail_inline_keys_valid(row, revision)
            || !bounded_detail_text(&replacement)
        {
            return false;
        }
        if replacement == expected.unwrap_or_default() {
            return true;
        }
        let value = (!replacement.is_empty()).then_some(replacement);
        if self.selected_row_count() > 1 {
            let mut changes: Vec<_> = self
                .row_selection
                .rows
                .iter()
                .copied()
                .filter(|&member| self.inline_row_source(member, raw) != Some(value.as_deref()))
                .collect();
            if let Some(last) = changes.pop() {
                for member in changes {
                    self.stage_local_value((member, raw), value.clone());
                }
                self.stage_local_value((last, raw), value);
            }
        } else {
            self.stage_local_value((row, raw), value);
        }
        true
    }
}

#[cfg(test)]
mod tests;
