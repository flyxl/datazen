//! Row-major search and navigation for the result grid.
use super::{DataGrid, Selection};

use std::borrow::Cow;
/// React `ResultFindOperator`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FindOperator {
    #[default]
    Contains,
    NotContains,
    Prefix,
    Suffix,
}

/// React `ResultFindQuery` / `EMPTY_RESULT_FIND_QUERY`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindQuery {
    pub needle: String,
    pub column: Option<String>,
    pub operator: FindOperator,
    pub match_case: bool,
}

/// Normalize the needle once per pass. Filtering and replacement use the same
/// Unicode lowercase string, including contextual forms such as final sigma.
pub(crate) struct Matcher<'a> {
    query: &'a FindQuery,
    needle: Cow<'a, str>,
}

impl FindQuery {
    pub(crate) fn matcher(&self) -> Matcher<'_> {
        Matcher {
            query: self,
            needle: if self.match_case {
                Cow::Borrowed(&self.needle)
            } else {
                Cow::Owned(self.needle.to_lowercase())
            },
        }
    }
}

impl Matcher<'_> {
    pub(crate) fn accepts_column(&self, name: &str) -> bool {
        self.query
            .column
            .as_deref()
            .is_none_or(|wanted| wanted == name)
    }
    fn matched<'a>(&self, text: &'a str) -> Option<Cow<'a, str>> {
        let folded = if self.query.match_case {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.to_lowercase())
        };
        let needle = self.needle.as_ref();
        match self.query.operator {
            FindOperator::Contains => folded.contains(needle),
            FindOperator::NotContains => !folded.contains(needle),
            FindOperator::Prefix => folded.starts_with(needle),
            FindOperator::Suffix => folded.ends_with(needle),
        }
        .then_some(folded)
    }

    fn row_matches(&self, row: &[String], columns: &[String]) -> bool {
        let mut checked = columns
            .iter()
            .enumerate()
            .filter(|(_, name)| self.accepts_column(name));
        let matches = |(i, _): (usize, &String)| {
            row.get(i)
                .is_some_and(|text: &String| self.matched(text).is_some())
        };
        if self.query.column.is_none() && self.query.operator == FindOperator::NotContains {
            checked.all(matches)
        } else {
            checked.any(matches)
        }
    }

    pub(crate) fn replacement(&self, text: &str, replacement: &str) -> Option<String> {
        if self.needle.is_empty() || self.query.operator == FindOperator::NotContains {
            return None;
        }
        let folded = self.matched(text)?;
        if self.query.match_case {
            return Some(text.replace(self.needle.as_ref(), replacement));
        }
        // A lowercase character can span multiple code points. Only splice
        // whole original characters, never a partial expansion.
        let mut size = 0;
        let mut boundaries = Vec::new();
        if !text.is_ascii() {
            for (offset, ch) in text.char_indices() {
                boundaries.push((size, offset));
                size += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
            }
            boundaries.push((size, text.len()));
        }
        let original = |n| {
            if boundaries.is_empty() {
                Some(n)
            } else {
                boundaries
                    .binary_search_by_key(&n, |entry| entry.0)
                    .ok()
                    .map(|i| boundaries[i].1)
            }
        };
        let mut result = String::new();
        let mut previous = 0;
        for (offset, hit) in folded.match_indices(self.needle.as_ref()) {
            if let Some((start, end)) = original(offset).zip(original(offset + hit.len())) {
                result.push_str(&text[previous..start]);
                result.push_str(replacement);
                previous = end;
            }
        }
        result.push_str(&text[previous..]);
        Some(result)
    }
}

impl DataGrid {
    pub(crate) fn result_row_filter(&self) -> Option<&[usize]> {
        self.result_rows.as_deref()
    }

    pub(crate) fn set_result_row_filter(&mut self, query: &FindQuery) {
        let Some(source) = &self.source else { return };
        self.result_rows = (!query.needle.is_empty()).then(|| {
            let matcher = query.matcher();
            source
                .iter()
                .enumerate()
                .filter_map(|(index, row)| matcher.row_matches(row, &self.columns).then_some(index))
                .collect()
        });
        self.rows = self.result_rows.as_ref().map_or(source.len(), Vec::len) as u32;
        self.focus = (0, 0);
        self.clear_selection();
        self.clear_find();
    }

    /// A5: clear the active find — no hits, no highlight.
    pub fn clear_find(&mut self) {
        self.find_needle.clear();
        self.find_hits.clear();
        self.find_index = None;
    }

    /// A5: the search needle currently applied to this grid.
    pub fn find_needle(&self) -> &str {
        &self.find_needle
    }

    /// A5: total number of matching cells.
    pub fn find_hit_count(&self) -> usize {
        self.find_hits.len()
    }

    /// A5: 1-based index of the current hit, or 0 when there are no hits.
    pub fn find_current_index(&self) -> usize {
        self.find_index.map(|i| i + 1).unwrap_or(0)
    }

    /// A5: the current hit's cell, if any.
    pub fn current_find_hit(&self) -> Option<(u32, u32)> {
        self.find_index.and_then(|i| self.find_hits.get(i).copied())
    }

    /// A5: true when the cell is any match of the active find.
    pub fn is_find_hit(&self, row: u32, col: u32) -> bool {
        self.find_hits.binary_search(&(row, col)).is_ok()
    }

    /// A5: true when the cell is the current (navigated) match.
    pub fn is_current_find_hit(&self, row: u32, col: u32) -> bool {
        self.current_find_hit() == Some((row, col))
    }

