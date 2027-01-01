//! T390 audit: the SettingsContent shell port, verified against the
//! React source re-read line by line
//! (`windows/settings/SettingsContent.tsx` — the expectations below
//! are re-derived from its JSX and handlers). Element evidence comes
//! from `Runtime::elements()`, presses go through real pointer events
//! (the `ai_settings_section_audit` harness pattern).

use rune::{col, El, Env, Runtime};

use datazen_ui::views::settings_content::SettingsContent;
use datazen_ui::views::settings_content_state::{
    SettingsContentState, SettingsField, SettingsSelect,
};
use datazen_ui::{view as app_view, AppState, Section};
use datazen_ui_api::types::{DefaultTableSort, GridDensity, LogLevel, RowCountMode};
use datazen_ui_api::{
    format_shortcut_for_display, get_action_shortcut, normalize_shortcut_input, BuiltinLanguage,
    ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, KeymapAction, NativeFkPrediction,
    NativeKeymapSettings, NativeLogPath, NativeSelectLimit, Setting, TablePage,
    DESKTOP_NOT_IMPLEMENTED,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

#[derive(Clone)]
struct AuditState {
    content: SettingsContentState,
    dark: bool,
    // the host's records
    fields: Vec<SettingsField>,
    section_picks: Vec<&'static str>,
    back_presses: usize,
}

impl AuditState {
    fn empty() -> Self {
        Self {
            content: SettingsContentState::new(),
            dark: true,
            fields: Vec::new(),
            section_picks: Vec::new(),
            back_presses: 0,
        }
    }
}

/// A marker element for a child-section slot (the landed port's El in
/// production; the audit pins its placement by key).
fn slot(key: &str) -> El {
    col().key(format!("{key}-slot")).h(8.0).w_full()
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    SettingsContent::<AuditState>::new(&s.content, s.dark)
        .language_options(
            &[
                ("zh-CN".to_owned(), "重复包".to_owned()),
                ("ja".to_owned(), "日本語".to_owned()),
            ],
            &[("ja".to_owned(), "重複拡張".to_owned())],
        )
        .language_packs_card(Some(slot("language-packs")))
        .update_section(Some(slot("update-section")))
        .on_select_section(|s, id| {
            s.section_picks.push(id);
            s.content.select_section(id);
        })
        .on_update_field(|s, field| s.fields.push(field))
        .on_select_toggle(|s, which| s.content.toggle_select(which))
        .on_select_close(|s| s.content.close_select())
        .build()
}

fn rt(scene: AuditState) -> Runtime<AuditState> {
    let mut rt = Runtime::new(
        scene,
        view,
        (1100.0, 1400.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn has<S: 'static>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn settle<S: 'static>(rt: &mut Runtime<S>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

/// A direct state mutation outside a handler: mark the state dirty
/// (the next frame re-runs the view) and settle.
fn reseed<S: 'static>(rt: &mut Runtime<S>) {
    rt.invalidate();
    settle(rt);
}

fn press<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let point = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out and pressable"));
    rt.pointer_move(point.0, point.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(point.0, point.1);
    rt.pointer_up(point.0, point.1);
    settle(rt);
}

// The live page reads typed ports instead of the removed optimistic
// editor/data-browsing mirror. This fixture is confined to the integration
// test; it never fabricates an unsupported capability in product code.
#[derive(Clone, Default)]
struct LivePreferences {
    keymap: Rc<RefCell<NativeKeymapSettings>>,
    limit: Rc<Cell<bool>>,
    limit_writes: Rc<Cell<usize>>,
    reset_writes: Rc<Cell<usize>>,
    keymap_writes: Rc<Cell<usize>>,
    pool: Rc<Cell<Option<u32>>>,
    pool_writes: Rc<Cell<usize>>,
    language: Rc<Cell<Option<BuiltinLanguage>>>,
    language_writes: Rc<Cell<usize>>,
    async_language: Rc<Cell<Option<datazen_ui_api::ports::LanguagePreferenceStatus>>>,
    async_language_refreshes: Rc<Cell<usize>>,
    async_language_requests: Rc<RefCell<Vec<BuiltinLanguage>>>,
    // False is the default meaning "not disabled" for each safety preference.
    disabled_behavior: Rc<Cell<[bool; 4]>>,
    behavior_writes: Rc<RefCell<Vec<(usize, bool)>>>,
    logging_supported: Rc<Cell<bool>>,
    logging_refused: Rc<Cell<bool>>,
    log_level: Rc<Cell<Option<LogLevel>>>,
    log_path: Rc<RefCell<String>>,
    log_path_writes: Rc<Cell<usize>>,
    log_dir_opens: Rc<Cell<usize>>,
}

datazen_ui_api::default_desktop_ports!(LivePreferences, except PreferencesPort, ApplicationPort);

impl datazen_ui_api::ports::ConnectionPort for LivePreferences {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl LivePreferences {
    fn write_behavior(&self, index: usize, enabled: bool) -> Result<(), String> {
        let mut disabled = self.disabled_behavior.get();
        disabled[index] = !enabled;
        self.disabled_behavior.set(disabled);
        self.behavior_writes.borrow_mut().push((index, enabled));
        Ok(())
    }
}

impl datazen_ui_api::ports::ApplicationPort for LivePreferences {
    fn read_native_logging_level(&self) -> Option<Result<LogLevel, ()>> {
        self.logging_supported.get().then(|| {
            if self.logging_refused.get() {
                Err(())
            } else {
                Ok(self.log_level.get().unwrap_or(LogLevel::Warn))
            }
        })
    }

    fn read_native_log_path(&self) -> Option<Result<NativeLogPath, ()>> {
        self.logging_supported.get().then(|| {
            Ok(NativeLogPath {
                configured: self.log_path.borrow().clone(),
                default: std::env::temp_dir().to_string_lossy().into_owned(),
            })
        })
    }

    fn supports_native_log_directory(&self) -> bool {
        self.logging_supported.get()
    }

    fn open_native_log_directory(&self) -> Result<(), String> {
        self.log_dir_opens.set(self.log_dir_opens.get() + 1);
        Ok(())
    }

    fn set_native_log_path(&mut self, path: &str) -> Result<(), String> {
        self.log_path_writes.set(self.log_path_writes.get() + 1);
        *self.log_path.borrow_mut() = path.to_owned();
        Ok(())
    }

    fn set_native_log_level(&mut self, level: LogLevel) -> Result<(), String> {
        self.log_level.set(Some(level));
        Ok(())
    }
}

impl datazen_ui_api::ports::PreferencesPort for LivePreferences {
    fn read_async_language_preference(
        &self,
    ) -> Option<datazen_ui_api::ports::LanguagePreferenceStatus> {
        self.async_language.get()
    }

    fn refresh_async_language_preference(&mut self) {
        use datazen_ui_api::ports::LanguagePreferencePhase as Phase;
        if let Some(mut status) = self.async_language.get() {
            if !matches!(status.phase, Phase::Reading | Phase::Saving) {
                self.async_language_refreshes
                    .set(self.async_language_refreshes.get() + 1);
                status.phase = Phase::Reading;
                self.async_language.set(Some(status));
            }
        }
    }

    fn begin_async_language_preference(&mut self, locale: BuiltinLanguage) -> bool {
        use datazen_ui_api::ports::LanguagePreferencePhase as Phase;
        let Some(mut status) = self.async_language.get() else {
            return false;
        };
        if status.phase != Phase::Ready || status.observed == Some(locale) {
            return false;
        }
        self.async_language_requests.borrow_mut().push(locale);
        status.phase = Phase::Saving;
        self.async_language.set(Some(status));
        true
    }

    fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
        Ok(vec![Setting::BuiltinLanguage {
            locale: self.language.get().unwrap_or(BuiltinLanguage::English),
        }])
    }

    fn write_ui_setting(&mut self, setting: Setting) -> Result<(), String> {
        let Setting::BuiltinLanguage { locale } = setting else {
            return Err(DESKTOP_NOT_IMPLEMENTED.into());
        };
        self.language.set(Some(locale));
        self.language_writes.set(self.language_writes.get() + 1);
        Ok(())
    }

    fn read_native_confirm_row_delete(&self) -> Result<bool, String> {
        Ok(!self.disabled_behavior.get()[0])
    }
    fn write_native_confirm_row_delete(&mut self, enabled: bool) -> Result<(), String> {
        self.write_behavior(0, enabled)
    }
    fn read_native_auto_commit(&self) -> Result<bool, String> {
        Ok(!self.disabled_behavior.get()[1])
    }
    fn write_native_auto_commit(&mut self, enabled: bool) -> Result<(), String> {
        self.write_behavior(1, enabled)
    }
    fn read_native_safe_mode(&self) -> Result<bool, String> {
        Ok(!self.disabled_behavior.get()[2])
    }
    fn write_native_safe_mode(&mut self, enabled: bool) -> Result<(), String> {
        self.write_behavior(2, enabled)
    }
    fn read_native_confirm_dangerous_execution(&self) -> Result<bool, String> {
        Ok(!self.disabled_behavior.get()[3])
    }
    fn write_native_confirm_dangerous_execution(&mut self, enabled: bool) -> Result<(), String> {
        self.write_behavior(3, enabled)
    }

    fn native_keymap_settings(&self) -> Option<NativeKeymapSettings> {
        Some(self.keymap.borrow().clone())
    }

    fn can_reset_native_custom_shortcuts(&self) -> bool {
        true
    }

    fn reset_native_custom_shortcuts(&mut self) -> Result<(), String> {
        self.reset_writes.set(self.reset_writes.get() + 1);
        self.keymap.borrow_mut().custom.clear();
        Ok(())
    }

    fn write_native_keymap_override(
        &mut self,
        action: KeymapAction,
        binding: Option<&str>,
    ) -> Result<(), String> {
        self.keymap_writes.set(self.keymap_writes.get() + 1);
        let mut settings = self.keymap.borrow_mut();
        if let Some(binding) = binding {
            settings
                .custom
                .insert(action.as_str().to_owned(), binding.to_owned());
        } else {
            settings.custom.remove(action.as_str());
        }
        Ok(())
    }

    fn native_fk_prediction(&self) -> Option<NativeFkPrediction> {
        Some(NativeFkPrediction {
            enabled: false,
            revision: 1,
        })
    }

    fn read_native_select_limit(&self) -> Result<NativeSelectLimit, String> {
        Ok(NativeSelectLimit {
            explicit: Some(self.limit.get()),
            effective_rows: self.limit.get().then_some(1000),
        })
    }

    fn write_native_select_limit(&mut self, enabled: bool) -> Result<(), String> {
        self.limit_writes.set(self.limit_writes.get() + 1);
        self.limit.set(enabled);
        Ok(())
    }

    fn read_native_auto_chart_on_query(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn read_native_new_profile_pool_default(&self) -> Result<Option<u32>, String> {
        Ok(Some(self.pool.get().unwrap_or(10)))
    }

    fn write_native_new_profile_pool_default(
        &mut self,
        expected: u32,
        size: u32,
    ) -> Result<(), String> {
        assert_eq!(expected, self.pool.get().unwrap_or(10));
        assert!((1..=100).contains(&size));
        self.pool_writes.set(self.pool_writes.get() + 1);
        self.pool.set(Some(size));
        Ok(())
    }

    fn read_native_row_count_mode(&self) -> Result<RowCountMode, String> {
        Ok(RowCountMode::Auto)
    }

    fn read_native_default_table_sort(&self) -> Result<DefaultTableSort, String> {
        Ok(DefaultTableSort::None)
    }

    fn read_native_grid_density(&self) -> Result<GridDensity, String> {
        Ok(GridDensity::Standard)
    }

    fn read_native_row_count_estimate_threshold(&self) -> Result<u64, String> {
        Ok(10000)
    }

    fn read_native_grid_alternating_rows(&self) -> Result<bool, String> {
        Ok(false)
    }
    fn read_native_grid_row_numbers(&self) -> Result<bool, String> {
        Ok(true)
    }
    fn read_native_grid_auto_hide_scrollbar(&self) -> Result<bool, String> {
        Ok(false)
    }
}

impl datazen_ui_api::ports::TablePort for LivePreferences {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for LivePreferences {}

fn live(host: LivePreferences, section: &str) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.desktop = Box::new(host);
    state.active = Section::Settings;
    state.set_settings_section(section);
    let mut rt = Runtime::new(state, app_view, (1100., 1600.), Env::new(false, 1.0));
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

// ---- the nav ----------------------------------------------------------------

/// The mount shape: the rail, both groups, all twelve items, the
/// active highlight on general.
#[test]
fn mount_renders_the_nav_and_the_general_section() {
    let rt = rt(AuditState::empty());
    for key in [
        "settings-nav",
        "settings-nav-group-app",
        "settings-nav-group-integration",
        "settings-nav-general",
        "settings-nav-appearance",
        "settings-nav-dataBrowsing",
        "settings-nav-editor",
        "settings-nav-behavior",
        "settings-nav-logging",
        "settings-nav-ai",
        "settings-nav-prompts",
        "settings-nav-mcpServer",
        "settings-nav-mcpClient",
        "settings-nav-tunnels",
        "settings-nav-extensions",
        "settings-content",
        "settings-section-general",
        "settings-language-select-trigger",
        "language-packs-slot",
        "update-section-slot",
        // The version read never landed: the About line stays hidden.
    ] {
        assert!(has(&rt, key), "{key} renders");
    }
    assert!(
        !has(&rt, "settings-app-version"),
        "no version line without the read"
    );
    assert!(!has(&rt, "settings-back"), "no back button without onBack");
    assert_eq!(rt.state.content.active_section, "general");
}

#[test]
fn general_keeps_language_named_and_omits_empty_contribution_spacing() {
    let rt = rt(AuditState::empty());
    let language = rt
        .elements()
        .into_iter()
        .find(|entry| {
            !entry.exiting && entry.key.as_deref() == Some("settings-language-select-trigger")
        })
        .expect("the language picker is rendered");
    assert_eq!(language.role, "combobox");
    assert_eq!(
        language.label.as_deref(),
        Some(datazen_ui::i18n::t("settings.language"))
    );
    assert!(language.focusable);
    assert!(!has(&rt, "settings-contributions-General"));
    assert!(has(&rt, "language-packs-slot"));
    assert!(has(&rt, "update-section-slot"));
}

/// The nav press switches the section (the content follows, the
/// previous section's rows disappear).
#[test]
fn the_nav_press_switches_sections() {
    let mut rt = live(LivePreferences::default(), "general");
    press(&mut rt, "settings-nav-editor");
    assert!(has(&rt, "settings-section-editor"));
    assert!(!has(&rt, "settings-section-general"));
    assert!(!has(&rt, "settings-language-select-trigger"));
    assert_eq!(rt.state.settings_section(), "editor");
    press(&mut rt, "settings-nav-tunnels");
    assert!(has(&rt, "settings-section-tunnels"));
    assert!(!has(&rt, "settings-snippets"));
    press(&mut rt, "settings-nav-ai");
    assert!(has(&rt, "settings-section-ai"));
    press(&mut rt, "settings-nav-extensions");
    assert!(has(&rt, "settings-section-extensions"));
}

#[test]
fn inactive_nav_row_hover_tints_its_glyph_and_label_without_selecting_it() {
    for (dark, secondary, foreground) in [
        (false, "#58708dff", "#26364dff"),
        (true, "#8b94a7ff", "#e6eaf2ff"),
    ] {
        let mut rt = rt(AuditState {
            dark,
            ..AuditState::empty()
        });
        let inks = |rt: &Runtime<AuditState>, key: &str| {
            let elements = rt.elements();
            let row = elements
                .iter()
                .position(|e| !e.exiting && e.key.as_deref() == Some(key))
                .expect("row is mounted");
            elements
                .iter()
                .filter(|e| !e.exiting && e.parent == Some(row))
                .filter_map(|e| e.text_color.map(|color| color.hex()))
                .collect::<Vec<_>>()
        };
        let point_in_padding = |rt: &Runtime<AuditState>, key: &str| {
            let [x, y, _, h] = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap()
                .rect;
            (x + 3.0, y + h / 2.0)
        };
        let inactive = "settings-nav-appearance";
        let active = "settings-nav-general";
        assert_eq!(inks(&rt, inactive), [secondary, secondary]);
        let (x, y) = point_in_padding(&rt, inactive);
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(inks(&rt, inactive), [foreground, foreground]);
        assert!(rt.state.section_picks.is_empty(), "hover does not navigate");

        let (x, y) = point_in_padding(&rt, active);
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(inks(&rt, active), ["#4fc3f7ff", "#4fc3f7ff"]);
        assert_eq!(inks(&rt, inactive), [secondary, secondary]);
        assert_eq!(rt.state.content.active_section, "general");
    }
}

/// A port without saved tunnels remains honest about its capability.
#[test]
fn an_unslotted_delegated_section_mounts_its_key() {
    let rt = live(LivePreferences::default(), "tunnels");
    assert!(has(&rt, "settings-section-tunnels"));
    assert!(has(&rt, "settings-nav-tunnels"));
    assert!(!rt.state.desktop.supports_native_saved_tunnels());
    assert!(rt.elements().iter().any(|element| !element.exiting
        && element
            .text
            .as_deref()
            .is_some_and(|text| text.contains("尚不可用"))));
}

// ---- the back button ---------------------------------------------------------

/// `onBack` gates the back button; the press routes to the host.
#[test]
fn the_back_button_follows_the_slot() {
    let scene = AuditState::empty();
    let mut rt = Runtime::new(
        scene,
        |s: &AuditState, _cx: &mut rune::Cx<AuditState>| {
            SettingsContent::<AuditState>::new(&s.content, s.dark)
                .on_back(|s| {
                    s.back_presses += 1;
                })
                .on_update_field(|_s, _f| {})
                .on_select_toggle(|_s, _w| {})
                .on_select_close(|_s| {})
                .build()
        },
        (1100.0, 800.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(has(&rt, "settings-back"));
    assert_eq!(rt.state.back_presses, 0);
    let point = rt.find("settings-back").expect("back is pressable");
    rt.pointer_move(point.0, point.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(point.0, point.1);
    rt.pointer_up(point.0, point.1);
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.back_presses, 1);
}

// ---- the capabilities gates --------------------------------------------------

/// The web capabilities narrow the rail to the five shared sections
/// and hide the update slot (the `updater` gate).
#[test]
fn web_capabilities_narrow_the_nav_and_hide_update() {
    let scene = AuditState::empty();
    let mut rt = Runtime::new(
        scene,
        |s: &AuditState, _cx: &mut rune::Cx<AuditState>| {
            SettingsContent::<AuditState>::new(&s.content, s.dark)
                .capabilities(&datazen_ui::platform::capabilities::WEB_CAPABILITIES)
                .on_update_field(|_s, _f| {})
                .on_select_toggle(|_s, _w| {})
                .on_select_close(|_s| {})
                .build()
        },
        (1100.0, 800.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    for key in [
        "settings-nav-general",
        "settings-nav-appearance",
        "settings-nav-dataBrowsing",
        "settings-nav-editor",
        "settings-nav-behavior",
    ] {
        assert!(has(&rt, key), "{key} renders on web");
    }
    for key in [
        "settings-nav-logging",
        "settings-nav-ai",
        "settings-nav-prompts",
        "settings-nav-mcpServer",
        "settings-nav-mcpClient",
        "settings-nav-tunnels",
        "settings-nav-extensions",
    ] {
        assert!(!has(&rt, key), "{key} stays off the web rail");
    }
    // The update slot was NOT supplied in this scene anyway; the gate
    // itself is the state helper's unit rule (below).
}

// ---- the data browsing section ----------------------------------------------

#[test]
fn the_data_browsing_section_mounts_its_rows() {
    let host = LivePreferences::default();
    let mut rt = live(host.clone(), "dataBrowsing");
    for key in [
        "settings-page-size-preset-trigger",
        "table-data-settings-section",
        "settings-new-profile-pool-trigger",
        "settings-limit-select-results",
        "settings-auto-chart",
        "settings-workflow-step-order-trigger",
    ] {
        assert!(has(&rt, key), "{key} renders");
    }
    assert!(!has(&rt, "settings-query-result-limit-trigger"));
    assert_eq!(host.limit_writes.get(), 0);
    press(&mut rt, "settings-limit-select-results");
    assert!(has(&rt, "settings-query-result-limit-trigger"));
    assert!(host.limit.get());
    assert_eq!(host.limit_writes.get(), 1);
    press(&mut rt, "settings-limit-select-results");
    assert!(!has(&rt, "settings-query-result-limit-trigger"));
    assert!(!host.limit.get());
    assert_eq!(host.limit_writes.get(), 2);
}

#[test]
fn the_limit_toggle_and_the_behavior_toggles_write_through() {
    let host = LivePreferences::default();
    let mut rt = live(host.clone(), "behavior");
    let keys = [
        "settings-confirm-delete-switch",
        "settings-auto-commit-switch",
        "settings-safe-mode-switch",
        "settings-confirm-dangerous-switch",
    ];
    assert!(has(&rt, "settings-behavior-retention"));
    assert!(
        !has(&rt, "data-cleanup-workflow-run"),
        "unsupported retention stays unavailable"
    );
    assert!(host.behavior_writes.borrow().is_empty());
    for (index, key) in keys.into_iter().enumerate() {
        assert!(has(&rt, key), "{key} renders");
        press(&mut rt, key);
        assert_eq!(host.behavior_writes.borrow().last(), Some(&(index, false)));
        assert!(host.disabled_behavior.get()[index]);
        press(&mut rt, key);
        assert_eq!(host.behavior_writes.borrow().last(), Some(&(index, true)));
        assert!(!host.disabled_behavior.get()[index]);
    }
    assert_eq!(host.behavior_writes.borrow().len(), 8);
}

// ---- the editor section ------------------------------------------------------

#[test]
fn the_editor_section_mounts_its_rows_and_the_keymap_card() {
    let rt = live(LivePreferences::default(), "editor");
    for key in [
        "settings-font-size-slider",
        "settings-font-size-value",
        "settings-editor-font-family-trigger",
        "settings-sql-syntax-theme-trigger",
        "settings-sql-syntax-preview",
        "settings-completion-quote-policy-trigger",
        "settings-completion-table-prefix-switch",
        "settings-toggle-enableFkPrediction-switch",
        "settings-keymap-preset-trigger",
        "settings-keymap-customize",
        "settings-keymap-row-execute",
        "settings-keymap-row-executeAll",
        "settings-keymap-row-newQuery",
        "settings-keymap-row-closeTab",
        "settings-keymap-row-saveQuery",
        "settings-keymap-row-formatSql",
        "settings-keymap-input-execute",
        "settings-keymap-kbd-execute",
        "settings-snippets",
    ] {
        assert!(has(&rt, key), "{key} renders");
    }
    assert!(!has(&rt, "settings-keymap-reset"));
}

#[test]
fn the_keymap_reset_button_appears_with_custom_entries() {
    let host = LivePreferences::default();
    host.keymap
        .borrow_mut()
        .custom
        .insert("execute".to_owned(), "Ctrl-t".to_owned());
    let mut rt = live(host.clone(), "editor");
    assert!(has(&rt, "settings-keymap-reset"));
    assert_eq!(host.reset_writes.get(), 0);
    press(&mut rt, "settings-keymap-reset");
    assert_eq!(host.reset_writes.get(), 1);
    assert!(host.keymap.borrow().custom.is_empty());
    assert!(!has(&rt, "settings-keymap-reset"));
}

// ---- the logging section -----------------------------------------------------

#[test]
fn the_logging_section_mounts_its_rows() {
    let host = LivePreferences::default();
    host.logging_supported.set(true);
    let mut rt = live(host.clone(), "logging");
    for key in [
        "settings-log-level-trigger",
        "settings-log-path-input",
        "settings-log-path-browse",
        "settings-view-logs-button",
    ] {
        assert!(has(&rt, key), "{key} renders");
    }
    press(&mut rt, "settings-log-path-browse");
    assert_eq!(
        rt.file_dialog().expect("real folder picker request").0,
        rune::FileDialogKind::Folder
    );
    rt.resolve_file_dialog(None).expect("cancel folder request");
    settle(&mut rt);
    assert_eq!(
        host.log_path_writes.get(),
        0,
        "cancel cannot persist a path"
    );
    press(&mut rt, "settings-log-path-input");
    enter_text(&mut rt, "/tmp/datazen-log-audit");
    settle(&mut rt);
    assert_eq!(*host.log_path.borrow(), "/tmp/datazen-log-audit");
    assert!(host.log_path_writes.get() > 0);
    press(&mut rt, "settings-view-logs-button");
    assert_eq!(host.log_dir_opens.get(), 1);
}

#[test]
fn unavailable_logging_never_mounts_fake_preference_or_picker_controls() {
    let host = LivePreferences::default();
    let unsupported = live(host.clone(), "logging");
    assert!(has(&unsupported, "settings-section-logging"));
    assert!(!has(&unsupported, "settings-log-level-trigger"));
    assert!(!has(&unsupported, "settings-log-path-browse"));
    assert!(!has(&unsupported, "settings-view-logs-button"));
    host.logging_supported.set(true);
    host.logging_refused.set(true);
    let refused = live(host.clone(), "logging");
    assert!(has(&refused, "settings-logging-unavailable"));
    assert!(!has(&refused, "settings-log-level-trigger"));
    assert!(!has(&refused, "settings-log-path-browse"));
    assert_eq!(host.log_path_writes.get(), 0);
    assert_eq!(host.log_dir_opens.get(), 0);
}

#[test]
fn general_language_reads_and_writes_the_committed_host_value() {
    let host = LivePreferences::default();
    let mut rt = live(host.clone(), "general");
    assert_eq!(rt.state.builtin_language(), BuiltinLanguage::English);
    assert_eq!(host.language_writes.get(), 0);
    press(&mut rt, "settings-language-select-trigger");
    let [x, y, w, h] = rt
        .elements()
        .iter()
        .find(|el| !el.exiting && el.role == "option" && el.label.as_deref() == Some("简体中文"))
        .expect("the supported second language")
        .rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt);
    assert_eq!(
        host.language.get(),
        Some(BuiltinLanguage::SimplifiedChinese)
    );
    assert_eq!(host.language_writes.get(), 1);
    assert_eq!(
        rt.state.builtin_language(),
        BuiltinLanguage::SimplifiedChinese
    );
}

#[test]
fn mounted_async_language_is_pending_until_receipt_and_failure_requires_refresh() {
    use datazen_ui_api::ports::{LanguagePreferencePhase as Phase, LanguagePreferenceStatus};
    let host = LivePreferences::default();
    let status = |phase, observed| Some(LanguagePreferenceStatus { phase, observed });
    host.async_language
        .set(status(Phase::Ready, Some(BuiltinLanguage::English)));
    let mut rt = live(host.clone(), "general");
    let trigger = "settings-language-select-trigger";
    let popup = "settings-language-select-content";
    assert_eq!(host.async_language_refreshes.get(), 1);
    assert!(has(&rt, "settings-web-language-status"));
    assert_eq!(rt.state.builtin_language(), BuiltinLanguage::English);
    press(&mut rt, trigger);
    assert!(!has(&rt, popup), "loading cannot open the language picker");
    assert!(host.async_language_requests.borrow().is_empty());

    // Apply an actual owner-confirmed read through the fixture's one port.
    host.async_language
        .set(status(Phase::Ready, Some(BuiltinLanguage::English)));
    reseed(&mut rt);
    let choose_chinese = |rt: &mut Runtime<AppState>| {
        press(rt, trigger);
        let [x, y, w, h] = rt
            .elements()
            .iter()
            .find(|el| {
                !el.exiting && el.role == "option" && el.label.as_deref() == Some("简体中文")
            })
            .expect("the actual shared language option")
            .rect;
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x + w / 2., y + h / 2.);
        settle(rt);
    };
    choose_chinese(&mut rt);
    assert_eq!(
        host.async_language_requests.borrow().as_slice(),
        &[BuiltinLanguage::SimplifiedChinese]
    );
    assert_eq!(
        host.language_writes.get(),
        0,
        "no synchronous or memory save"
    );
    assert_eq!(
        rt.state.builtin_language(),
        BuiltinLanguage::English,
        "queueing does not change locale"
    );
    assert!(has(&rt, "settings-web-language-status"));
    press(&mut rt, trigger);
    assert!(!has(&rt, popup));
    assert_eq!(host.async_language_requests.borrow().len(), 1);

    host.async_language
        .set(status(Phase::WriteFailed, Some(BuiltinLanguage::English)));
    reseed(&mut rt);
    assert!(has(&rt, "settings-web-language-refresh"));
    assert_eq!(rt.state.builtin_language(), BuiltinLanguage::English);
    press(&mut rt, trigger);
    assert!(!has(&rt, popup));
    press(&mut rt, "settings-web-language-refresh");
    assert_eq!(host.async_language_refreshes.get(), 2);
    assert_eq!(host.async_language.get().unwrap().phase, Phase::Reading);
    assert_eq!(
        host.async_language_requests.borrow().len(),
        1,
        "refresh is a read, not a retry write"
    );
    host.async_language
        .set(status(Phase::Ready, Some(BuiltinLanguage::English)));
    reseed(&mut rt);
    choose_chinese(&mut rt);
    assert_eq!(host.async_language_requests.borrow().len(), 2);
    assert_eq!(rt.state.builtin_language(), BuiltinLanguage::English);
    host.async_language.set(status(
        Phase::Ready,
        Some(BuiltinLanguage::SimplifiedChinese),
    ));
    reseed(&mut rt);
    assert_eq!(
        rt.state.builtin_language(),
        BuiltinLanguage::SimplifiedChinese
    );
    assert!(!has(&rt, "settings-web-language-refresh"));
    assert_eq!(host.language_writes.get(), 0);

    // An actual stored custom locale is not mislabeled as the fallback.
    host.async_language.set(status(Phase::Ready, None));
    reseed(&mut rt);
    assert!(has(&rt, "settings-web-language-status"));
    let elements = rt.elements();
    let trigger_path = elements
        .iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(trigger))
        .expect("actual language trigger")
        .path
        .clone()
        + "/";
    assert!(
        elements.iter().any(|el| {
            !el.exiting
                && el.path.starts_with(&trigger_path)
                && el.text.as_deref() == Some("不支持的语言")
        }),
        "a custom saved language is described instead of claiming the fallback is stored"
    );
    press(&mut rt, trigger);
    assert!(
        has(&rt, popup),
        "unsupported stored language allows a deliberate replacement"
    );
    assert_eq!(host.async_language_requests.borrow().len(), 2);
}

// ---- the appearance section --------------------------------------------------

#[test]
fn the_appearance_section_mounts_the_slot() {
    let rt = live(LivePreferences::default(), "appearance");
    assert!(has(&rt, "settings-section-appearance"));
    assert!(has(&rt, "appearance-color-scheme-select-trigger"));
}

// ---- the general section's dynamic rows --------------------------------------

#[test]
fn the_version_line_follows_the_read() {
    let mut rt = rt(AuditState::empty());
    assert!(!has(&rt, "settings-app-version"));
    rt.state.content.note_app_version("1.9.4");
    reseed(&mut rt);
    assert!(has(&rt, "settings-app-version"));
}

// ---- the selects' open state -------------------------------------------------

#[test]
fn the_page_selects_open_one_at_a_time() {
    let mut rt = live(LivePreferences::default(), "general");
    press(&mut rt, "settings-language-select-trigger");
    assert!(has(&rt, "settings-language-select-content"));
    // A real settings section transition retires the old listbox.
    rt.state.set_settings_section("dataBrowsing");
    reseed(&mut rt);
    assert!(!has(&rt, "settings-language-select-content"));
    press(&mut rt, "settings-page-size-preset-trigger");
    assert!(has(&rt, "settings-page-size-preset-content"));
    // Dismissal is still owned by the mounted live select.
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    settle(&mut rt);
    assert!(!has(&rt, "settings-page-size-preset-content"));
}

// The deleted enhancement contribution renderer was never supplied by
// settings_page. Actual typed driver contributions are tested by
// driver_settings_section/native_tests.rs and the mounted Extensions route.

// ---- the keymap seam (lib/keymap.ts, segment 2's T541) -----------------------

#[test]
fn the_keymap_seam_resolves_and_formats() {
    // The pure rules are the state module's unit tests; the shell
    // reads them through the same functions, so pin the wiring: the
    // kbd chip text is the display format of the resolved shortcut.
    let current = get_action_shortcut(KeymapAction::Execute, "default", &BTreeMap::new());
    assert_eq!(format_shortcut_for_display(&current, false), "Ctrl+Enter");
    let normalized = normalize_shortcut_input("cmd + enter");
    assert_eq!(normalized, "Mod-Enter");
}

// ---- the state rules (mirrors, deep links, edits) ----------------------------

#[test]
fn the_deep_link_normalizes_and_re_syncs() {
    let mut state = SettingsContentState::new();
    state.set_initial_section(Some("mcpClient"));
    assert_eq!(state.active_section, "mcpClient");
    state.set_initial_section(Some("not-a-section"));
    assert_eq!(state.active_section, "general");
    state.set_initial_section(None);
    assert_eq!(state.active_section, "general");
}

#[test]
fn the_controlled_inputs_reseed_from_the_typed_host_snapshot() {
    let mut state = SettingsContentState::new();
    let mut settings = NativeKeymapSettings::default();
    settings
        .custom
        .insert("execute".to_owned(), "Ctrl-t".to_owned());
    state.sync_keymap_edits(&settings, false);
    assert_eq!(state.keymap_edit(KeymapAction::Execute).text, "Ctrl+T");
    assert_eq!(state.keymap_edit(KeymapAction::NewQuery).text, "Ctrl+N");
}

fn enter_text(rt: &mut Runtime<AppState>, input: &str) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('a'),
        mods: Default::default(),
    });
    rt.paste(input);
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_keymap_edit_merges_into_the_custom_map() {
    let host = LivePreferences::default();
    let mut rt = live(host.clone(), "editor");
    // A peer updates another action after this page opened. The live save
    // must use the current typed source rather than an old UI mirror.
    host.keymap
        .borrow_mut()
        .custom
        .insert("newQuery".to_owned(), "Ctrl-F8".to_owned());
    host.keymap
        .borrow_mut()
        .custom
        .insert("futureAction".to_owned(), "F9".to_owned());
    for (input, expected) in [("  cmd + s ", "Mod-s"), ("ctrl+F3", "Ctrl-F3")] {
        press(&mut rt, "settings-keymap-input-saveQuery");
        enter_text(&mut rt, input);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        settle(&mut rt);
        // First input equals the inherited binding; no write is necessary.
        assert_eq!(
            host.keymap.borrow().binding(KeymapAction::SaveQuery),
            expected
        );
        assert_eq!(host.keymap.borrow().custom["newQuery"], "Ctrl-F8");
        assert_eq!(host.keymap.borrow().custom["futureAction"], "F9");
    }
    assert_eq!(host.keymap_writes.get(), 1);
    assert_eq!(host.keymap.borrow().custom.len(), 3);
    let edited = rt.elements();
    assert!(edited.iter().any(|element| !element.exiting
        && element.path.contains("settings-keymap-kbd-newQuery")
        && element.text.as_deref() == Some("Ctrl+F8")));
    assert!(edited.iter().any(|element| !element.exiting
        && element.path.contains("settings-keymap-input-newQuery")
        && element.text.as_deref() == Some("Ctrl+F8")));
}

#[test]
fn the_pool_input_rejects_out_of_range_and_writes_only_valid_values() {
    let host = LivePreferences::default();
    let mut rt = live(host.clone(), "dataBrowsing");
    press(&mut rt, "settings-new-profile-pool-trigger");
    assert!(has(&rt, "settings-new-profile-pool-editor"));
    for input in ["999", "0"] {
        press(&mut rt, "settings-new-profile-pool-input");
        enter_text(&mut rt, input);
        press(&mut rt, "settings-new-profile-pool-set");
        assert!(has(&rt, "settings-new-profile-pool-editor-error"));
        assert_eq!(host.pool.get(), None);
        assert_eq!(host.pool_writes.get(), 0);
    }
    press(&mut rt, "settings-new-profile-pool-input");
    enter_text(&mut rt, "42");
    press(&mut rt, "settings-new-profile-pool-set");
    assert!(!has(&rt, "settings-new-profile-pool-editor"));
    assert_eq!(host.pool.get(), Some(42));
    assert_eq!(host.pool_writes.get(), 1);
}

// Driver settings key isolation is exercised by the actual admitted
// contribution persistence tests in the host, not a mock optimistic map.

#[test]
fn general_language_opens_with_return_without_writing() {
    use rune::{Key, KeyEvent, Mods};

    for dark in [false, true] {
        let mut scene = AuditState::empty();
        scene.dark = dark;
        let mut rt = rt(scene);
        const TRIGGER: &str = "settings-language-select-trigger";
        let focused = |rt: &Runtime<AuditState>| {
            rt.elements()
                .into_iter()
                .find(|element| element.focused && !element.exiting)
                .and_then(|element| element.key)
        };
        let press_key = |rt: &mut Runtime<AuditState>, key| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            settle(rt);
        };
        for _ in 0..32 {
            if focused(&rt).as_deref() == Some(TRIGGER) {
                break;
            }
            press_key(&mut rt, Key::Tab);
        }
        assert_eq!(focused(&rt).as_deref(), Some(TRIGGER));
        press_key(&mut rt, Key::Enter);
        assert_eq!(rt.state.content.open_select, Some(SettingsSelect::Language));
        assert!(has(&rt, "settings-language-select-content"));
        assert!(
            rt.state.fields.is_empty(),
            "opening does not persist a language"
        );
        press_key(&mut rt, Key::Escape);
        assert!(rt.state.content.open_select.is_none());
        assert_eq!(focused(&rt).as_deref(), Some(TRIGGER));
        assert!(
            rt.state.fields.is_empty(),
            "dismissal does not persist a language"
        );
    }
}
