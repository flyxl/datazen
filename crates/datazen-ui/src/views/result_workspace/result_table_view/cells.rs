//! Find/replace matching for displayed query-result cells.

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

fn text_matches(text: &str, needle: &str, operator: FindOperator, match_case: bool) -> bool {
    let folded_text;
    let folded_needle;
    let (text, needle) = if match_case {
        (text, needle)
    } else {
        folded_text = text.to_lowercase();
        folded_needle = needle.to_lowercase();
        (folded_text.as_str(), folded_needle.as_str())
    };
    match operator {
        FindOperator::Contains => text.contains(needle),
        FindOperator::NotContains => !text.contains(needle),
        FindOperator::Prefix => text.starts_with(needle),
        FindOperator::Suffix => text.ends_with(needle),
    }
}

fn row_matches(columns: &[String], query: &FindQuery, matches: impl Fn(usize) -> bool) -> bool {
    let checked = columns
        .iter()
        .enumerate()
        .filter(|(_, name)| query.column.as_ref().is_none_or(|wanted| wanted == *name));
    if query.column.is_none() && query.operator == FindOperator::NotContains {
        checked.map(|(index, _)| index).all(matches)
    } else {
        checked.map(|(index, _)| index).any(matches)
    }
}

pub(crate) fn text_row_matches(row: &[String], columns: &[String], query: &FindQuery) -> bool {
    row_matches(columns, query, |index| {
        row.get(index)
            .is_some_and(|text| text_matches(text, &query.needle, query.operator, query.match_case))
    })
}

/// React `replaceText`: replace every occurrence of the needle inside the
/// cell text. Case-sensitive folds neither side; case-insensitive folds both
/// for the search but splices at the original offsets.
fn replace_text(text: &str, query: &FindQuery, replacement: &str) -> String {
    if query.match_case {
        return text
            .split(query.needle.as_str())
            .collect::<Vec<_>>()
            .join(replacement);
    }
    let needle = query.needle.to_lowercase();
    if needle.is_empty() {
        return text.to_owned();
    }
    let mut folded = String::new();
    let mut boundaries = Vec::new();
    for (offset, character) in text.char_indices() {
        boundaries.push((folded.len(), offset));
        folded.extend(character.to_lowercase());
    }
    boundaries.push((folded.len(), text.len()));
    let original = |folded_offset| {
        boundaries
            .binary_search_by_key(&folded_offset, |entry| entry.0)
            .ok()
            .map(|index| boundaries[index].1)
    };
    let mut result = String::new();
    let mut previous = 0;
    for (offset, hit) in folded.match_indices(&needle) {
        if let Some((start, end)) = original(offset).zip(original(offset + hit.len())) {
            result.push_str(&text[previous..start]);
            result.push_str(replacement);
            previous = end;
        }
    }
    result.push_str(&text[previous..]);
    result
}

/// React `planResultReplacements`: only matching cells change, row-first.
pub(crate) fn plan_replacements(
    rows: &[Vec<String>],
    columns: &[String],
    query: &FindQuery,
    replacement: &str,
) -> Vec<(usize, String, String)> {
    if query.needle.is_empty() || query.needle == replacement {
        return Vec::new();
    }
    let mut plan = Vec::new();
    for (row_index, row) in rows.iter().enumerate() {
        for (column_index, name) in columns.iter().enumerate() {
            if query.column.as_deref().is_some_and(|wanted| wanted != name) {
                continue;
            }
            let Some(original) = row.get(column_index) else {
                continue;
            };
            if !text_matches(original, &query.needle, query.operator, query.match_case) {
                continue;
            }
            plan.push((
                row_index,
                name.clone(),
                replace_text(original, query, replacement),
            ));
        }
    }
    plan
}
