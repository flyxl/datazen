use super::*;
use datazen_domain_contracts::editor_preferences::{
    EditorCompletionQuotePolicy, EditorFontFamily, SqlSyntaxTheme,
};

fn stored() -> EditorPreferenceValues {
    EditorPreferenceValues {
        editor_font_size: 35,
        editor_font_family: "legacy CSS, monospace ".into(),
        sql_syntax_theme: Some("future-theme".into()),
        editor_completion_quote_policy: "legacy-quote".into(),
        editor_completion_include_table_prefix: true,
    }
}

#[test]
fn exactly_one_field_changes_and_raw_unknown_values_are_never_normalized() {
    let mut observed = stored();
    let previous = observed.clone();
    let prefix = EditorPreferenceChange::IncludeTablePrefix {
        expected: true,
        requested: false,
    };
    assert_eq!(apply_editor_preference(&mut observed, &prefix), Ok(true));
    assert!(prefix.confirms(&observed));
    assert_eq!(
        observed,
        EditorPreferenceValues {
            editor_completion_include_table_prefix: false,
            ..previous.clone()
        }
    );
    assert_eq!(
        apply_editor_preference(&mut observed, &prefix),
        Err(EditorPreferenceError::Changed)
    );
    let peer = EditorPreferenceChange::FontFamily {
        expected: previous.editor_font_family.clone(),
        requested: EditorFontFamily::System,
    };
    assert_eq!(apply_editor_preference(&mut observed, &peer), Ok(true));
    assert!(peer.confirms(&observed));
    assert_eq!(observed.sql_syntax_theme, previous.sql_syntax_theme);
    assert_eq!(
        observed.editor_completion_quote_policy,
        previous.editor_completion_quote_policy
    );
    let quote = EditorPreferenceChange::QuotePolicy {
        expected: previous.editor_completion_quote_policy.clone(),
        requested: EditorCompletionQuotePolicy::Both,
    };
    assert_eq!(apply_editor_preference(&mut observed, &quote), Ok(true));
    let theme = EditorPreferenceChange::SyntaxTheme {
        expected: previous.sql_syntax_theme,
        requested: SqlSyntaxTheme::DEFAULT,
    };
    assert_eq!(apply_editor_preference(&mut observed, &theme), Ok(true));
    let size = EditorPreferenceChange::FontSize {
        expected: 35,
        requested: 13,
    };
    assert_eq!(apply_editor_preference(&mut observed, &size), Ok(true));
    assert_eq!(observed.editor_font_size, 13);
    assert!(theme.confirms(&observed) && quote.confirms(&observed));
}

#[test]
fn exact_raw_expected_null_and_noop_do_not_rewrite_or_allow_invalid_range() {
    let mut observed = stored();
    observed.sql_syntax_theme = None;
    let before = observed.clone();
    let stale = EditorPreferenceChange::SyntaxTheme {
        expected: Some("default".into()),
        requested: SqlSyntaxTheme::MONOKAI,
    };
    assert_eq!(
        apply_editor_preference(&mut observed, &stale),
        Err(EditorPreferenceError::Changed)
    );
    assert_eq!(observed, before);
    for requested in [0, 9, 25, u32::MAX] {
        assert_eq!(
            apply_editor_preference(
                &mut observed,
                &EditorPreferenceChange::FontSize {
                    expected: 35,
                    requested
                }
            ),
            Err(EditorPreferenceError::Invalid)
        );
        assert_eq!(observed, before);
    }
    let set = EditorPreferenceChange::SyntaxTheme {
        expected: None,
        requested: SqlSyntaxTheme::DEFAULT,
    };
    assert_eq!(apply_editor_preference(&mut observed, &set), Ok(true));
    let before = observed.clone();
    let noop = EditorPreferenceChange::SyntaxTheme {
        expected: Some("default".into()),
        requested: SqlSyntaxTheme::DEFAULT,
    };
    assert_eq!(apply_editor_preference(&mut observed, &noop), Ok(false));
    assert_eq!(observed, before);
}

#[test]
fn exact_wire_change_has_closed_choices_and_explicit_nullable_expected() {
    use serde_json::{from_value, json, to_value};
    let null = json!({"field":"syntaxTheme","expected":null,"requested":"github-dark"});
    let change: EditorPreferenceChange = from_value(null.clone()).unwrap();
    assert_eq!(to_value(change).unwrap(), null);
    for invalid in [
        json!({"field":"syntaxTheme","requested":"github-dark"}),
        json!({"field":"syntaxTheme","expected":null,"requested":"future-theme"}),
        json!({"field":"fontFamily","expected":"legacy","requested":"arbitrary"}),
        json!({"field":"quotePolicy","expected":"legacy","requested":"unknown"}),
        json!({"field":"fontSize","expected":13,"requested":14,"fieldPath":"language"}),
        json!({"field":"language","expected":"en","requested":"zh-CN"}),
    ] {
        assert!(from_value::<EditorPreferenceChange>(invalid).is_err());
    }
    for theme in SqlSyntaxTheme::ALL {
        assert_eq!(
            from_value::<SqlSyntaxTheme>(to_value(theme).unwrap()).unwrap(),
            theme
        );
    }
}
