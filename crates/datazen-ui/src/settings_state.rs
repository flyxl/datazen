
use crate::constants::*;
use crate::state_def::AppState;
use crate::ui::theme::ThemeMode;
use datazen_ui_api::{ports::EditorPreferences, Setting, SettingsApi, DESKTOP_NOT_IMPLEMENTED};

pub use crate::settings_catalog::{
    parse_settings_section, SettingsSectionDef, SETTINGS_NAV_GROUPS, SETTINGS_SECTIONS,
};

pub(crate) fn stored_builtin_language(settings: &[Setting]) -> datazen_ui_api::BuiltinLanguage {
    settings
        .iter()
        .find_map(|setting| match setting {
            Setting::BuiltinLanguage { locale } => Some(*locale),
            _ => None,
        })
        .unwrap_or_default()
}

pub(crate) fn stored_theme_mode(settings: &[Setting]) -> ThemeMode {
    settings
        .iter()
        .find_map(|setting| match setting {
            Setting::ThemeMode { mode } => ThemeMode::from_wire(mode),
            _ => None,
        })
        .unwrap_or_else(|| {
            match settings.iter().find_map(|setting| match setting {
                Setting::Theme { dark } => Some(*dark),
                _ => None,
            }) {
                Some(true) => ThemeMode::Dark,
                Some(false) => ThemeMode::Light,
                None => ThemeMode::System,
            }
        })
}

#[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
#[derive(Default)]
pub(crate) struct GeneralLocaleEntryWitness {
    next: u64,
    mounted: Option<u64>,
    deadline: Option<std::time::Instant>,
    pub(crate) cached: Option<datazen_ui_api::NativeGeneralLocaleEntryDelivery>,
}

