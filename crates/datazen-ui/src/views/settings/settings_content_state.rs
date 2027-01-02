
use rune::TextEdit;
use datazen_ui_api::{format_shortcut_for_display, KeymapAction, NativeKeymapSettings, KEYMAP_ACTIONS};

use crate::platform::capabilities::PlatformCapabilities;
pub use crate::settings_catalog::parse_settings_section;
use crate::settings_catalog::{SettingsSectionDef, SETTINGS_SECTIONS};

pub const BUILTIN_LOCALE_OPTIONS: [(&str, &str); 2] = [("en", "English"), ("zh-CN", "简体中文")];

pub use crate::constants::PAGE_SIZE_OPTIONS;
pub const RESULT_LIMIT_OPTIONS: [u32; 5] = [1000, 2000, 5000, 10000, 50000];
pub const LOG_LEVEL_OPTIONS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];
pub const KEYMAP_PRESET_OPTIONS: [(&str, &str); 3] = [
    ("default", "settings.keymap.preset.default"),
    ("dbeaver", "settings.keymap.preset.dbeaver"),
    ("navicat", "settings.keymap.preset.navicat"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSelect {
    Language,
    PageSize,
    CustomPageSize,
    ResultLimit,
    CustomResultLimit,
    NativeNewProfilePoolDefault,
    RowCountMode,
    DefaultTableSort,
    GridDensity,
    WorkflowOrder,
    EditorFontFamily,
    SyntaxTheme,
    QuotePolicy,
    KeymapPreset,
    LogLevel,
}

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
    #[derive(Clone, PartialEq)]
    pub struct SettingsContentState {
        pub(crate) cleanup: super::behavior_live::Cleanup,
        pub(crate) workflow_retention: super::behavior_live::WorkflowRetention,
        pub active_section: &'static str = "general",
        pub(crate) nav_space_target: Option<&'static str>,
        pub initial_section: Option<String>,
        pub app_version: Option<String>,
        pub(crate) native_startup_diagnostics: super::startup_diagnostics_live::Panel,
        pub(crate) native_log_level_error: Option<String>,
        pub(crate) native_logging_route: Option<Result<datazen_ui_api::types::LogLevel, ()>>,
        pub(crate) native_log_path_route: Option<Result<datazen_ui_api::NativeLogPath, ()>>,
        pub(crate) native_log_path_error: Option<()>,
        pub(crate) native_log_directory_error: Option<()>,

        pub open_select: Option<SettingsSelect>,
        pub(crate) custom_number_error: Option<String>,
        pub open_contribution_select: Option<String>,
        pub pool_size_edit: TextEdit,
        pub(crate) editor_font_size_draft: Option<u32>,
        pub(crate) native_time_display: super::native_time_display_live::Panel,
        pub(crate) native_table_data_settings:
            Option<super::table_data_settings_section::TableDataSettingsState>,
        pub(crate) native_value_presentation_settings:
            Option<super::value_presentation_settings_section::ValuePresentationSettingsSectionState>,
        pub(crate) native_value_presentation_environment: Option<
            crate::support::value_presentation::presentation_plan::PresentationEnvironmentSnapshot,
        >,
        pub(crate) pool_default_at_open: Option<u32>,
        pub(crate) pool_default_route: Result<Option<u32>, String> = Ok(None),
        pub log_path_edit: TextEdit,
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

    pub fn set_initial_section(&mut self, initial: Option<&str>) {
        self.nav_space_target = None;
        self.initial_section = initial.map(str::to_owned);
        self.active_section = parse_settings_section(initial.unwrap_or(""));
    }

    pub fn select_section(&mut self, section: &'static str) {
        self.nav_space_target = None;
        self.active_section = parse_settings_section(section);
    }

    pub fn note_app_version(&mut self, version: &str) {
        self.app_version = Some(version.to_owned());
    }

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

    pub fn sync_keymap_edits(&mut self, settings: &NativeKeymapSettings, is_mac: bool) {
        for (action, edit) in &mut self.keymap_edits {
            *edit = TextEdit::new(format_shortcut_for_display(&settings.binding(*action), is_mac));
        }
    }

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

pub fn updater_enabled(capabilities: Option<&PlatformCapabilities>) -> bool {
    capabilities.map(|caps| caps.updater).unwrap_or(true)
}

pub fn version_read_enabled(capabilities: Option<&PlatformCapabilities>) -> bool {
    capabilities
        .map(|caps| {
            caps.version_source != crate::platform::capabilities::VersionSource::BuildConstant
        })
        .unwrap_or(true)
}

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
