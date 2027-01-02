use super::*;
use serde_json::json;

fn values() -> EditorPreferenceValues {
    EditorPreferenceValues {
        editor_font_size: 40,
        editor_font_family: "Unsupported raw legacy CSS ".into(),
        sql_syntax_theme: Some("future-syntax".into()),
        editor_completion_quote_policy: "future-quote".into(),
        editor_completion_include_table_prefix: true,
    }
}
fn receipt(values: &EditorPreferenceValues, changed: bool, org: &str, principal: &str) -> Vec<u8> {
    serde_json::to_vec(
        &json!({"organizationId":org,"principalId":principal,"values":values,"changed":changed}),
    )
    .unwrap()
}
fn ready(raw: &EditorPreferenceValues) -> EditorPreference {
    let mut state = EditorPreference::default();
    let serial = state.begin_read().unwrap();
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(raw, false, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    state
}

#[test]
fn raw_unknown_editor_values_are_not_rewritten_by_projecting_and_explicit_fallback_choice_uses_raw_cas(
) {
    let raw = values();
    let mut state = ready(&raw);
    let status = state.status(true);
    assert_eq!(status.phase, Phase::Ready);
    assert_eq!(status.observed.unwrap(), EditorPreferences::default());
    assert!(
        !status.font_size_known
            && !status.font_family_known
            && !status.syntax_theme_known
            && !status.quote_policy_known
    );
    let (serial, body) = state
        .begin_write(
            Setting::EditorFontFamily {
                family: EditorFontFamily::Bundled,
            },
            "org",
            "user",
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        json!({
            "organizationId":"org","principalId":"user","change":{"field":"fontFamily","expected":"Unsupported raw legacy CSS ","requested":"bundled"}
        })
    );
    assert_eq!(state.status(true).phase, Phase::Saving);
    assert!(!state.status(true).font_family_known);
    assert!(state
        .begin_write(Setting::EditorFontSize { points: 14 }, "org", "user")
        .is_none());
    let confirmed = EditorPreferenceValues {
        editor_font_family: EditorFontFamily::Bundled.css_family().into(),
        ..raw
    };
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(&confirmed, true, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    assert!(state.status(true).font_family_known);
    assert_eq!(state.observed.as_ref(), Some(&confirmed));
}

#[test]
fn completion_changes_apply_only_after_matching_receipt_and_failed_write_requires_explicit_reload()
{
    let mut raw = values();
    raw.editor_completion_quote_policy = "unquoted".into();
    let mut state = ready(&raw);
    let (serial, _) = state
        .begin_write(
            Setting::EditorCompletionQuotePolicy {
                policy: NativeEditorCompletionQuotePolicy::Always,
            },
            "org",
            "user",
        )
        .unwrap();
    let target = EditorPreferenceValues {
        editor_completion_quote_policy: "always".into(),
        ..raw.clone()
    };
    assert_eq!(
        state.finish(
            serial + 1,
            Ok(receipt(&target, true, "org", "user")),
            "org",
            "user",
            true
        ),
        None
    );
    assert_eq!(
        state.status(true).observed.unwrap().quote_policy,
        NativeEditorCompletionQuotePolicy::Unquoted
    );
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(&target, true, "other", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    assert_eq!(state.status(true).phase, Phase::WriteFailed);
    assert!(state
        .begin_write(
            Setting::EditorCompletionQuotePolicy {
                policy: NativeEditorCompletionQuotePolicy::Always
            },
            "org",
            "user"
        )
        .is_none());
    let refresh = state.begin_read().unwrap();
    assert_eq!(
        state.finish(
            refresh,
            Ok(receipt(&raw, false, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    let (serial, _) = state
        .begin_write(
            Setting::EditorCompletionQuotePolicy {
                policy: NativeEditorCompletionQuotePolicy::Always,
            },
            "org",
            "user",
        )
        .unwrap();
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(&target, true, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(true)
    );
    assert_eq!(
        state.status(true).observed.unwrap().quote_policy,
        NativeEditorCompletionQuotePolicy::Always
    );
    let (serial, _) = state
        .begin_write(
            Setting::EditorCompletionIncludeTablePrefix { enabled: false },
            "org",
            "user",
        )
        .unwrap();
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(&target, true, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    assert_eq!(state.status(true).phase, Phase::WriteFailed);
    assert!(state.status(true).observed.unwrap().include_table_prefix);
}

#[test]
fn login_rotation_suppresses_old_receipt_and_nullable_theme_and_noop_are_distinct() {
    let mut raw = values();
    raw.sql_syntax_theme = None;
    let mut state = ready(&raw);
    let (serial, body) = state
        .begin_write(
            Setting::SqlSyntaxTheme {
                theme: SqlSyntaxTheme::DEFAULT,
            },
            "org",
            "user",
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["change"],
        json!({"field":"syntaxTheme","expected":null,"requested":"default"})
    );
    let confirmed = EditorPreferenceValues {
        sql_syntax_theme: Some("default".into()),
        ..raw
    };
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(&confirmed, true, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    let (serial, _) = state
        .begin_write(
            Setting::SqlSyntaxTheme {
                theme: SqlSyntaxTheme::DEFAULT,
            },
            "org",
            "user",
        )
        .unwrap();
    assert_eq!(
        state.finish(
            serial,
            Ok(receipt(&confirmed, false, "org", "user")),
            "org",
            "user",
            true
        ),
        Some(false)
    );
    let read = state.begin_read().unwrap();
    assert!(state.status(false).observed.is_none());
    assert_eq!(
        state.finish(
            read,
            Ok(receipt(&confirmed, false, "org", "user")),
            "org",
            "user",
            false
        ),
        Some(false)
    );
    assert!(state.observed.is_none());
    assert!(!state.status(false).login_current);
}
