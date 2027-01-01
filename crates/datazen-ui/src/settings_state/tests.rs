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

#[test]
fn live_editor_builds_from_one_typed_projection_or_one_legacy_read() {
    use datazen_ui_api::{
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, EditorFontFamily as Family,
        NativeEditorCompletionQuotePolicy as Policy, SqlSyntaxTheme, TablePage,
    };
    use std::{cell::Cell, rc::Rc};

    struct Adapter {
        snapshot: Option<EditorPreferences>,
        entries: Option<Vec<Setting>>,
        reads: Rc<Cell<(u32, u32)>>,
    }
    datazen_ui_api::default_desktop_ports!(Adapter, except PreferencesPort);
    impl datazen_ui_api::ports::ConnectionPort for Adapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }
    impl datazen_ui_api::ports::TablePort for Adapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("editor paint must not read database")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("editor paint must not write database")
        }
    }
    impl datazen_ui_api::ports::PreferencesPort for Adapter {
        fn read_ui_editor_preferences(&self) -> Option<EditorPreferences> {
            let (snapshot, legacy) = self.reads.get();
            self.reads.set((snapshot + 1, legacy));
            self.snapshot
        }
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
            let (snapshot, legacy) = self.reads.get();
            self.reads.set((snapshot, legacy + 1));
            self.entries.clone().ok_or("unsupported".into())
        }
    }
    impl DesktopAdapter for Adapter {}

    let theme = SqlSyntaxTheme::from_id(datazen_ui_api::SQL_SYNTAX_PRESETS[1].id).unwrap();
    let configured = EditorPreferences {
        font_size: 22,
        font_family: Family::System,
        syntax_theme: theme,
        quote_policy: Policy::Always,
        include_table_prefix: false,
    };
    let entries = vec![
        Setting::EditorFontSize {
            points: configured.font_size,
        },
        Setting::EditorFontFamily {
            family: configured.font_family,
        },
        Setting::SqlSyntaxTheme { theme },
        Setting::EditorCompletionQuotePolicy {
            policy: configured.quote_policy,
        },
        Setting::EditorCompletionIncludeTablePrefix { enabled: false },
    ];

    for (snapshot, legacy, expected) in [
        (Some(configured), Some(vec![]), (1, 0)),
        (None, Some(entries.clone()), (1, 1)),
        (None, None, (1, 1)),
    ] {
        let reads = Rc::new(Cell::new((0, 0)));
        let mut state = AppState::default();
        for entry in &entries {
            state.workspace.write_setting(entry.clone()).unwrap();
        }
        state.desktop = Box::new(Adapter {
            snapshot,
            entries: legacy,
            reads: Rc::clone(&reads),
        });
        assert_eq!(state.editor_preferences(), configured);
        assert_eq!(reads.replace((0, 0)), expected);

        // Exercise the actual Settings and CodeEditor builders, not a test
        // facsimile of their preference access.
        state.active = crate::types::Section::Settings;
        state.set_settings_section("editor");
        reads.set((0, 0));
        let _ = crate::views::settings::settings_page(
            &state,
            rune::tok::theme(false),
            false,
            &mut vec![],
        );
        assert_eq!(reads.replace((0, 0)), expected);
        let _ = crate::sql_editor::query_panel(&state, rune::Color::BLACK, false);
        assert_eq!(reads.get(), expected);
    }

    // Successful but empty authority must not silently revive the demo's
    // local value. Only unsupported/error preserves the legacy memory path.
    let mut state = AppState::default();
    state
        .workspace
        .write_setting(Setting::EditorFontSize { points: 24 })
        .unwrap();
    state.desktop = Box::new(Adapter {
        snapshot: Some(EditorPreferences::default()),
        entries: None,
        reads: Rc::new(Cell::new((0, 0))),
    });
    assert_eq!(
        state.editor_font_size(),
        datazen_ui_api::DEFAULT_EDITOR_FONT_SIZE
    );
}

#[test]
fn actual_column_width_application_uses_one_key_read_per_column_and_distinct_fallback() {
    use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage};
    use std::{cell::Cell, collections::HashMap, rc::Rc};

    struct Adapter {
        widths: Option<HashMap<String, u32>>,
        reads: Rc<Cell<(usize, usize)>>,
    }
    datazen_ui_api::default_desktop_ports!(Adapter, except PreferencesPort);
    impl datazen_ui_api::ports::ConnectionPort for Adapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }
    impl datazen_ui_api::ports::TablePort for Adapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("width application does not read the table")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("width application does not write the table")
        }
    }
    impl datazen_ui_api::ports::PreferencesPort for Adapter {
        fn read_ui_layout_size(&self, key: &str) -> Option<Option<u32>> {
            let (direct, legacy) = self.reads.get();
            self.reads.set((direct + 1, legacy));
            self.widths.as_ref().map(|widths| widths.get(key).copied())
        }
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
            let (direct, legacy) = self.reads.get();
            self.reads.set((direct, legacy + 1));
            Err("legacy setting unavailable".into())
        }
    }
    impl DesktopAdapter for Adapter {}
    let reads = Rc::new(Cell::new((0, 0)));
    let mut state = AppState::default();
    let labels = (0..200).map(|i| format!("c{i}")).collect::<Vec<_>>();
    state.grid.load_page(&TablePage {
        table: "wide_fixture".into(),
        columns: labels.clone(),
        rows: vec![vec!["value".into(); labels.len()]],
        page: 0,
        page_size: 25,
        total_rows: 1,
        sort: None,
        filter: None,
        primary_key: Vec::new(),
        read_only: None,
    });
    let widths = labels
        .iter()
        .enumerate()
        .map(|(i, label)| (state.colw_key("wide_fixture", label), 100 + i as u32))
        .collect();
    state
        .workspace
        .write_setting(Setting::Layout {
            key: "navigator-width".into(),
            value: 280,
        })
        .unwrap();
    state.desktop = Box::new(Adapter {
        widths: Some(widths),
        reads: Rc::clone(&reads),
    });
    state.apply_table_column_widths();
    assert_eq!(reads.replace((0, 0)), (200, 0));
    for i in 0..200 {
        assert_eq!(state.grid.col_w(i), (100 + i) as f32);
    }
    assert_eq!(
        state.layout_size("navigator-width"),
        None,
        "authoritative missing key does not revive local width"
    );
    assert_eq!(reads.replace((0, 0)), (1, 0));
    state.desktop = Box::new(Adapter {
        widths: None,
        reads: Rc::clone(&reads),
    });
    assert_eq!(
        state.layout_size("navigator-width"),
        Some(280),
        "unsupported narrow read preserves old fallback"
    );
    assert_eq!(reads.get(), (1, 1));
}
