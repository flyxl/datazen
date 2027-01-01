//! Settings navigation, transient editing drafts and the shared shell's
//! local fields. Live Data Browsing, Editor and driver preferences read
//! and write their typed host ports; they do not maintain an AppSettings
//! mirror.

use rune::TextEdit;
use datazen_ui_api::{format_shortcut_for_display, KeymapAction, NativeKeymapSettings, KEYMAP_ACTIONS};

use crate::platform::capabilities::PlatformCapabilities;
pub use crate::settings_catalog::parse_settings_section;
use crate::settings_catalog::{SettingsSectionDef, SETTINGS_SECTIONS};

/// `BUILTIN_LOCALES` / `BUILTIN_LOCALE_LABELS` — the two locales the
/// app ships (`packages/frontend/src/locales/builtin-locales.json`,
/// the file `builtinLocales.ts` is generated from).
pub const BUILTIN_LOCALE_OPTIONS: [(&str, &str); 2] = [("en", "English"), ("zh-CN", "简体中文")];

/// `PAGE_SIZE_OPTIONS` — the default page size select's values.
pub use crate::constants::PAGE_SIZE_OPTIONS;
/// `RESULT_LIMIT_OPTIONS` — the query result limit select's values.
pub const RESULT_LIMIT_OPTIONS: [u32; 5] = [1000, 2000, 5000, 10000, 50000];
/// `LOG_LEVEL_OPTIONS` — the values of the log level select (the
/// labels are the capitalized spellings, never translated).
pub const LOG_LEVEL_OPTIONS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];
/// `KEYMAP_PRESET_OPTIONS` — `(value, labelKey)` pairs.
pub const KEYMAP_PRESET_OPTIONS: [(&str, &str); 3] = [
    ("default", "settings.keymap.preset.default"),
    ("dbeaver", "settings.keymap.preset.dbeaver"),
    ("navicat", "settings.keymap.preset.navicat"),
];

/// Which of the page's selects holds its listbox open (the kit select
/// takes the open flag from state; one at a time, the section
/// convention).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSelect {
    /// The general section's language select
    /// (`settings-language-select`).
    Language,
    /// The data-browsing page size select.
    PageSize,
    /// Native custom page-size numeric popover, disclosed by Page Size.
    CustomPageSize,
    /// The data-browsing query result limit select.
    ResultLimit,
    /// Native custom result-limit editor disclosed by the presets.
    CustomResultLimit,
    NativeNewProfilePoolDefault,
    /// The native data-browsing row count select.
    RowCountMode,
    /// The native data-browsing default table sort select.
    DefaultTableSort,
    /// The density of the native table data and query result rows.
    GridDensity,
    /// The data-browsing workflow step order select.
    WorkflowOrder,
    /// The native editor mono-family select.
    EditorFontFamily,
    /// The editor SQL syntax theme select.
    SyntaxTheme,
    /// The editor completion quote policy select.
    QuotePolicy,
    /// The editor keymap preset select.
    KeymapPreset,
    /// The logging level select.
    LogLevel,
}

/// One General, Behavior or Logging edit. The live host owns persistence.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsField {
    Language(String),
    ConfirmOnDelete(bool),
    AutoCommit(bool),
    SafeMode(bool),
    ConfirmDangerousExecution(bool),
    LogLevel(String),
    LogPath(String),
}

crate::state_macros::state_with_defaults! {
    /// Local fields used by the shared General, Behavior and Logging shell.
    #[derive(Clone, Debug, PartialEq)]
    pub struct SettingsMirror {
        pub language: String = "en".to_owned(),
        pub confirm_on_delete: bool = true,
        pub auto_commit: bool = true,
        pub safe_mode: bool = true,
        pub confirm_dangerous_execution: bool = true,
        pub log_level: String = "info".to_owned(),
        pub log_path: String,
    }
}

