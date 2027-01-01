// This integration test imports the crate as a downstream caller, not from
// the settings module. The root paths are the public contract.
use datazen_ui_api::{
    BuiltinLanguage, EditorFontFamily, MemoryWorkspace, NativeColumnPresentationOverrideUpdate,
    NativeEditorCompletionQuotePolicy, NativeTimestampRendererUpdate,
    NativeValuePresentationUpdate, Setting, SettingsApi, SqlSyntaxTheme, DEFAULT_EDITOR_FONT_SIZE,
    MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};

#[test]
fn workspace_settings_keep_root_paths_and_stored_spellings() {
    let mut workspace = MemoryWorkspace::new();
    let port: &mut dyn SettingsApi = &mut workspace;
    let size = Setting::EditorFontSize {
        points: DEFAULT_EDITOR_FONT_SIZE,
    };
    assert!((MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(&DEFAULT_EDITOR_FONT_SIZE));
    port.write_setting(size.clone()).unwrap();
    assert!(port.read_settings().contains(&size));

    let language = BuiltinLanguage::from_code("zh-CN").unwrap();
    assert_eq!(language, BuiltinLanguage::SimplifiedChinese);
    assert_eq!(language.code(), "zh-CN");
    assert_eq!(BuiltinLanguage::English.code(), "en");
    assert_eq!(BuiltinLanguage::from_code("zh"), None);
    assert_eq!(
        EditorFontFamily::from_css_family(" IBM Plex Mono, monospace "),
        Some(EditorFontFamily::Bundled)
    );
    assert_eq!(EditorFontFamily::System.css_family(), "monospace");
    assert_eq!(EditorFontFamily::from_css_family("Menlo"), None);
    assert_eq!(SqlSyntaxTheme::default().id(), "default");
    assert_eq!(SqlSyntaxTheme::from_id("monokai").unwrap().id(), "monokai");
    assert_eq!(SqlSyntaxTheme::from_id("not-a-preset"), None);

    for (policy, wire) in [
        (NativeEditorCompletionQuotePolicy::Unquoted, "unquoted"),
        (NativeEditorCompletionQuotePolicy::Always, "always"),
        (NativeEditorCompletionQuotePolicy::Both, "both"),
    ] {
        assert_eq!(policy.as_wire(), wire);
        assert_eq!(
            NativeEditorCompletionQuotePolicy::from_wire(wire),
            Some(policy)
        );
    }
    assert_eq!(NativeEditorCompletionQuotePolicy::from_wire("Always"), None);
}

#[test]
fn presentation_updates_keep_opaque_values_and_unedited_paths_distinct() {
    let update = NativeValuePresentationUpdate {
        timestamp_renderer: Some(NativeTimestampRendererUpdate {
            enabled: false,
            options: serde_json::json!({"unknownContributionOption": [null, 0, ""]}),
        }),
        rules: None,
        column_override: Some(NativeColumnPresentationOverrideUpdate {
            connection_id: "profile".into(),
            database: None,
            namespace: Some("main".into()),
            table: "t".into(),
            column: "c".into(),
            override_value: None,
        }),
    };
    assert!(update.rules.is_none());
    assert!(update.column_override.unwrap().override_value.is_none());
    assert_eq!(
        update.timestamp_renderer.unwrap().options,
        serde_json::json!({"unknownContributionOption": [null, 0, ""]})
    );
}
