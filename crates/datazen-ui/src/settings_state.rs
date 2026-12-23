//! AppState method implementations.

#![allow(unused_imports)]
use crate::constants::*;
use crate::data_grid::DataGrid;
use crate::sql_editor::SqlEditor;
use crate::state_def::*;
use crate::types::{Section, TableView, Tool};
use crate::views::appearance_section::ThemeMode;
use crate::views::{next_connection, workflow_yaml};
use crate::{icons, splitter};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnDraft, ColumnFilter, ColumnSort, ConnectionProfile,
    DashboardWidget, DesktopAdapter, MemoryWorkspace, ProgressSnapshot, QueryApi, Setting,
    SettingsApi, TabKind, TablePage, Tabs, UnimplementedAdapter, Workflow, WorkflowStepResult,
    WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::tok::{self, type_};
use rune::{
    col, oklch, row, text, text_input, App, AppSpec, Color, Cx, El, FileDialogOptions,
    FileDialogResult, Ime, Key, KeyEvent, TextEdit, Titlebar, Tx,
};

/// A6: the 12 settings sections split across 2 nav groups, mirroring the
/// React settings page structure. The id is the deep-link key within the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsSectionDef {
    pub id: &'static str,
    pub label_key: &'static str,
    pub group: &'static str,
}

pub const SETTINGS_NAV_GROUPS: [(&str, &str); 2] = [
    ("app", "settings.nav.group.app"),
    ("integration", "settings.nav.group.integration"),
];

pub const SETTINGS_SECTIONS: [SettingsSectionDef; 12] = [
    SettingsSectionDef {
        id: "general",
        label_key: "settings.general",
        group: "app",
    },
    SettingsSectionDef {
        id: "appearance",
        label_key: "settings.appearance",
        group: "app",
    },
    SettingsSectionDef {
        id: "dataBrowsing",
        label_key: "settings.dataBrowsing",
        group: "app",
    },
    SettingsSectionDef {
        id: "editor",
        label_key: "settings.editor",
        group: "app",
    },
    SettingsSectionDef {
        id: "behavior",
        label_key: "settings.behavior",
        group: "app",
    },
    SettingsSectionDef {
        id: "logging",
        label_key: "settings.logging",
        group: "app",
    },
    SettingsSectionDef {
        id: "ai",
        label_key: "common.aiAssistant",
        group: "integration",
    },
    SettingsSectionDef {
        id: "prompts",
        label_key: "settings.prompts",
        group: "integration",
    },
    SettingsSectionDef {
        id: "mcpServer",
        label_key: "settings.mcp.title",
        group: "integration",
    },
    SettingsSectionDef {
        id: "mcpClient",
        label_key: "settings.mcpClient.title",
        group: "integration",
    },
    SettingsSectionDef {
        id: "tunnels",
        label_key: "settings.tunnels.title",
        group: "integration",
    },
    SettingsSectionDef {
        id: "extensions",
        label_key: "settings.extensions.title",
        group: "integration",
    },
];