crate::state_macros::state_with_defaults! {
    /// The settings page's state.
    #[derive(Clone, PartialEq)]
    pub struct SettingsContentState {
        pub(crate) cleanup: super::behavior_live::Cleanup,
        pub(crate) workflow_retention: super::behavior_live::WorkflowRetention,
        /// The selected section id (normalized; unknown ids never land).
        pub active_section: &'static str = "general",
        /// The nav button that armed Space, pending its key release.
        pub(crate) nav_space_target: Option<&'static str>,
        /// The `initialSection` prop's last seen value (the deep-link
        /// sync only fires when the prop actually changes).
        pub initial_section: Option<String>,
        /// The app version read (a rejected read never lands: the About
        /// line stays hidden).
        pub app_version: Option<String>,
        /// `getLogPath`'s answer — the log path input's placeholder.
        pub default_log_path: Option<String>,
        pub(crate) native_startup_diagnostics: super::startup_diagnostics_live::Panel,
        pub(crate) native_log_level_error: Option<String>,
        pub(crate) native_logging_route: Option<Result<datazen_ui_api::types::LogLevel, ()>>,
        pub(crate) native_log_path_route: Option<Result<datazen_ui_api::NativeLogPath, ()>>,
        pub(crate) native_log_path_error: Option<()>,
        pub(crate) native_log_directory_error: Option<()>,

        /// Local fields used by the shared shell.
        pub mirror: SettingsMirror,
        /// Which select holds its listbox open.
        pub open_select: Option<SettingsSelect>,
        /// Validation/write error scoped to the currently disclosed numeric draft.
        pub(crate) custom_number_error: Option<String>,
        /// The actual driver preference listbox, keyed by driver/setting id.
        pub open_contribution_select: Option<String>,
        /// The pool-size draft, seeded from the live port when opened.
        pub pool_size_edit: TextEdit,
        pub(crate) native_time_display: super::native_time_display_live::Panel,
        /// Settings read by the mounted Rune port of React's table-data section.
        pub(crate) native_table_data_settings:
            Option<super::table_data_settings_section::TableDataSettingsState>,
        /// Persisted value-presentation settings backing the migrated editor.
        pub(crate) native_value_presentation_settings:
            Option<super::value_presentation_settings_section::ValuePresentationSettingsSectionState>,
        pub(crate) native_value_presentation_environment: Option<
            crate::support::value_presentation::presentation_plan::PresentationEnvironmentSnapshot,
        >,
        pub(crate) pool_default_at_open: Option<u32>,
        pub(crate) pool_default_route: Result<Option<u32>, String> = Ok(None),
        /// The log path input.
        pub log_path_edit: TextEdit,
        /// The six keymap text drafts, seeded from the current typed host settings.
        keymap_edits: Vec<(KeymapAction, TextEdit)> = KEYMAP_ACTIONS
            .iter()
            .map(|(id, _)| (*id, TextEdit::default()))
            .collect(),
    }
}