impl AppState {
    pub fn settings_section(&self) -> &'static str {
        self.settings.active_section()
    }

    pub(crate) fn in_settings_section(&self, section: &str) -> bool {
        self.active == crate::types::Section::Settings && self.settings_section() == section
    }

    pub(crate) fn refresh_keymap_drafts(&mut self) {
        if let Some(settings) = self.desktop.native_keymap_settings() {
            self.settings.settings_content.sync_keymap_edits(&settings, cfg!(target_os = "macos"));
        }
    }

    pub fn set_settings_section(&mut self, section: &str) {
        self.settings.begin_section_change();
        crate::views::retire_language_pack_preview(self);
        let section = parse_settings_section(section);
        if section == "general"
            && self.active == crate::types::Section::Settings
            && self.desktop.read_async_language_preference().is_some()
        {
            self.desktop.refresh_async_language_preference();
        }
        self.retire_native_startup_diagnostics();
        crate::views::native_time_display_live::retire(self);
        self.settings.settings_content.editor_font_size_draft = None;
        if section == "editor" {
            self.refresh_paste_in_setting();
            self.refresh_keymap_drafts();
            self.refresh_remote_snippets();
            self.desktop.refresh_async_editor_preferences();
        }
        if section == "dataBrowsing" {
            self.desktop.refresh_native_time_display_settings();
            crate::views::native_data_browsing_settings::refresh(self);
        }
        if section == "logging" {
            let status = self.desktop.read_native_startup_diagnostics();
            self.settings.settings_content
                .native_startup_diagnostics
                .replace(status);
        }
        self.settings.settings_content.native_logging_route = if section == "logging" {
            self.desktop.read_native_logging_level()
        } else {
            None
        };
        self.settings.settings_content.native_log_path_route = if section == "logging" {
            self.desktop.read_native_log_path()
        } else {
            None
        };
        self.settings.settings_content.native_log_path_error = None;
        self.settings.settings_content.native_log_directory_error = None;
        if let Some(Ok(path)) = &self.settings.settings_content.native_log_path_route {
            self.settings.settings_content.log_path_edit = rune::TextEdit::new(path.configured.clone());
        }
        self.settings.settings_content.pool_default_route = if section == "dataBrowsing" {
            self.desktop.read_native_new_profile_pool_default()
        } else {
            Ok(None)
        };

        self.settings.installed_language_packs =
            if section == "general" && self.active == crate::types::Section::Settings {
                Some(self.desktop.read_native_installed_language_packs())
            } else {
                None
            };
        if section != "appearance" || self.active != crate::types::Section::Settings {
            self.settings.appearance_error = None;
        }
        if section != "prompts" || self.active != crate::types::Section::Settings {
            self.retire_native_prompt_confirmation();
        }
        if section != "editor" || self.active != crate::types::Section::Settings {
            self.retire_native_snippet_add();
            self.retire_snippet_delete_confirmation();
        }
        if section != "behavior" || self.active != crate::types::Section::Settings {
            self.retire_settings_cleanup();
            self.settings.settings_content.workflow_retention.retire();
        }
        self.retire_native_tunnel_editor();
        if section == "tunnels" {
            self.refresh_native_tunnels();
        }
        self.settings.native_mcp_launch_saved = None;
        if section == "mcpServer" {
            self.settings.native_mcp_launch_permission = self.desktop.native_mcp_launch_permission();
        }
        if section == "mcpServer"
            && self.active == crate::types::Section::Settings
            && self.desktop.supports_native_mcp_server_settings()
        {
            crate::views::settings::mcp_server_live::enter(self);
        } else {
            self.settings.native_mcp_settings = Default::default();
        }
        self.settings.mcp_stdio_editor = Default::default();
        if section == "mcpClient" && self.active == crate::types::Section::Settings {
            crate::views::settings::mcp_client_live::enter(self);
        } else {
            self.settings.native_mcp_inventory = None;
            self.settings.native_mcp_client = Default::default();
        }
        self.settings.settings_content.select_section(section);
        if section == "appearance" && self.desktop.supports_native_theme_packs() {
            if !self.wapp.wapps_loaded || self.desktop.wapp_listing_is_read_only() {
                self.fetch_wapps();
            }
            self.sync_native_theme_pack();
        }
        if section == "ai" {
            self.refresh_native_ai_profiles();
        } else {
            self.retire_native_skill_inventory();
            self.retire_native_ai_profile_dialog();
        }
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        self.sync_general_locale_entry();
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn general_locale_entry_active(&self) -> bool {
        self.in_settings_section("general")
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    pub(crate) fn sync_general_locale_entry(&mut self) {
        if !self.general_locale_entry_active() {
            self.leave_general_locale_entry();
            return;
        }
        if self.settings.general_locale_entry.mounted.is_some() {
            return;
        }
        let Some(generation) = self.settings.general_locale_entry.next.checked_add(1) else {
            return;
        };
        self.settings.general_locale_entry.next = generation;
        self.settings.general_locale_entry.mounted = Some(generation);
        if self.desktop.begin_native_general_locale_entry(generation) {
            self.settings.general_locale_entry.deadline =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn clear_general_locale_entry(&mut self) {
        if let Some(generation) = self.settings.general_locale_entry.mounted {
            self.desktop.leave_native_general_locale_entry(generation);
        }
        self.settings.general_locale_entry.deadline = None;
        self.settings.general_locale_entry.cached = None;
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn leave_general_locale_entry(&mut self) {
        self.clear_general_locale_entry();
        self.settings.general_locale_entry.mounted = None;
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    pub(crate) fn poll_general_locale_entry(&mut self, tx: &mut rune::Tx) -> bool {
        if !self.general_locale_entry_active() {
            if self.settings.general_locale_entry.mounted.is_some() {
                self.leave_general_locale_entry();
                return true;
            }
            return false;
        }
        let (Some(generation), Some(deadline)) = (
            self.settings.general_locale_entry.mounted,
            self.settings.general_locale_entry.deadline,
        ) else {
            return false;
        };
        let now = std::time::Instant::now();
        if now >= deadline {
            self.clear_general_locale_entry();
            return true;
        }
        if let Some(delivery) = self.desktop.poll_native_general_locale_entry() {
            if delivery.generation == generation {
                self.settings.general_locale_entry.cached = Some(delivery);
                self.settings.general_locale_entry.deadline = None;
                return true;
            }
        }
        tx.wake_after(
            deadline
                .saturating_duration_since(now)
                .min(std::time::Duration::from_millis(35)),
        );
        false
    }

    pub(crate) fn retire_native_startup_diagnostics(&mut self) -> bool {
        let retired = self.settings.settings_content.native_startup_diagnostics.retire();
        if retired {
            self.desktop.invalidate_native_startup_diagnostics();
        }
        retired
    }

    pub fn ui_settings(&self) -> Vec<Setting> {
        match self.desktop.read_ui_settings() {
            Ok(settings) => settings,
            Err(_) => self.workspace.read_settings(),
        }
    }

    pub fn builtin_language(&self) -> datazen_ui_api::BuiltinLanguage {
        if let Some(status) = self.desktop.read_async_language_preference() {
            return status.observed.unwrap_or_default();
        }
        self.desktop
            .read_ui_shell_appearance()
            .map(|appearance| appearance.language)
            .unwrap_or_else(|| stored_builtin_language(&self.ui_settings()))
    }

    pub(crate) fn save_builtin_language(&mut self, code: &str) {
        self.settings.settings_content.close_select();
        if let Some(status) = self.desktop.read_async_language_preference() {
            use datazen_ui_api::ports::LanguagePreferencePhase as Phase;
            if !self.in_settings_section("general") || status.phase != Phase::Ready {
                return;
            }
            let Some(locale) = datazen_ui_api::BuiltinLanguage::from_code(code) else {
                self.settings.settings_error = Some(format!("unsupported built-in language: {code}"));
                return;
            };
            self.desktop.begin_async_language_preference(locale);
            self.settings.settings_error = None;
            return;
        }
        let result = datazen_ui_api::BuiltinLanguage::from_code(code)
            .ok_or_else(|| format!("unsupported built-in language: {code}"))
            .and_then(|locale| self.write_ui_setting(Setting::BuiltinLanguage { locale }));
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        if result.is_ok() {
            self.clear_general_locale_entry();
        }
        self.settings.settings_error = result.err();
    }

    pub(crate) fn editor_preferences(&self) -> EditorPreferences {
        self.desktop
            .read_ui_editor_preferences()
            .unwrap_or_else(|| EditorPreferences::from_settings(&self.ui_settings()))
    }

    pub(crate) fn remote_editor_status(&self) -> Option<datazen_ui_api::ports::EditorPreferenceStatus> {
        self.desktop.read_async_editor_preferences()
    }

    pub(crate) fn editor_preferences_editable(&self) -> bool {
        self.remote_editor_status().is_none_or(|status| {
            status.phase == datazen_ui_api::ports::LanguagePreferencePhase::Ready
                && status.observed.is_some()
        })
    }

    fn submit_remote_editor_preference(&mut self, setting: Setting) -> bool {
        if self.remote_editor_status().is_none() {
            return false;
        }
        if self.in_settings_section("editor") && self.editor_preferences_editable() {
            self.desktop.begin_async_editor_preference(setting);
        }
        true
    }

    pub(crate) fn editor_size_gesture(&mut self, gesture: crate::ui::slider::SliderGesture) {
        use crate::ui::slider::SliderGesture;
        match gesture {
            SliderGesture::Preview(size) if self.in_settings_section("editor") && self.editor_preferences_editable() => {
                self.settings.settings_content.editor_font_size_draft = Some(size as u32);
            }
            SliderGesture::Commit(size) if self.settings.settings_content.editor_font_size_draft.take().is_some() => {
                self.save_editor_font_size(size as u32);
            }
            _ => {
                self.settings.settings_content.editor_font_size_draft = None;
            }
        }
    }

    pub fn editor_font_size(&self) -> u32 {
        self.editor_preferences().font_size
    }

    pub(crate) fn save_editor_font_size(&mut self, points: u32) {
        if self.submit_remote_editor_preference(Setting::EditorFontSize { points }) {
            return;
        }
        if points != self.editor_font_size() {
            self.settings.settings_error = self
                .write_ui_setting(Setting::EditorFontSize { points })
                .err();
        }
    }

    pub(crate) fn native_editor_soft_wrap_policy(&self) -> Option<bool> {
        self.desktop.read_native_editor_soft_wrap().ok().flatten()
    }

    pub(crate) fn save_native_editor_soft_wrap(&mut self, enabled: bool) {
        if !self.on_editor_settings() || self.settings.settings_content.open_select.is_some() {
            return;
        }
        let Some(current) = self.native_editor_soft_wrap_policy() else {
            return;
        };
        if enabled != current {
            self.settings.settings_error = self.desktop.write_native_editor_soft_wrap(enabled).err();
        }
    }

    pub(crate) fn save_editor_font_family(&mut self, family: datazen_ui_api::EditorFontFamily) {
        if !self.in_settings_section("editor") {
            return;
        }
        self.settings.settings_content.close_select();
        if self.submit_remote_editor_preference(Setting::EditorFontFamily { family }) {
            return;
        }
        self.settings.settings_error = self
            .write_ui_setting(Setting::EditorFontFamily { family })
            .err();
    }

    pub(crate) fn editor_completion_quote_policy(
        &self,
    ) -> datazen_ui_api::NativeEditorCompletionQuotePolicy {
        self.editor_preferences().quote_policy
    }

    pub(crate) fn save_editor_completion_quote_policy(
        &mut self,
        policy: datazen_ui_api::NativeEditorCompletionQuotePolicy,
    ) {
        if !self.in_settings_section("editor") {
            return;
        }
        self.settings.settings_content.close_select();
        if self.submit_remote_editor_preference(Setting::EditorCompletionQuotePolicy { policy }) {
            return;
        }
        if policy != self.editor_completion_quote_policy() {
            self.settings.settings_error = self
                .write_ui_setting(Setting::EditorCompletionQuotePolicy { policy })
                .err();
            self.query.active_editor.sql.completion_close();
        }
    }

    pub(crate) fn editor_completion_include_table_prefix(&self) -> bool {
        self.editor_preferences().include_table_prefix
    }

    pub(crate) fn save_editor_completion_include_table_prefix(&mut self, enabled: bool) {
        if !self.on_editor_settings() {
            return;
        }
        if self.submit_remote_editor_preference(Setting::EditorCompletionIncludeTablePrefix { enabled }) {
            return;
        }
        if enabled != self.editor_completion_include_table_prefix() {
            self.settings.settings_error = self
                .write_ui_setting(Setting::EditorCompletionIncludeTablePrefix { enabled })
                .err();
            self.query.active_editor.sql.completion_close();
        }
    }

    pub(crate) fn sql_syntax_theme(&self) -> datazen_ui_api::SqlSyntaxTheme {
        self.editor_preferences().syntax_theme
    }

    pub(crate) fn save_sql_syntax_theme(&mut self, theme: datazen_ui_api::SqlSyntaxTheme) {
        if !self.in_settings_section("editor") {
            return;
        }
        self.settings.settings_content.close_select();
        if self.submit_remote_editor_preference(Setting::SqlSyntaxTheme { theme }) {
            return;
        }
        if theme != self.sql_syntax_theme() {
            self.settings.settings_error = self
                .write_ui_setting(Setting::SqlSyntaxTheme { theme })
                .err();
        }
    }

    pub(crate) fn save_fk_prediction(
        &mut self,
        expected: datazen_ui_api::NativeFkPrediction,
        enabled: bool,
    ) -> Result<(), String> {
        self.desktop.save_native_fk_prediction(expected, enabled)?;
        if expected.enabled != enabled
            && matches!(
                self.schema.er_metadata,
                crate::views::er::metadata::State::Ready(..)
            )
        {
            self.schema.er_graph_epoch = self.schema.er_graph_epoch.wrapping_add(1);
        }
        Ok(())
    }

    pub fn theme_mode(&self) -> ThemeMode {
        self.desktop
            .read_ui_shell_appearance()
            .map(|appearance| appearance.theme)
            .unwrap_or_else(|| {
                stored_theme_mode(&self.desktop.read_ui_settings().unwrap_or_default())
            })
    }

    pub fn dark_theme(&self) -> bool {
        self.theme_mode().resolve_dark(|| self.shell.system_dark.get())
    }

    pub fn write_ui_setting(&mut self, setting: Setting) -> Result<(), String> {
        match self.desktop.write_ui_setting(setting.clone()) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => self.workspace.write_setting(setting),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn write_native_driver_boolean_setting(
        &mut self,
        driver_id: &str,
        setting_key: &str,
        enabled: bool,
    ) {
        self.write_native_driver_setting_value(
            driver_id,
            setting_key,
            serde_json::Value::Bool(enabled),
        );
    }

    pub(crate) fn write_native_driver_setting_value(
        &mut self,
        driver_id: &str,
        setting_key: &str,
        value: serde_json::Value,
    ) {
        if !self.in_settings_section("extensions") {
            return;
        }
        let declared = self
            .desktop
            .native_driver_settings_contributions()
            .iter()
            .any(|contribution| {
                contribution.driver_id == driver_id
                    && contribution.entries.iter().any(|entry| {
                        entry.boolean_setting_key == Some(setting_key)
                            || entry
                                .choice
                                .is_some_and(|choice| choice.setting_key == setting_key)
                    })
            });
        if !declared {
            self.settings.native_driver_settings_error =
                Some("This driver setting is not available in the current build.".into());
            return;
        }
        match self
            .desktop
            .write_native_driver_setting(driver_id, setting_key, value)
        {
            Ok(()) => self.settings.native_driver_settings_error = None,
            Err(error) => self.settings.native_driver_settings_error = Some(error),
        }
    }

    pub fn layout_size(&self, key: &str) -> Option<u32> {
        self.desktop.read_ui_layout_size(key).unwrap_or_else(|| {
            self.ui_settings()
                .into_iter()
                .find_map(|setting| match setting {
                    Setting::Layout { key: region, value } if region == key => Some(value),
                    _ => None,
                })
        })
    }

    pub fn set_layout_size(&mut self, key: &str, value: u32) -> Result<(), String> {
        self.write_ui_setting(Setting::Layout {
            key: key.into(),
            value,
        })
    }

    pub fn sidebar_expanded(&self) -> bool {
        self.sidebar_rail_width() > RAIL_WIDTH_COLLAPSED
    }
    pub fn sidebar_rail_width(&self) -> u32 {
        let w = self
            .layout_size(SIDEBAR_RAIL_WIDTH_KEY)
            .unwrap_or(RAIL_WIDTH_COLLAPSED);
        if w <= RAIL_WIDTH_COLLAPSED {
            RAIL_WIDTH_COLLAPSED
        } else {
            RAIL_WIDTH_EXPANDED
        }
    }
    pub fn toggle_sidebar_expanded(&mut self) {
        let next = if self.sidebar_expanded() {
            RAIL_WIDTH_COLLAPSED
        } else {
            RAIL_WIDTH_EXPANDED
        };
        let _ = self.set_layout_size(SIDEBAR_RAIL_WIDTH_KEY, next);
    }

    pub fn navigator_width(&self) -> u32 {
        crate::splitter::splitter_size(self, NAVIGATOR_WIDTH_KEY, NAVIGATOR_WIDTH_DEFAULT)
            .clamp(NAVIGATOR_WIDTH_MIN, NAVIGATOR_WIDTH_MAX)
    }

    pub fn table_page_size(&self) -> u32 {
        self.ui_settings()
            .iter()
            .find_map(|setting| match setting {
                Setting::TablePageSize { rows } => Some(*rows),
                _ => None,
            })
            .unwrap_or(TABLE_PAGE_SIZE)
    }

    pub fn colw_scope(&self) -> String {
        self.connection.desktop_connection
            .clone()
            .unwrap_or_else(|| "local".into())
    }

    pub fn colw_key(&self, table: &str, column: &str) -> String {
        fn fnv1a64(s: &str) -> u64 {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in s.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            h
        }
        let scoped_view = self
            .selected_bound_table()
            .filter(|target| target.table == table && self.selected_bound_view());
        let identity = if let Some(target) = scoped_view {
            format!(
                "{}\0{}\0{}\0{}\0{}",
                target.connection, target.database, target.schema, table, column
            )
        } else {
            format!("{}\0{}\0{}", self.colw_scope(), table, column)
        };
        format!("colw-{:016x}", fnv1a64(&identity))
    }

    pub fn apply_table_column_widths(&mut self) {
        if !self.table.active.grid.has_page() {
            return;
        }
        let table = self.table.active.grid.table_label().to_owned();
        let cols = self.table.active.grid.cols;
        for col in 0..cols {
            if let Some(name) = self.table.active.grid.column_name(col).map(str::to_owned) {
                let key = self.colw_key(&table, &name);
                if let Some(width) = self.layout_size(&key) {
                    self.table.active.grid.set_col_w(col, width);
                }
            }
        }
    }

    pub fn set_table_column_width(
        &mut self,
        table: &str,
        column: &str,
        width: u32,
    ) -> Result<(), String> {
        let key = self.colw_key(table, column);
        let width = width.max(40);
        self.set_layout_size(&key, width)?;
        if self.table.active.grid.has_page() && self.table.active.grid.table_label() == table {
            if let Some(col) =
                (0..self.table.active.grid.cols).find(|c| self.table.active.grid.column_name(*c) == Some(column))
            {
                self.table.active.grid.set_col_w(col, width);
            }
        }
        Ok(())
    }

    pub fn set_table_page_size(&mut self) {
        let rows = self.settings.page_size_input.text.trim().parse::<u32>();
        match rows {
            Ok(rows) => match self.write_ui_setting(Setting::TablePageSize { rows }) {
                Ok(()) => self.settings.settings_error = None,
                Err(error) => self.settings.settings_error = Some(error),
            },
            Err(_) => self.settings.settings_error = Some("table page size must be a number".into()),
        }
    }
    pub fn set_query_max_rows(&mut self) {
        let rows = self.settings.max_rows_input.text.trim().parse::<u32>();
        match rows {
            Ok(rows) => match self.write_ui_setting(Setting::QueryMaxRows { rows }) {
                Ok(()) => self.settings.settings_error = None,
                Err(error) => self.settings.settings_error = Some(error),
            },
            Err(_) => self.settings.settings_error = Some("query max rows must be a number".into()),
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) fn set_native_app_handle(&mut self, handle: rune::AppHandle<AppState>) {
        self.native_app_handle = Some(handle);
        #[cfg(target_os = "macos")]
        self.apply_macos_appearance(self.theme_mode());
    }

    #[cfg(target_os = "macos")]
    fn apply_macos_appearance(&self, mode: ThemeMode) {
        if let Some(handle) = &self.native_app_handle {
            handle.set_color_scheme(match mode {
                ThemeMode::Light => rune::ColorScheme::Light,
                ThemeMode::Dark => rune::ColorScheme::Dark,
                ThemeMode::System => rune::ColorScheme::System,
            });
        }
    }

    pub(crate) fn save_theme_mode(&mut self, mode: ThemeMode) {
        let error = self
            .write_ui_setting(Setting::ThemeMode {
                mode: mode.as_str().to_owned(),
            })
            .err();
        #[cfg(target_os = "macos")]
        if error.is_none() {
            self.apply_macos_appearance(mode);
            if let Some(handle) = self.native_app_handle.as_ref() {
                crate::views::shell_menu::refresh_tools(handle, self.desktop.as_ref());
            }
        }
        let in_appearance = self.in_settings_section("appearance");
        self.settings.record_theme_result(in_appearance, error);
    }

    pub fn toggle_theme(&mut self) {
        let next = match self.theme_mode() {
            ThemeMode::Dark => ThemeMode::Light,
            _ => ThemeMode::Dark,
        };
        self.save_theme_mode(next);
    }
}


pub const DESKTOP_SETTINGS_SECTIONS: [&str; 7] = [
    "logging",
    "ai",
    "prompts",
    "mcpServer",
    "mcpClient",
    "tunnels",
    "extensions",
];

pub fn all_settings_sections() -> Vec<&'static str> {
    SETTINGS_SECTIONS.iter().map(|section| section.id).collect()
}

pub fn settings_sections_for_backend(sections: &[&str]) -> Vec<&'static SettingsSectionDef> {
    SETTINGS_SECTIONS
        .iter()
        .filter(|section| sections.contains(&section.id))
        .collect()
}

#[cfg(test)]
mod tests;
