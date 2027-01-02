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
        .write_setting(Setting::ThemeMode {
            mode: "light".into(),
        })
        .unwrap();
    state.shell.system_dark.set(true);
    assert_eq!(state.builtin_language(), BuiltinLanguage::English);
    assert_eq!(state.theme_mode(), ThemeMode::System);
    assert!(state.dark_theme());
}

#[test]
fn the_backend_sets_match_the_react_tables() {
    let all = all_settings_sections();
    assert_eq!(all.len(), 12);
    assert_eq!(all[0], "general");
    assert_eq!(all[11], "extensions");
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
    assert!(settings_sections_for_backend(&[]).is_empty());
    assert_eq!(settings_sections_for_backend(&all).len(), 12);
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
    state.table.active.grid.load_page(&TablePage {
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
        assert_eq!(state.table.active.grid.col_w(i), (100 + i) as f32);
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

#[test]
fn remote_editor_gesture_commits_final_value_once_and_never_writes_memory_or_cancelled_preview() {
    use crate::ui::slider::SliderGesture;
    use datazen_ui_api::{
        ports::{EditorPreferenceStatus, LanguagePreferencePhase as Phase},
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    struct Remote {
        status: Rc<Cell<EditorPreferenceStatus>>,
        actions: Rc<RefCell<Vec<Setting>>>,
    }
    datazen_ui_api::default_desktop_ports!(Remote, except PreferencesPort);
    impl datazen_ui_api::ports::ConnectionPort for Remote {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }
    impl datazen_ui_api::ports::TablePort for Remote {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("settings must not read DB")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("settings must not write DB")
        }
    }
    impl datazen_ui_api::ports::PreferencesPort for Remote {
        fn read_async_editor_preferences(&self) -> Option<EditorPreferenceStatus> {
            Some(self.status.get())
        }
        fn read_ui_editor_preferences(&self) -> Option<EditorPreferences> {
            Some(self.status.get().observed.unwrap_or_default())
        }
        fn write_ui_setting(&mut self, _: Setting) -> Result<(), String> {
            panic!("remote editor must not use synchronous write")
        }
        fn begin_async_editor_preference(&mut self, setting: Setting) -> bool {
            self.actions.borrow_mut().push(setting);
            self.status.set(EditorPreferenceStatus {
                phase: Phase::Saving,
                ..self.status.get()
            });
            true
        }
    }
    impl DesktopAdapter for Remote {}
    let status = Rc::new(Cell::new(EditorPreferenceStatus {
        observed: Some(EditorPreferences::default()),
        login_current: true,
        phase: Phase::Ready,
        font_size_known: true,
        font_family_known: false,
        syntax_theme_known: true,
        quote_policy_known: true,
    }));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state
        .workspace
        .write_setting(Setting::EditorFontSize { points: 24 })
        .unwrap();
    state.desktop = Box::new(Remote {
        status: status.clone(),
        actions: actions.clone(),
    });
    state.open_settings(Some("editor"));
    assert_eq!(state.editor_font_size(), 13);
    state.editor_size_gesture(SliderGesture::Preview(16.0));
    state.editor_size_gesture(SliderGesture::Preview(19.0));
    assert_eq!(state.settings.settings_content.editor_font_size_draft, Some(19));
    assert_eq!(state.editor_font_size(), 13);
    assert!(actions.borrow().is_empty());
    state.editor_size_gesture(SliderGesture::Cancel);
    assert!(state.settings.settings_content.editor_font_size_draft.is_none());
    assert!(actions.borrow().is_empty());
    state.editor_size_gesture(SliderGesture::Preview(17.0));
    state.set_settings_section("general");
    state.set_settings_section("editor");
    state.editor_size_gesture(SliderGesture::Commit(21.0));
    assert!(actions.borrow().is_empty());
    state.editor_size_gesture(SliderGesture::Preview(17.0));
    state.editor_size_gesture(SliderGesture::Preview(19.0));
    state.editor_size_gesture(SliderGesture::Commit(21.0));
    assert_eq!(
        *actions.borrow(),
        vec![Setting::EditorFontSize { points: 21 }]
    );
    assert_eq!(state.editor_font_size(), 13);
    assert!(state.settings.settings_content.editor_font_size_draft.is_none());
    state.save_editor_font_size(22);
    assert_eq!(actions.borrow().len(), 1);
    status.set(EditorPreferenceStatus {
        phase: Phase::Ready,
        observed: Some(EditorPreferences {
            font_size: 21,
            ..Default::default()
        }),
        ..status.get()
    });
    assert_eq!(state.editor_font_size(), 21);
    state.save_editor_font_family(datazen_ui_api::EditorFontFamily::Bundled);
    assert_eq!(
        actions.borrow().len(),
        2,
        "explicit fallback choice must reach the raw remote CAS"
    );
    assert!(state
        .workspace
        .read_settings()
        .contains(&Setting::EditorFontSize { points: 24 }));
}