    /// A5: recompute find hits for `needle` across the whole grid in row-major
    /// order. An empty needle clears the find. The current hit becomes the first
    /// hit at or after the focused cell (wrapping to the first hit) so navigation
    /// continues from the user's position; focus moves to that hit.
    pub fn set_find_needle(&mut self, needle: &str) {
        self.find_needle.clear();
        self.find_needle.push_str(needle);
        self.recompute_find_hits();
    }

    fn recompute_find_hits(&mut self) {
        self.find_hits.clear();
        self.find_index = None;
        let needle = self.find_needle.trim();
        if needle.is_empty() {
            return;
        }
        let needle_lc = needle.to_lowercase();
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.cell_text(r, c).to_lowercase().contains(&needle_lc) {
                    self.find_hits.push((r, c));
                }
            }
        }
        if self.find_hits.is_empty() {
            return;
        }
        // Pick the first hit at/after focus so search feels anchored.
        // Hits are appended in row-major order, as required by is_find_hit.
        let idx = self.find_hits.partition_point(|&hit| hit < self.focus);
        self.find_index = Some(if idx == self.find_hits.len() { 0 } else { idx });
        self.focus_find_hit();
    }

    fn focus_find_hit(&mut self) {
        if let Some((r, c)) = self.current_find_hit() {
            let before = self.detail_owner_row();
            self.anchor = (r, c);
            self.focus = (r, c);
            self.clear_row_selection_state();
            self.selection = Selection::Cells;
            self.mark_detail_owner_change(before);
            self.reveal_focus();
        }
    }

    /// A5: advance to the next hit, wrapping around. Returns true when a hit
    /// was selected.
    pub fn find_next(&mut self) -> bool {
        if self.find_hits.is_empty() {
            return false;
        }
        let next = match self.find_index {
            Some(i) => (i + 1) % self.find_hits.len(),
            None => 0,
        };
        self.find_index = Some(next);
        self.focus_find_hit();
        true
    }

    /// A5: move to the previous hit, wrapping around. Returns true when a hit
    /// was selected.
    pub fn find_prev(&mut self) -> bool {
        if self.find_hits.is_empty() {
            return false;
        }
        let len = self.find_hits.len();
        let prev = match self.find_index {
            Some(0) | None => len - 1,
            Some(i) => i - 1,
        };
        self.find_index = Some(prev);
        self.focus_find_hit();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_and_ascii_search_agree_with_string_lowercase() {
        let mut grid = DataGrid::new();
        let values = [
            "",
            "SKU_42",
            "short",
            "İstanbul",
            "ΟΣ",
            "表名",
            "Åsa",
            "a\tb",
        ];
        grid.rows = values.len() as u32;
        grid.cols = 1;
        grid.source = Some(values.iter().map(|&s| vec![s.to_owned()]).collect());
        for needle in ["s", "SKU", "42", "i", "ς", "σ", "表", "å", "a\tb"] {
            grid.set_find_needle(needle);
            for (row, value) in values.iter().enumerate() {
                assert_eq!(
                    grid.is_find_hit(row as u32, 0),
                    value.to_lowercase().contains(&needle.to_lowercase()),
                    "{value} {needle}"
                );
            }
        }
    }

    #[test]
    fn search_skips_misses_between_rows_then_wraps_to_start() {
        let mut grid = DataGrid::new();
        grid.rows = 3;
        grid.cols = 3;
        grid.source = Some(vec![
            vec!["".into(), "A".into(), "".into()],
            vec!["".into(), "".into(), "".into()],
            vec!["a".into(), "".into(), "".into()],
        ]);
        grid.select(1, 1);
        grid.set_find_needle(" a ");
        assert_eq!(grid.current_find_hit(), Some((2, 0)));
        assert!(grid.is_find_hit(0, 1));
        assert!(!grid.is_find_hit(1, 2));
        assert!(grid.is_find_hit(2, 0));
        grid.select(2, 2);
        grid.set_find_needle("A");
        assert_eq!(grid.current_find_hit(), Some((0, 1)));
        assert!(grid.find_prev());
        assert_eq!(grid.current_find_hit(), Some((2, 0)));
    }

    #[test]
    fn row_filter_and_replacements_agree_on_unicode_and_original_boundaries() {
        let mut query = FindQuery {
            needle: "ος".into(),
            ..Default::default()
        };
        let columns = ["label".into(), "code".into()];
        let row = ["ΟΣ, ΟΣ".into(), "test".into()];
        assert!(query.matcher().row_matches(&row, &columns));
        assert_eq!(
            query.matcher().replacement(&row[0], "Σ").as_deref(),
            Some("Σ, Σ")
        );
        query.needle = "i".into();
        assert_eq!(
            query.matcher().replacement("İi", "X").as_deref(),
            Some("İX")
        );
        query.needle = "İ".into();
        assert_eq!(
            query.matcher().replacement("前İ尾", "X").as_deref(),
            Some("前X尾")
        );
        query.operator = FindOperator::NotContains;
        query.needle = "TEST".into();
        assert!(!query.matcher().row_matches(&row, &columns));
        query.column = Some("label".into());
        assert!(query.matcher().row_matches(&row, &columns));
        assert_eq!(query.matcher().replacement(&row[0], "X"), None);
        query.match_case = true;
        query.operator = FindOperator::Prefix;
        query.needle = "Ο".into();
        assert_eq!(
            query.matcher().replacement(&row[0], "A").as_deref(),
            Some("AΣ, AΣ")
        );
        query.operator = FindOperator::Suffix;
        assert!(!query.matcher().row_matches(&row, &columns));
    }
}
