use super::UserPreferences;
pub use datazen_domain_contracts::editor_preferences::{
    EditorPreferenceChange, EditorPreferenceValues, MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorPreferenceError {
    Changed,
    Invalid,
}

impl From<UserPreferences> for EditorPreferenceValues {
    fn from(value: UserPreferences) -> Self {
        Self {
            editor_font_size: value.editor_font_size,
            editor_font_family: value.editor_font_family,
            sql_syntax_theme: value.sql_syntax_theme,
            editor_completion_quote_policy: value.editor_completion_quote_policy,
            editor_completion_include_table_prefix: value.editor_completion_include_table_prefix,
        }
    }
}

fn replace<T: PartialEq>(
    current: &mut T,
    expected: &T,
    requested: T,
) -> Result<bool, EditorPreferenceError> {
    if current != expected {
        return Err(EditorPreferenceError::Changed);
    }
    if *current == requested {
        return Ok(false);
    }
    *current = requested;
    Ok(true)
}

pub fn apply_editor_preference(
    values: &mut EditorPreferenceValues,
    change: &EditorPreferenceChange,
) -> Result<bool, EditorPreferenceError> {
    match change {
        EditorPreferenceChange::FontSize {
            expected,
            requested,
        } => {
            if !(MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(requested) {
                return Err(EditorPreferenceError::Invalid);
            }
            replace(&mut values.editor_font_size, expected, *requested)
        }
        EditorPreferenceChange::FontFamily {
            expected,
            requested,
        } => replace(
            &mut values.editor_font_family,
            expected,
            requested.css_family().to_owned(),
        ),
        EditorPreferenceChange::SyntaxTheme {
            expected,
            requested,
        } => replace(
            &mut values.sql_syntax_theme,
            expected,
            Some(requested.id().to_owned()),
        ),
        EditorPreferenceChange::QuotePolicy {
            expected,
            requested,
        } => replace(
            &mut values.editor_completion_quote_policy,
            expected,
            requested.as_wire().to_owned(),
        ),
        EditorPreferenceChange::IncludeTablePrefix {
            expected,
            requested,
        } => replace(
            &mut values.editor_completion_include_table_prefix,
            expected,
            *requested,
        ),
    }
}

#[cfg(test)]
mod tests;
