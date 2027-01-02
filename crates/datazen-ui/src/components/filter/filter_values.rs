
use super::filter_types::FilterValue;

pub fn to_tokens(value: &FilterValue) -> Vec<String> {
    match value {
        FilterValue::Tokens(tokens) => tokens.clone(),
        FilterValue::Pair(lower, upper) => vec![lower.clone(), upper.clone()],
        FilterValue::Single(text) => text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect(),
        FilterValue::None => Vec::new(),
    }
}

pub fn to_pair(value: &FilterValue) -> (String, String) {
    match value {
        FilterValue::Pair(lower, upper) => (lower.clone(), upper.clone()),
        FilterValue::Tokens(tokens) => (
            tokens.first().cloned().unwrap_or_default(),
            tokens.get(1).cloned().unwrap_or_default(),
        ),
        FilterValue::Single(text) => match text.split_once(',') {
            Some((lower, upper)) => (lower.trim().to_owned(), upper.trim().to_owned()),
            None => (text.clone(), String::new()),
        },
        FilterValue::None => (String::new(), String::new()),
    }
}
