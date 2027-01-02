use super::DataGrid;

use std::borrow::Cow;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FindOperator {
    #[default]
    Contains,
    NotContains,
    Prefix,
    Suffix,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindQuery {
    pub needle: String,
    pub column: Option<String>,
    pub operator: FindOperator,
    pub match_case: bool,
}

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
        grid.columns = vec!["value".into()];
        grid.source = Some(values.iter().map(|&s| vec![s.to_owned()]).collect());
        for needle in ["s", "SKU", "42", "i", "ς", "σ", "表", "å", "a\tb"] {
            grid.set_result_row_filter(&FindQuery {
                needle: needle.into(),
                ..Default::default()
            });
            let expected = values
                .iter()
                .enumerate()
                .filter_map(|(row, value)| {
                    value.to_lowercase().contains(&needle.to_lowercase()).then_some(row)
                })
                .collect::<Vec<_>>();
            assert_eq!(grid.result_row_filter(), Some(expected.as_slice()), "{needle}");
            for (visible, &original) in expected.iter().enumerate() {
                assert_eq!(grid.cell(visible as u32, 0), values[original]);
            }
        }
    }

    #[test]
    fn row_filter_skips_misses_preserves_original_order_and_resets_selection() {
        let mut grid = DataGrid::new();
        grid.rows = 3;
        grid.cols = 3;
        grid.columns = vec!["a".into(), "b".into(), "c".into()];
        grid.source = Some(vec![
            vec!["".into(), "A".into(), "".into()],
            vec!["".into(), "".into(), "".into()],
            vec!["a".into(), "".into(), "".into()],
        ]);
        grid.select(1, 1);
        grid.set_result_row_filter(&FindQuery {
            needle: "A".into(),
            ..Default::default()
        });
        assert_eq!(grid.result_row_filter(), Some(&[0, 2][..]));
        assert_eq!(grid.cell(0, 1), "A");
        assert_eq!(grid.cell(1, 0), "a");
        assert_eq!(grid.focus(), (0, 0));
        assert!(!grid.has_selection());
        grid.set_result_row_filter(&FindQuery {
            needle: " A ".into(),
            ..Default::default()
        });
        assert_eq!(grid.rows, 0, "the result filter uses the literal needle");
        grid.set_result_row_filter(&FindQuery::default());
        assert_eq!(grid.rows, 3);
        assert!(grid.result_row_filter().is_none());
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
