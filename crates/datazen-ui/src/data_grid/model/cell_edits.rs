//! Local cell drafts, inline editor transitions and owner-checked Quick Look staging.
use super::{CellDraft, DataGrid, QuickLookWrite, Selection};
use datazen_ui_api::NativeCellCopyKind;
use rune::TextEdit;
use std::borrow::Cow;

impl DataGrid {
    pub fn set_editable(&mut self, editable: bool) {
        self.editable = editable;
        if !self.is_editable() {
            self.editing = false;
            self.editor.focused = false;
        }
    }

    pub fn is_editable(&self) -> bool {
        self.editable && self.source_complete
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn begin_edit(&mut self) {
        if !self.is_editable()
            || self.rows == 0
            || self.displayed_index(self.focus.1).is_none()
            || self.is_row_selection()
            || self.binary_edits.contains_key(&self.focus)
        {
            return;
        }
        if self.editing {
            self.commit_edit();
        }
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        self.selection = Selection::Cells;
        self.mark_detail_owner_change(before);
        self.editor = TextEdit::new(self.cell(self.focus.0, self.focus.1));
        self.editor.focused = true;
        self.editing = true;
    }

    /// Cancel the transient cell editor without changing its staged or source value.
    pub fn cancel_edit(&mut self) {
        self.editing = false;
        self.editor.focused = false;
    }

    pub fn commit_edit(&mut self) {
        if !self.editing {
            return;
        }
        // The typed editor only stages values through its validated key handler.
        // Selection changes also call this method and must not stage raw dates.
        if super::super::temporal_edit::kind(self, self.focus).is_some() {
            self.cancel_edit();
            return;
        }
        self.stage_local_text(self.focus, self.editor.text.clone());
        self.editing = false;
        // The editor element is about to unmount; an editor that keeps the IME
        // focus eats Command keys that belong to the grid (copy, select-all).
        self.editor.focused = false;
    }

    fn stage_local_text(&mut self, cell: (u32, u32), value: String) {
        self.stage_local_value(cell, Some(value));
    }

    pub(super) fn stage_local_value(&mut self, cell: (u32, u32), value: Option<String>) {
        if self.source_complete && !self.binary_edits.contains_key(&cell) {
            self.store_draft(cell, value, false);
        }
    }

    pub(super) fn store_draft(
        &mut self,
        cell: (u32, u32),
        value: Option<String>,
        requires_typed_page: bool,
    ) {
        let requires_typed_page = requires_typed_page
            || self
                .edits
                .get(&cell)
                .is_some_and(|draft| draft.requires_typed_page);
        self.edits.insert(
            cell,
            CellDraft {
                value,
                requires_typed_page,
            },
        );
    }

    pub(crate) fn has_typed_page_edits(&self) -> bool {
        self.edits.values().any(|draft| draft.requires_typed_page)
    }

    pub(in crate::data_grid) fn commit_temporal_edit(&mut self, text: &str) {
        if self.editing && self.is_editable() {
            self.stage_temporal_edit(self.focus, text);
            self.cancel_edit();
        }
    }

    pub(in crate::data_grid) fn stage_temporal_edit(&mut self, cell: (u32, u32), text: &str) {
        if self.source_complete {
            self.store_draft(cell, (!text.is_empty()).then(|| text.to_owned()), false);
        }
    }

    pub(super) fn original_edit_text(&self, row: u32, col: u32) -> Option<Cow<'_, str>> {
        let row = self.original_row(row);
        let kind = self
            .cell_copy_kinds
            .get(row)
            .and_then(|cells| cells.get(col as usize));
        if matches!(kind, Some(NativeCellCopyKind::Null)) {
            None
        } else {
            Some(self.source_text(row, col))
        }
    }

    pub(super) fn original_edit_value(&self, row: u32, col: u32) -> Option<String> {
        self.original_edit_text(row, col).map(Cow::into_owned)
    }

