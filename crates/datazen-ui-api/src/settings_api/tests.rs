use super::{Setting, SettingsApi};
use crate::MemoryWorkspace;

#[test]
fn an_invalid_setting_is_rejected_and_the_old_values_stay() {
    let mut workspace = MemoryWorkspace::new();
    let before = workspace.read_settings();
    assert_eq!(before.len(), 3);
    assert!(before.contains(&Setting::TablePageSize { rows: 25 }));

    assert!(workspace
        .write_setting(Setting::TablePageSize { rows: 0 })
        .is_err());
    assert!(workspace
        .write_setting(Setting::TablePageSize { rows: 501 })
        .is_err());
    assert!(workspace
        .write_setting(Setting::QueryMaxRows { rows: 0 })
        .is_err());
    assert_eq!(
        workspace.read_settings(),
        before,
        "failed writes leave every entry at its old value"
    );

    assert!(workspace
        .write_setting(Setting::TablePageSize { rows: 50 })
        .is_ok());
    let after = workspace.read_settings();
    assert!(after.contains(&Setting::TablePageSize { rows: 50 }));
    assert!(
        after.contains(&Setting::Theme { dark: true }),
        "the other entries survive"
    );
    assert!(after.contains(&Setting::QueryMaxRows { rows: 100 }));
    assert_eq!(after.len(), 3, "one entry per kind, replaced in place");

    assert!(workspace
        .write_setting(Setting::Theme { dark: false })
        .is_ok());
    assert!(workspace
        .read_settings()
        .contains(&Setting::Theme { dark: false }));
}

#[test]
fn context_directory_setting_accepts_empty_and_bounded_paths() {
    let mut workspace = MemoryWorkspace::new();
    workspace
        .write_setting(Setting::ContextDir {
            path: String::new(),
        })
        .unwrap();
    workspace
        .write_setting(Setting::ContextDir {
            path: "/tmp/datazen-context".into(),
        })
        .unwrap();
    let before = workspace.read_settings();
    assert!(before.contains(&Setting::ContextDir {
        path: "/tmp/datazen-context".into(),
    }));
    assert!(workspace
        .write_setting(Setting::ContextDir {
            path: "x".repeat(4097),
        })
        .is_err());
    assert_eq!(workspace.read_settings(), before);
}

#[test]
fn layout_settings_validate_and_dedup_per_region_key() {
    let mut workspace = MemoryWorkspace::new();

    // A valid size lands; the same region key replaces in place, a
    // different region key coexists (L1).
    workspace
        .write_setting(Setting::Layout {
            key: "navigator-width".into(),
            value: 280,
        })
        .unwrap();
    workspace
        .write_setting(Setting::Layout {
            key: "editor-height".into(),
            value: 320,
        })
        .unwrap();
    workspace
        .write_setting(Setting::Layout {
            key: "navigator-width".into(),
            value: 300,
        })
        .unwrap();
    let settings = workspace.read_settings();
    assert!(settings.contains(&Setting::Layout {
        key: "navigator-width".into(),
        value: 300
    }));
    assert!(settings.contains(&Setting::Layout {
        key: "editor-height".into(),
        value: 320
    }));
    let navigator = settings
        .iter()
        .filter(|s| matches!(s, Setting::Layout { key, .. } if key == "navigator-width"))
        .count();
    assert_eq!(navigator, 1, "one entry per region key");

    // The shared rules: bad keys and out-of-range sizes are refused, and
    // nothing changes.
    let before = workspace.read_settings();
    for bad in [
        Setting::Layout {
            key: "Navigator".into(),
            value: 280,
        },
        Setting::Layout {
            key: "has space".into(),
            value: 280,
        },
        Setting::Layout {
            key: "".into(),
            value: 280,
        },
        Setting::Layout {
            key: "navigator-width".into(),
            value: 0,
        },
        Setting::Layout {
            key: "navigator-width".into(),
            value: 10_001,
        },
    ] {
        assert!(
            workspace.write_setting(bad).is_err(),
            "the bad entry is refused"
        );
    }
    assert_eq!(
        workspace.read_settings(),
        before,
        "failed writes change nothing"
    );

    // The shared validation speaks for the scalar settings too.
    assert!(Setting::TablePageSize { rows: 999 }.validate().is_err());
    assert!(Setting::QueryMaxRows { rows: 0 }.validate().is_err());
    assert!(Setting::Layout {
        key: "editor-height".into(),
        value: 456
    }
    .validate()
    .is_ok());
}

#[test]
fn actual_editor_and_query_limits_keep_the_existing_public_defaults() {
    assert_eq!(crate::DEFAULT_EDITOR_FONT_SIZE, 13_u32);
    assert_eq!(
        crate::DEFAULT_EDITOR_FONT_SIZE,
        super::DEFAULT_EDITOR_FONT_SIZE
    );
    assert_eq!(crate::DEFAULT_QUERY_RESULT_LIMIT, 5000_u64);
    assert_eq!(
        crate::DEFAULT_QUERY_RESULT_LIMIT,
        super::DEFAULT_QUERY_RESULT_LIMIT
    );
}

#[test]
fn editor_preferences_match_first_valid_entry_and_distinct_defaults() {
    use crate::{
        ports::EditorPreferences, EditorFontFamily as Family,
        NativeEditorCompletionQuotePolicy as Policy, SqlSyntaxTheme, DEFAULT_EDITOR_FONT_SIZE,
    };
    let defaults = EditorPreferences::default();
    assert_eq!(defaults.font_size, DEFAULT_EDITOR_FONT_SIZE);
    assert_eq!(defaults.font_family, Family::Bundled);
    assert_eq!(defaults.syntax_theme, SqlSyntaxTheme::DEFAULT);
    assert_eq!(defaults.quote_policy, Policy::Unquoted);
    assert!(defaults.include_table_prefix);
    assert_eq!(EditorPreferences::from_settings(&[]), defaults);

    let theme = SqlSyntaxTheme::from_id(crate::SQL_SYNTAX_PRESETS[1].id).unwrap();
    let entries = [
        Setting::EditorFontSize { points: 0 },
        Setting::EditorFontSize { points: 23 },
        Setting::EditorFontSize { points: 18 },
        Setting::EditorFontFamily {
            family: Family::System,
        },
        Setting::EditorFontFamily {
            family: Family::Bundled,
        },
        Setting::SqlSyntaxTheme { theme },
        Setting::SqlSyntaxTheme {
            theme: SqlSyntaxTheme::DEFAULT,
        },
        Setting::EditorCompletionQuotePolicy {
            policy: Policy::Both,
        },
        Setting::EditorCompletionQuotePolicy {
            policy: Policy::Always,
        },
        Setting::EditorCompletionIncludeTablePrefix { enabled: false },
        Setting::EditorCompletionIncludeTablePrefix { enabled: true },
        Setting::Layout {
            key: "unrelated".into(),
            value: 72,
        },
    ];
    assert_eq!(
        EditorPreferences::from_settings(&entries),
        EditorPreferences {
            font_size: 23,
            font_family: Family::System,
            syntax_theme: theme,
            quote_policy: Policy::Both,
            include_table_prefix: false,
        }
    );
}
