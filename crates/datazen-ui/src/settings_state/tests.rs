use super::*;

#[test]
fn shell_preferences_without_projection_keep_distinct_legacy_fallbacks() {
    use datazen_ui_api::BuiltinLanguage;

    let mut state = AppState::default();
    assert!(state.desktop.read_ui_shell_appearance().is_none());
    state
        .workspace
        .write_setting(Setting::BuiltinLanguage {
            locale: BuiltinLanguage::English,
        })
        .unwrap();
    state
        .workspace
        .write_setting(Setting::ThemeMode { mode: "light".into() })
        .unwrap();
    state.system_dark.set(true);
    assert_eq!(state.builtin_language(), BuiltinLanguage::English);
    assert_eq!(state.theme_mode(), ThemeMode::System);
    assert!(state.dark_theme());
}

#[test]
fn the_backend_sets_match_the_react_tables() {
    // The 12-section page in order.
    let all = all_settings_sections();
    assert_eq!(all.len(), 12);
    assert_eq!(all[0], "general");
    assert_eq!(all[11], "extensions");
    // The native-host seven.
    assert_eq!(
        DESKTOP_SETTINGS_SECTIONS,
        [
            "logging",
            "ai",
            "prompts",
            "mcpServer",
            "mcpClient",
            "tunnels",
            "extensions"
        ]
    );
    // The filter keeps the page's order, not the input's.
    let web = [
        "behavior",
        "general",
        "editor",
        "dataBrowsing",
        "appearance",
    ];
    let filtered = settings_sections_for_backend(&web);
    assert_eq!(
        filtered.iter().map(|s| s.id).collect::<Vec<_>>(),
        [
            "general",
            "appearance",
            "dataBrowsing",
            "editor",
            "behavior"
        ],
        "the page order rules"
    );
    // An empty set shows nothing.
    assert!(settings_sections_for_backend(&[]).is_empty());
    // The full set shows everything.
    assert_eq!(settings_sections_for_backend(&all).len(), 12);
    // Unknown ids drop (a web build's narrower set never
    // invents sections).
    assert_eq!(settings_sections_for_backend(&["nope", "general"]).len(), 1);
}

#[test]
fn parse_settings_section_rules() {
    assert_eq!(parse_settings_section("tunnels"), "tunnels");
    assert_eq!(parse_settings_section("general"), "general");
    assert_eq!(parse_settings_section(""), "general", "the fallback");
    assert_eq!(parse_settings_section("nonsense"), "general");
}