    pub(in crate::data_grid) fn is_table_null(&self, row: u32, col: u32) -> bool {
        if self.binary_edits.contains_key(&(row, col)) {
            return false;
        }
        match self.edits.get(&(row, col)) {
            Some(draft) => draft.value.is_none(),
            None => matches!(
                self.cell_copy_kinds
                    .get(self.original_row(row))
                    .and_then(|cells| cells.get(col as usize)),
                Some(NativeCellCopyKind::Null)
            ),
        }
    }

    pub(crate) fn has_nullable_edits(&self) -> bool {
        self.edits.iter().any(|(&(row, col), value)| {
            value.value.is_none() || self.original_edit_text(row, col).is_none()
        })
    }

    /// Existing local draft path only. The modal independently proves the
    /// live Table lease and ticket before calling this focused staging seam.
    pub(in crate::data_grid) fn can_stage_owned_text(
        &self,
        row: u32,
        origin: QuickLookWrite,
        raw: u32,
        expected_column: &str,
        expected_source: &str,
        replacement: &str,
    ) -> bool {
        const MAX_BYTES: usize = 16 * 1024;
        let bounded_text = |value: &str| {
            value.len() <= MAX_BYTES
                && !value.contains('\0')
                && (!matches!(value.trim_start().as_bytes().first(), Some(b'{' | b'['))
                    || super::super::quick_look_structured::admits_structure(value))
        };
        let live_origin = match origin {
            QuickLookWrite::Selected(revision) => self.detail_row_owner() == Some((row, revision)),
            QuickLookWrite::Clicked => self.has_loaded_cell(row, raw),
        };
        live_origin
            && self.is_editable()
            && self.read_only.is_none()
            && !self.editing
            && self.displayed_index(raw).is_some()
            && !self.pk.is_empty()
            && self.column_name(raw) == Some(expected_column)
            && !self.is_primary_key(expected_column)
            && self
                .column_type(raw)
                .is_some_and(|ty| ty.eq_ignore_ascii_case("TEXT"))
            && bounded_text(expected_source)
            && bounded_text(replacement)
            && matches!(self.detail_value(row, raw),
                crate::components::data_table::detail_panel::OwnedValue::Text(text) if text == expected_source)
    }

    pub(in crate::data_grid) fn stage_owned_quick_look_text(
        &mut self,
        row: u32,
        origin: QuickLookWrite,
        raw: u32,
        expected_column: &str,
        expected_source: &str,
        replacement: String,
    ) -> bool {
        if !self.can_stage_owned_text(
            row,
            origin,
            raw,
            expected_column,
            expected_source,
            &replacement,
        ) {
            return false;
        }
        if replacement != expected_source {
            self.stage_local_text((row, raw), replacement);
        }
        true
    }

    pub(in crate::data_grid) fn has_unfinished_interaction(&self) -> bool {
        self.editing
            || !self.edits.is_empty()
            || !self.binary_edits.is_empty()
            || !self.deleted_rows.is_empty()
            || self.drag_selection.is_some()
    }

    /// Paste TSV with the focus cell as the top-left. Cells outside the grid are dropped.
    pub fn paste_tsv(&mut self, text: &str) {
        if !self.source_complete || self.is_row_selection() {
            return;
        }
        if self.editing {
            self.commit_edit();
        }
        let (row0, col0) = self.focus;
        let Some(start) = self.displayed_index(col0) else {
            return;
        };
        for (dr, line) in text.split('\n').enumerate() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            for (dc, value) in line.split('\t').enumerate() {
                let Some(row) = (row0 as usize).checked_add(dr) else {
                    continue;
                };
                let Some(col) = (start as usize)
                    .checked_add(dc)
                    .and_then(|index| u32::try_from(index).ok())
                    .and_then(|at| self.displayed_raw(at))
                else {
                    continue;
                };
                if row < self.rows as usize {
                    self.stage_local_text((row as u32, col), value.to_owned());
                }
            }
        }
    }
}
