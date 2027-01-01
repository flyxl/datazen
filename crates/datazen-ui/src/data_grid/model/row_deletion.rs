//! Staged deletions owned by the original rows of the loaded table page.
use super::DataGrid;
use datazen_ui_api::RowEdit;
use std::collections::HashSet;

impl DataGrid {
    fn can_stage_row_deletions(&self) -> bool {
        self.is_editable()
            && !self.editing
            && self.read_only.is_none()
            && !self.pk.is_empty()
            && self.source.is_some()
    }

    pub(crate) fn can_delete_selection(&self) -> bool {
        if !self.can_stage_row_deletions() || !self.has_selection() {
            return false;
        }
        if let Some(selected) = self.selected_row_indices() {
            return selected
                .into_iter()
                .any(|row| !self.has_staged_row_deletion(row));
        }
        let (first, last, _, _) = self.rect();
        (first..=last).any(|row| !self.has_staged_row_deletion(row))
    }

    fn row_delete_candidate(&self, row: u32) -> Option<RowEdit> {
        if !self.can_stage_row_deletions() || row >= self.rows || self.has_staged_row_deletion(row)
        {
            return None;
        }
        let identity = self
            .pk
            .iter()
            .map(|name| {
                let column = self.column_index(name)?;
                Some((name.clone(), self.original_edit_value(row, column)?))
            })
            .collect::<Option<Vec<_>>>()?;
        let originals = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), self.original_edit_value(row, index as u32)))
            .collect();
        Some(RowEdit {
            index: row,
            identity,
            changes: Vec::new(),
            delete_originals: Some(originals),
            binary_changes: Vec::new(),
        })
    }

    pub(crate) fn deletion_candidates(&self) -> Option<Vec<RowEdit>> {
        if !self.can_delete_selection() {
            return None;
        }
        let mut selected = HashSet::new();
        if let Some(rows) = self.selected_row_indices() {
            selected.extend(rows.into_iter().map(|row| row as usize));
        } else if let Some(row) = self.selected_row() {
            selected.insert(row as usize);
        }
        let covered = if selected.is_empty() {
            let bounds = self.rect();
            Some((bounds.0 as usize..=bounds.1 as usize).collect())
        } else {
            None
        };
        let mut identities = HashSet::new();
        let mut candidates = Vec::with_capacity(delete_row_count(covered.as_ref(), selected.len()));
        for index in delete_row_indices(covered.as_ref(), &selected) {
            let row = index as u32;
            if self.has_staged_row_deletion(row) {
                continue;
            }
            let candidate = self.row_delete_candidate(row)?;
            if !identities.insert(candidate.identity.clone()) {
                return None;
            }
            candidates.push(candidate);
        }
        (!candidates.is_empty()).then_some(candidates)
    }

    pub(crate) fn matches_row_deletion(&self, candidates: &[RowEdit]) -> bool {
        candidates
            .iter()
            .all(|candidate| self.row_delete_candidate(candidate.index).as_ref() == Some(candidate))
    }

    pub(crate) fn stage_row_deletions(&mut self, candidates: Vec<RowEdit>) -> bool {
        if !self.matches_row_deletion(&candidates) {
            return false;
        }
        self.deleted_rows
            .extend(candidates.into_iter().map(|row| (row.index, row)));
        true
    }

    pub(crate) fn unstage_row_deletion(&mut self, row: u32) {
        self.deleted_rows.remove(&row);
    }

    pub(crate) fn has_any_staged_row_deletion(&self) -> bool {
        !self.deleted_rows.is_empty()
    }

    pub(crate) fn has_staged_row_deletion(&self, row: u32) -> bool {
        self.deleted_rows.contains_key(&row)
    }
}

// A cell range already supplies its order. Explicit row selections are a set.
fn delete_row_indices(
    covered: Option<&Vec<usize>>,
    selected_rows: &std::collections::HashSet<usize>,
) -> Vec<usize> {
    match covered {
        Some(rows) => rows.clone(),
        None => {
            let mut rows: Vec<usize> = selected_rows.iter().copied().collect();
            rows.sort_unstable();
            rows
        }
    }
}

fn delete_row_count(covered: Option<&Vec<usize>>, selected_rows_len: usize) -> usize {
    match covered {
        Some(rows) => rows.len(),
        None => selected_rows_len,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn delete_indices_prefer_covered_then_sorted_row_set() {
        let covered = vec![4, 2];
        let mut rows: HashSet<usize> = [9, 1, 5].into_iter().collect();
        assert_eq!(delete_row_indices(Some(&covered), &rows), vec![4, 2]);
        assert_eq!(delete_row_count(Some(&covered), rows.len()), 2);
        let none: Option<&Vec<usize>> = None;
        assert_eq!(delete_row_indices(none, &rows), vec![1, 5, 9]);
        assert_eq!(delete_row_count(none, rows.len()), 3);
        rows.clear();
        assert_eq!(delete_row_indices(None, &rows), Vec::<usize>::new());
    }
}