pub fn parse_settings_section(value: &str) -> &'static str {
    SETTINGS_SECTIONS
        .iter()
        .find(|section| section.id == value)
        .map(|section| section.id)
        .unwrap_or("general")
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
    /// Deep-link form (A6): the selected settings section key. Unknown keys
    /// normalize to `general` so callers can address any of the 12 sections.
    pub fn settings_section(&self) -> &'static str {
        self.settings_content.active_section
    }

    /// Select a settings section by key (A6). Accepts deep-link ids such as
    /// `appearance` or `mcpServer`; invalid ids fall back to `general`.
    pub fn set_settings_section(&mut self, section: &str) {
        self.appearance_select = None;
        self.native_driver_settings_error = None;
        self.settings_content.close_select();
        crate::views::retire_language_pack_preview(self);
        let section = parse_settings_section(section);
        self.retire_native_startup_diagnostics();
        crate::views::native_time_display_live::retire(self);
        if section == "editor" {
            if let Some(keymap) = self.desktop.native_keymap_settings() {
                self.settings_content.mirror.keymap_preset = keymap.preset.as_str().to_owned();
                self.settings_content.mirror.custom_keymap = keymap.custom.into_iter().collect();
                self.settings_content
                    .sync_edits_from_mirror(cfg!(target_os = "macos"));
            }
        }
        if section == "dataBrowsing" {
            self.desktop.refresh_native_time_display_settings();
            crate::views::native_data_browsing_settings::refresh(self);
        }
        if section == "logging" {
            let status = self.desktop.read_native_startup_diagnostics();
            self.settings_content
                .native_startup_diagnostics
                .replace(status);
        }
        self.settings_content.native_logging_route = if section == "logging" {
            self.desktop.read_native_logging_level()
        } else {
            None
        };
        self.settings_content.native_log_path_route = if section == "logging" {
            self.desktop.read_native_log_path()
        } else {
            None
        };
        self.settings_content.native_log_path_error = None;
        self.settings_content.native_log_directory_error = None;
        if let Some(Ok(path)) = &self.settings_content.native_log_path_route {
            self.settings_content.default_log_path = Some(path.default.clone());
            self.settings_content.mirror.log_path = path.configured.clone();
            self.settings_content.log_path_edit = rune::TextEdit::new(path.configured.clone());
        }
        self.settings_content.pool_default_route = if section == "dataBrowsing" {
            self.desktop.read_native_new_profile_pool_default()
        } else {
            Ok(None)
        };

        self.installed_language_packs =
            if section == "general" && self.active == crate::types::Section::Settings {
                Some(self.desktop.read_native_installed_language_packs())
            } else {
                None
            };
        if section != "appearance" || self.active != crate::types::Section::Settings {
            self.appearance_error = None;
        }
        if section != "prompts" || self.active != crate::types::Section::Settings {
            self.retire_native_prompt_confirmation();
        }
        if section != "editor" || self.active != crate::types::Section::Settings {
            self.retire_native_snippet_add();
            self.retire_snippet_delete_confirmation();
        }
        if section != "behavior" || self.active != crate::types::Section::Settings {
            self.retire_query_retention();
            self.retire_combined_retention();
            self.settings_content.workflow_retention.retire();
        }
        self.retire_native_tunnel_editor();
        if section == "tunnels" {
            self.refresh_native_tunnels();
        }
        self.native_mcp_launch_saved = None;
        if section == "mcpServer" {
            self.native_mcp_launch_permission = self.desktop.native_mcp_launch_permission();
        }
        if section == "mcpServer"
            && self.active == crate::types::Section::Settings
            && self.desktop.supports_native_mcp_server_settings()
        {
            crate::views::settings::mcp_server_live::enter(self);
        } else {
            self.native_mcp_settings = Default::default();
        }
        self.mcp_stdio_editor = Default::default();
        self.native_mcp_inventory = if section == "mcpClient" {
            Some(self.desktop.read_native_mcp_client_inventory())
        } else {
            None
        };
        if section == "mcpClient" && self.active == crate::types::Section::Settings {
            crate::views::settings::mcp_client_live::enter(self);
        } else {
            self.native_mcp_client = Default::default();
        }
        self.settings_content.select_section(section);
        if section == "appearance" && self.desktop.supports_native_theme_packs() {
            if !self.wapps_loaded || self.desktop.wapp_listing_is_read_only() {
                self.fetch_wapps();
            }
            self.sync_native_theme_pack();
        }
        if section == "ai" {
            // The AI refresh checks settings_section() to establish ownership.
            // Select the route first so the first mount reads memory entries,
            // skills and bridge state instead of appearing empty until manual refresh.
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
        self.active == crate::types::Section::Settings && self.settings_section() == "general"
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    pub(crate) fn sync_general_locale_entry(&mut self) {
        if !self.general_locale_entry_active() {
            self.leave_general_locale_entry();
            return;
        }
        if self.general_locale_entry.mounted.is_some() {
            return;
        }
        let Some(generation) = self.general_locale_entry.next.checked_add(1) else {
            return;
        };
        self.general_locale_entry.next = generation;
        self.general_locale_entry.mounted = Some(generation);
        if self.desktop.begin_native_general_locale_entry(generation) {
            self.general_locale_entry.deadline =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn clear_general_locale_entry(&mut self) {
        if let Some(generation) = self.general_locale_entry.mounted {
            self.desktop.leave_native_general_locale_entry(generation);
        }
        self.general_locale_entry.deadline = None;
        self.general_locale_entry.cached = None;
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn leave_general_locale_entry(&mut self) {
        self.clear_general_locale_entry();
        self.general_locale_entry.mounted = None;
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    pub(crate) fn poll_general_locale_entry(&mut self, tx: &mut rune::Tx) -> bool {
        if !self.general_locale_entry_active() {
            if self.general_locale_entry.mounted.is_some() {
                self.leave_general_locale_entry();
                return true;
            }
            return false;
        }
        let (Some(generation), Some(deadline)) = (
            self.general_locale_entry.mounted,
            self.general_locale_entry.deadline,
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
                self.general_locale_entry.cached = Some(delivery);
                self.general_locale_entry.deadline = None;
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
        let retired = self.settings_content.native_startup_diagnostics.retire();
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

    /// A missing or unsupported stored locale keeps the pre-migration UI language.
    pub fn builtin_language(&self) -> datazen_ui_api::BuiltinLanguage {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::BuiltinLanguage { locale } => Some(locale),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(crate) fn save_builtin_language(&mut self, code: &str) {
        self.settings_content.close_select();
        let result = datazen_ui_api::BuiltinLanguage::from_code(code)
            .ok_or_else(|| format!("unsupported built-in language: {code}"))
            .and_then(|locale| self.write_ui_setting(Setting::BuiltinLanguage { locale }));
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        if result.is_ok() {
            // The existing builtin choice is still authoritative; never
            // repaint a previous entry's custom delivery over that choice.
            self.clear_general_locale_entry();
        }
        self.settings_error = result.err();
    }

    /// The font size used by both the Settings slider and the mounted SQL editor.
    pub fn editor_font_size(&self) -> u32 {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::EditorFontSize { points } if setting.validate().is_ok() => Some(points),
                _ => None,
            })
            .unwrap_or(datazen_ui_api::DEFAULT_EDITOR_FONT_SIZE)
    }

    pub(crate) fn save_editor_font_size(&mut self, points: u32) {
        // A held drag can report the same step more than once.
        if points != self.editor_font_size() {
            self.settings_error = self
                .write_ui_setting(Setting::EditorFontSize { points })
                .err();
        }
    }

    /// Native Query and its Settings preview use the same typed mono mode.
    /// Read the committed profile-wide setting; parked SQL drafts never own
    /// independent copies of it. The adapter may omit support for the setting.
    pub(crate) fn native_editor_soft_wrap_policy(&self) -> Option<bool> {
        self.desktop.read_native_editor_soft_wrap().ok().flatten()
    }

    pub(crate) fn save_native_editor_soft_wrap(&mut self, enabled: bool) {
        if !self.on_editor_settings() || self.settings_content.open_select.is_some() {
            return;
        }
        let Some(current) = self.native_editor_soft_wrap_policy() else {
            return;
        };
        if enabled != current {
            self.settings_error = self.desktop.write_native_editor_soft_wrap(enabled).err();
        }
    }

    pub(crate) fn editor_font_family(&self) -> datazen_ui_api::EditorFontFamily {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::EditorFontFamily { family } => Some(family),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(crate) fn save_editor_font_family(&mut self, family: datazen_ui_api::EditorFontFamily) {
        if self.active != crate::types::Section::Settings || self.settings_section() != "editor" {
            return;
        }
        self.settings_content.close_select();
        // An explicit choice replaces a previously unrecognized React CSS family;
        // simply opening Settings or reading the fallback never changes the file.
        self.settings_error = self
            .write_ui_setting(Setting::EditorFontFamily { family })
            .err();
    }

    pub(crate) fn editor_completion_quote_policy(
        &self,
    ) -> datazen_ui_api::NativeEditorCompletionQuotePolicy {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::EditorCompletionQuotePolicy { policy } => Some(policy),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(crate) fn save_editor_completion_quote_policy(
        &mut self,
        policy: datazen_ui_api::NativeEditorCompletionQuotePolicy,
    ) {
        if self.active != crate::types::Section::Settings || self.settings_section() != "editor" {
            return;
        }
        self.settings_content.close_select();
        if policy != self.editor_completion_quote_policy() {
            self.settings_error = self
                .write_ui_setting(Setting::EditorCompletionQuotePolicy { policy })
                .err();
            self.sql.completion_close();
        }
    }

    pub(crate) fn editor_completion_include_table_prefix(&self) -> bool {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::EditorCompletionIncludeTablePrefix { enabled } => Some(enabled),
                _ => None,
            })
            .unwrap_or(true)
    }

    pub(crate) fn save_editor_completion_include_table_prefix(&mut self, enabled: bool) {
        if !self.on_editor_settings() {
            return;
        }
        if enabled != self.editor_completion_include_table_prefix() {
            self.settings_error = self
                .write_ui_setting(Setting::EditorCompletionIncludeTablePrefix { enabled })
                .err();
            self.sql.completion_close();
        }
    }

    pub(crate) fn sql_syntax_theme(&self) -> datazen_ui_api::SqlSyntaxTheme {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::SqlSyntaxTheme { theme } => Some(theme),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(crate) fn save_sql_syntax_theme(&mut self, theme: datazen_ui_api::SqlSyntaxTheme) {
        if self.active != crate::types::Section::Settings || self.settings_section() != "editor" {
            return;
        }
        self.settings_content.close_select();
        if theme != self.sql_syntax_theme() {
            self.settings_error = self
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
                self.er_metadata,
                crate::views::er::metadata::State::Ready(..)
            )
        {
            self.er_graph_epoch = self.er_graph_epoch.wrapping_add(1);
        }
        Ok(())
    }

    /// The active theme mode. React persists `settings.theme.mode`; the Rune
    /// host keeps the same three-way value in `Setting::ThemeMode`. An older
    /// install that only has `themeDark` still reads as light/dark, and a
    /// missing setting is System (follow the OS appearance).
    pub fn theme_mode(&self) -> ThemeMode {
        // Like the old `dark_theme`, a memory-workspace fallback is not a
        // persisted appearance choice: only the real desktop adapter decides
        // light/dark/system. A host that failed to answer is System.
        let settings = self.desktop.read_ui_settings().unwrap_or_default();
        if let Some(mode) = settings.iter().find_map(|setting| match setting {
            Setting::ThemeMode { mode } => ThemeMode::from_wire(mode),
            _ => None,
        }) {
            return mode;
        }
        match settings.into_iter().find_map(|setting| match setting {
            Setting::Theme { dark } => Some(dark),
            _ => None,
        }) {
            Some(true) => ThemeMode::Dark,
            Some(false) => ThemeMode::Light,
            None => ThemeMode::System,
        }
    }

    /// The active appearance: the persisted mode resolved to dark/light, or
    /// the system preference when the mode is System. Memory-workspace
    /// fallback settings are not treated as a persisted theme choice.
    pub fn dark_theme(&self) -> bool {
        match self.theme_mode() {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => self.system_dark.get(),
        }
    }

    /// The snippets in force (T3): the host's once its file store persists
    /// them, the memory port's while it does not. The host's read answers
    /// from its loaded file — memory-speed, like the settings read.
    pub fn write_ui_setting(&mut self, setting: Setting) -> Result<(), String> {
        match self.desktop.write_ui_setting(setting.clone()) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => self.workspace.write_setting(setting),
            Err(error) => Err(error),
        }
    }

    /// Persist one field that the admitted Native driver contribution declares.
    /// Both this view boundary and the adapter validate the field before write.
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
        if self.active != crate::types::Section::Settings || self.settings_section() != "extensions"
        {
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
            self.native_driver_settings_error =
                Some("This driver setting is not available in the current build.".into());
            return;
        }
        match self
            .desktop
            .write_native_driver_setting(driver_id, setting_key, value)
        {
            Ok(()) => self.native_driver_settings_error = None,
            Err(error) => self.native_driver_settings_error = Some(error),
        }
    }

    /// One persisted layout size in points (L1), read from the settings in
    /// force. `None` means the region has never been resized: the caller
    /// applies its default.
    pub fn layout_size(&self, key: &str) -> Option<u32> {
        self.ui_settings()
            .into_iter()
            .find_map(|setting| match setting {
                Setting::Layout { key: region, value } if region == key => Some(value),
                _ => None,
            })
    }

    /// Persist one layout size in points (L1): the splitter stores it once
    /// the drag ends, so a restart reopens the same proportions.
    pub fn set_layout_size(&mut self, key: &str, value: u32) -> Result<(), String> {
        self.write_ui_setting(Setting::Layout {
            key: key.into(),
            value,
        })
    }

    /// A fresh app uses icons only, as in the React workspace. The expanded
    /// icon + label preference is persisted as the rail width in points.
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

    /// L4: navigator panel width in points, clamped to its resizable range.
    pub fn navigator_width(&self) -> u32 {
        crate::splitter::splitter_size(self, NAVIGATOR_WIDTH_KEY, NAVIGATOR_WIDTH_DEFAULT)
            .clamp(NAVIGATOR_WIDTH_MIN, NAVIGATOR_WIDTH_MAX)
    }

    /// The table page size from the settings in force (fallback: the built-in 25).
    pub fn table_page_size(&self) -> u32 {
        self.ui_settings()
            .iter()
            .find_map(|setting| match setting {
                Setting::TablePageSize { rows } => Some(*rows),
                _ => None,
            })
            .unwrap_or(TABLE_PAGE_SIZE)
    }

    /// A4: scope key for per-table column width persistence.
    pub fn colw_scope(&self) -> String {
        self.desktop_connection
            .clone()
            .unwrap_or_else(|| "local".into())
    }

    /// A4: stable layout key for one column width, persisted per table.
    /// Uses a stable FNV-1a hash so the key stays within the Layout key
    /// alphabet (lowercase letters, digits, hyphens) regardless of table or
    /// column name characters.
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

    /// A4: apply persisted column widths for the currently loaded table grid.
    pub fn apply_table_column_widths(&mut self) {
        if !self.grid.has_page() {
            return;
        }
        let table = self.grid.table_label().to_owned();
        let cols = self.grid.cols;
        for col in 0..cols {
            if let Some(name) = self.grid.column_name(col).map(str::to_owned) {
                let key = self.colw_key(&table, &name);
                if let Some(width) = self.layout_size(&key) {
                    self.grid.set_col_w(col, width);
                }
            }
        }
    }

    /// A4: set and persist one table column width (points).
    pub fn set_table_column_width(
        &mut self,
        table: &str,
        column: &str,
        width: u32,
    ) -> Result<(), String> {
        let key = self.colw_key(table, column);
        let width = width.max(40);
        self.set_layout_size(&key, width)?;
        if self.grid.has_page() && self.grid.table_label() == table {
            if let Some(col) =
                (0..self.grid.cols).find(|c| self.grid.column_name(*c) == Some(column))
            {
                self.grid.set_col_w(col, width);
            }
        }
        Ok(())
    }

    /// Set the table page size from the settings input; an invalid value keeps
    /// the old one and shows the port's error.
    pub fn set_table_page_size(&mut self) {
        let rows = self.page_size_input.text.trim().parse::<u32>();
        match rows {
            Ok(rows) => match self.write_ui_setting(Setting::TablePageSize { rows }) {
                Ok(()) => self.settings_error = None,
                Err(error) => self.settings_error = Some(error),
            },
            Err(_) => self.settings_error = Some("table page size must be a number".into()),
        }
    }
    pub fn set_query_max_rows(&mut self) {
        let rows = self.max_rows_input.text.trim().parse::<u32>();
        match rows {
            Ok(rows) => match self.write_ui_setting(Setting::QueryMaxRows { rows }) {
                Ok(()) => self.settings_error = None,
                Err(error) => self.settings_error = Some(error),
            },
            Err(_) => self.settings_error = Some("query max rows must be a number".into()),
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
            // System clears NSApplication.appearance so AppKit delivers subsequent
            // effectiveAppearance changes and themes its menus and native panels.
            handle.set_color_scheme(match mode {
                ThemeMode::Light => rune::ColorScheme::Light,
                ThemeMode::Dark => rune::ColorScheme::Dark,
                ThemeMode::System => rune::ColorScheme::System,
            });
        }
    }

    /// Persist the React theme mode. The host writes one scalar setting;
    /// System is the honest "no override" choice, not a forced dark/light.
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
        if self.active == crate::types::Section::Settings && self.settings_section() == "appearance"
        {
            self.appearance_error = error;
        } else {
            self.settings_error = error;
        }
    }

    pub fn toggle_theme(&mut self) {
        let next = match self.theme_mode() {
            ThemeMode::Dark => ThemeMode::Light,
            _ => ThemeMode::Dark,
        };
        self.save_theme_mode(next);
    }
}

// ── settingsSections.ts (T484): the backend-facing section sets ────────────

/// `DESKTOP_SETTINGS_SECTIONS` — the sections currently supplied
/// by native host services (the F5 wiring's own table; the page's
/// available set is `settings_sections_for_backend` over the
/// capabilities).
pub const DESKTOP_SETTINGS_SECTIONS: [&str; 7] = [
    "logging",
    "ai",
    "prompts",
    "mcpServer",
    "mcpClient",
    "tunnels",
    "extensions",
];

/// `ALL_SETTINGS_SECTIONS` — every section the page knows (the
/// desktop-shaped default until F5's table): the ids of
/// [`SETTINGS_SECTIONS`], in order.
pub fn all_settings_sections() -> Vec<&'static str> {
    SETTINGS_SECTIONS.iter().map(|section| section.id).collect()
}

/// `settingsSectionsForBackend(sections)`: the sections the
/// settings page may show, given the form's section set (F5's
/// `PlatformCapabilities.settingsSections` plugs in directly;
/// callers without capabilities pass the full set).
pub fn settings_sections_for_backend(sections: &[&str]) -> Vec<&'static SettingsSectionDef> {
    SETTINGS_SECTIONS
        .iter()
        .filter(|section| sections.contains(&section.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