impl SettingsContentState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `parseSettingsSection` + the two `setActiveSection` call sites:
    /// a known id selects it, anything else falls back to `general`.
    pub fn set_initial_section(&mut self, initial: Option<&str>) {
        self.nav_space_target = None;
        self.initial_section = initial.map(str::to_owned);
        self.active_section = parse_settings_section(initial.unwrap_or(""));
    }

    /// The nav's own press (no `initialSection` involvement).
    pub fn select_section(&mut self, section: &'static str) {
        self.nav_space_target = None;
        self.active_section = parse_settings_section(section);
    }

    /// `getAppVersion().then(setAppVersion)`.
    pub fn note_app_version(&mut self, version: &str) {
        self.app_version = Some(version.to_owned());
    }

    /// `settingsCommands.getLogPath().then(setDefaultLogPath)`.
    pub fn note_default_log_path(&mut self, path: &str) {
        self.default_log_path = Some(path.to_owned());
    }

    /// Apply a shared shell field after the host accepts its write.
    pub fn apply_field(&mut self, field: &SettingsField) -> bool {
        let mirror = &mut self.mirror;
        match field {
            SettingsField::Language(value) => mirror.language = value.clone(),
            SettingsField::ConfirmOnDelete(value) => mirror.confirm_on_delete = *value,
            SettingsField::AutoCommit(value) => mirror.auto_commit = *value,
            SettingsField::SafeMode(value) => mirror.safe_mode = *value,
            SettingsField::ConfirmDangerousExecution(value) => {
                mirror.confirm_dangerous_execution = *value;
            }
            SettingsField::LogLevel(value) => mirror.log_level = value.clone(),
            SettingsField::LogPath(value) => mirror.log_path = value.clone(),
        }
        true
    }

    /// The kit select's toggle (`on_toggle` / `on_close` pair).
    pub fn toggle_select(&mut self, which: SettingsSelect) {
        self.open_select = crate::ui::select::toggled_menu(self.open_select, which);
    }

    pub fn close_select(&mut self) {
        self.custom_number_error = None;
        self.pool_default_at_open = None;
        self.open_select = None;
        self.open_contribution_select = None;
    }

    pub fn keymap_edit(&self, action: KeymapAction) -> &TextEdit {
        &self.keymap_edits.iter().find(|(id, _)| *id == action)
            .expect("all keymap actions have a text draft").1
    }

    pub fn keymap_edit_mut(&mut self, action: KeymapAction) -> &mut TextEdit {
        &mut self.keymap_edits.iter_mut().find(|(id, _)| *id == action)
            .expect("all keymap actions have a text draft").1
    }

    /// No second persistent keymap or settings projection. Re-seed only the
    /// editor drafts from the same typed settings returned by the live port.
    pub fn sync_keymap_edits(&mut self, settings: &NativeKeymapSettings, is_mac: bool) {
        for (action, edit) in &mut self.keymap_edits {
            *edit = TextEdit::new(format_shortcut_for_display(&settings.binding(*action), is_mac));
        }
    }

    /// `Number(v.toLocaleString())` — the result-limit option values
    /// render with the en-US grouping commas (the label-only format).
    pub fn formatted_rows(value: u32) -> String {
        let text = value.to_string();
        let mut grouped = String::new();
        for (i, ch) in text.chars().enumerate() {
            if i > 0 && (text.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        grouped
    }
}

/// `settingsSectionsForBackend(sections)` — the table filtered by the
/// caller's set. `None` (no capabilities yet) keeps the full
/// desktop-shaped set.
pub fn available_sections(
    capabilities: Option<&PlatformCapabilities>,
) -> Vec<&'static SettingsSectionDef> {
    match capabilities {
        None => SETTINGS_SECTIONS.iter().collect(),
        Some(caps) => SETTINGS_SECTIONS
            .iter()
            .filter(|section| caps.settings_sections.contains(&section.id))
            .collect(),
    }
}

/// `capabilities?.updater ?? true` — the UpdateSection gate.
pub fn updater_enabled(capabilities: Option<&PlatformCapabilities>) -> bool {
    capabilities.map(|caps| caps.updater).unwrap_or(true)
}

/// The version-read gate: `build-constant` forms skip the read (the
/// About line never renders); `None` capabilities read (the
/// desktop-shaped window).
pub fn version_read_enabled(capabilities: Option<&PlatformCapabilities>) -> bool {
    capabilities
        .map(|caps| {
            caps.version_source != crate::platform::capabilities::VersionSource::BuildConstant
        })
        .unwrap_or(true)
}

/// The language dropdown's options: the built-ins, then the installed
/// packs, then the extension locales — every face deduped by value
/// (the `seen` set; the first spelling wins).
pub fn language_options(
    builtin: &[(&str, &str)],
    installed_packs: &[(String, String)],
    extension_locales: &[(String, String)],
) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    builtin
        .iter()
        .copied()
        .chain(
            installed_packs
                .iter()
                .chain(extension_locales)
                .map(|(code, label)| (code.as_str(), label.as_str())),
        )
        .filter(|(code, _)| seen.insert(*code))
        .map(|(code, label)| (code.to_owned(), label.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests;
