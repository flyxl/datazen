use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShellAppearance {
    pub language: BuiltinLanguage,
    pub theme: crate::types::ThemePreferenceMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorPreferences {
    pub font_size: u32,
    pub font_family: EditorFontFamily,
    pub syntax_theme: SqlSyntaxTheme,
    pub quote_policy: NativeEditorCompletionQuotePolicy,
    pub include_table_prefix: bool,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_EDITOR_FONT_SIZE,
            font_family: EditorFontFamily::default(),
            syntax_theme: SqlSyntaxTheme::default(),
            quote_policy: NativeEditorCompletionQuotePolicy::default(),
            include_table_prefix: true,
        }
    }
}

impl EditorPreferences {
    pub fn from_settings<'a>(settings: impl IntoIterator<Item = &'a Setting>) -> Self {
        let (mut size, mut family, mut theme, mut policy, mut prefix) =
            (None, None, None, None, None);
        for setting in settings {
            match *setting {
                Setting::EditorFontSize { points }
                    if size.is_none() && setting.validate().is_ok() =>
                {
                    size = Some(points);
                }
                Setting::EditorFontFamily { family: value } if family.is_none() => {
                    family = Some(value);
                }
                Setting::SqlSyntaxTheme { theme: value } if theme.is_none() => {
                    theme = Some(value);
                }
                Setting::EditorCompletionQuotePolicy { policy: value } if policy.is_none() => {
                    policy = Some(value);
                }
                Setting::EditorCompletionIncludeTablePrefix { enabled } if prefix.is_none() => {
                    prefix = Some(enabled);
                }
                _ => {}
            }
        }
        let defaults = Self::default();
        Self {
            font_size: size.unwrap_or(defaults.font_size),
            font_family: family.unwrap_or(defaults.font_family),
            syntax_theme: theme.unwrap_or(defaults.syntax_theme),
            quote_policy: policy.unwrap_or(defaults.quote_policy),
            include_table_prefix: prefix.unwrap_or(defaults.include_table_prefix),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguagePreferencePhase {
    Reading,
    Ready,
    Saving,
    ReadFailed,
    WriteFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanguagePreferenceStatus {
    pub observed: Option<BuiltinLanguage>,
    pub phase: LanguagePreferencePhase,
}

pub use datazen_domain_contracts::editor_preferences::{EditorPreferenceChange, EditorPreferenceValues};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorPreferenceStatus {
    pub observed: Option<EditorPreferences>,
    pub login_current: bool,
    pub phase: LanguagePreferencePhase,
    pub font_size_known: bool,
    pub font_family_known: bool,
    pub syntax_theme_known: bool,
    pub quote_policy_known: bool,
}

pub trait PreferencesPort {
    fn read_async_editor_preferences(&self) -> Option<EditorPreferenceStatus> {
        None
    }

    fn refresh_async_editor_preferences(&mut self) {}

    fn begin_async_editor_preference(&mut self, _setting: Setting) -> bool {
        false
    }

    fn read_async_language_preference(&self) -> Option<LanguagePreferenceStatus> {
        None
    }

    fn refresh_async_language_preference(&mut self) {}

    fn begin_async_language_preference(&mut self, _locale: BuiltinLanguage) -> bool {
        false
    }

    fn read_ui_shell_appearance(&self) -> Option<ShellAppearance> {
        None
    }

    fn read_ui_editor_preferences(&self) -> Option<EditorPreferences> {
        None
    }

    fn read_ui_layout_size(&self, _key: &str) -> Option<Option<u32>> {
        None
    }

    fn read_native_table_data_preferences(
        &self,
    ) -> Option<Result<types::TableDataPreferences, String>> {
        None
    }

    desktop_fallback! {
        None;
        fn read_native_time_display_settings(&self) -> Option<native_table_time_display::SettingsView>;
        fn native_format_shortcut(&self) -> Option<String>;
        fn native_execute_shortcut(&self) -> Option<NativeExecuteShortcut>;
        fn native_new_query_shortcut(&self) -> Option<NativeNewQueryShortcut>;
        fn native_keymap_settings(&self) -> Option<NativeKeymapSettings>;
        fn native_fk_prediction(&self) -> Option<NativeFkPrediction>;
    }

    fn refresh_native_time_display_settings(
        &mut self,
    ) -> Option<native_table_time_display::SettingsView> {
        self.read_native_time_display_settings()
    }

    desktop_fallback! {
        Err(native_table_time_display::SettingsWriteError::Unsupported);
        fn begin_native_time_display_settings_review(
            &mut self,
        ) -> Result<
            native_table_time_display::SettingsReview,
            native_table_time_display::SettingsWriteError,
        >;
        fn write_native_time_display_settings(
            &mut self,
            _expected: native_table_time_display::SettingsRevision,
            _enabled: bool,
        ) -> Result<
            native_table_time_display::SettingsSave,
            native_table_time_display::SettingsWriteError,
        >;
    }

    fn retire_native_time_display_settings_review(
        &mut self,
        _expected: native_table_time_display::SettingsRevision,
    ) {
    }

    fn native_driver_settings_contributions(&self) -> Vec<NativeDriverSettingsContribution> {
        Vec::new()
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn read_native_editor_feature(
            &self,
            _feature: NativeEditorFeature,
        ) -> Result<NativeEditorFeaturePreference, String>;
        fn write_native_editor_feature(
            &mut self,
            _feature: NativeEditorFeature,
            _enabled: bool,
        ) -> Result<(), String>;
        fn read_native_driver_setting(
            &self,
            _driver_id: &str,
            _setting_key: &str,
        ) -> Result<Option<serde_json::Value>, String>;
        fn write_native_driver_setting(
            &mut self,
            _driver_id: &str,
            _setting_key: &str,
            _value: serde_json::Value,
        ) -> Result<(), String>;
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String>;
        fn write_ui_setting(&mut self, _setting: Setting) -> Result<(), String>;
        fn write_native_format_shortcut(&mut self, _binding: Option<&str>) -> Result<(), String>;
        fn write_native_execute_shortcut(
            &mut self,
            _binding: NativeExecuteShortcut,
        ) -> Result<(), String>;
        fn write_native_new_query_shortcut(
            &mut self,
            _binding: NativeNewQueryShortcut,
        ) -> Result<(), String>;
        fn write_native_keymap_preset(&mut self, _preset: KeymapPreset) -> Result<(), String>;
        fn write_native_keymap_override(
            &mut self,
            _action: KeymapAction,
            _binding: Option<&str>,
        ) -> Result<(), String>;
        fn reset_native_custom_shortcuts(&mut self) -> Result<(), String>;
        fn read_native_default_table_sort(&self) -> Result<DefaultTableSort, String>;
        fn write_native_default_table_sort(&mut self, _order: DefaultTableSort) -> Result<(), String>;
        fn read_native_select_limit(&self) -> Result<NativeSelectLimit, String>;
        fn write_native_select_limit(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_safe_mode(&self) -> Result<bool, String>;
        fn read_native_confirm_row_delete(&self) -> Result<bool, String>;
        fn write_native_confirm_row_delete(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_auto_commit(&self) -> Result<bool, String>;
        fn write_native_auto_commit(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_confirm_dangerous_execution(&self) -> Result<bool, String>;
        fn write_native_confirm_dangerous_execution(&mut self, _enabled: bool) -> Result<(), String>;
        fn write_native_safe_mode(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_auto_chart_on_query(&self) -> Result<bool, String>;
        fn write_native_auto_chart_on_query(&mut self, _enabled: bool) -> Result<(), String>;
        fn save_native_fk_prediction(
            &mut self,
            _expected: NativeFkPrediction,
            _enabled: bool,
        ) -> Result<(), String>;
        fn write_native_editor_soft_wrap(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_grid_density(&self) -> Result<types::GridDensity, String>;
        fn write_native_grid_density(&mut self, _density: types::GridDensity) -> Result<(), String>;
        fn write_native_new_profile_pool_default(
            &mut self,
            _expected: u32,
            _size: u32,
        ) -> Result<(), String>;
        fn read_native_grid_row_numbers(&self) -> Result<bool, String>;
        fn write_native_grid_row_numbers(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_grid_auto_hide_scrollbar(&self) -> Result<bool, String>;
        fn write_native_grid_auto_hide_scrollbar(&mut self, _enabled: bool) -> Result<(), String>;
        fn read_native_row_count_mode(&self) -> Result<types::RowCountMode, String>;
        fn write_native_row_count_mode(&mut self, _mode: types::RowCountMode) -> Result<(), String>;
        fn read_native_row_count_estimate_threshold(&self) -> Result<u64, String>;
        fn write_native_row_count_estimate_threshold(&mut self, _rows: u64) -> Result<(), String>;
        fn read_native_value_presentation_settings(&self) -> Result<serde_json::Value, String>;
        fn update_native_value_presentation_settings(
            &mut self,
            _update: NativeValuePresentationUpdate,
        ) -> Result<serde_json::Value, String>;
        fn read_workflow_step_result_order(&self) -> Result<types::WorkflowStepResultOrder, String>;
        fn write_workflow_step_result_order(
            &mut self,
            _order: types::WorkflowStepResultOrder,
        ) -> Result<(), String>;
        fn read_native_ai_strict_egress(&self) -> Result<bool, String>;
        fn write_native_ai_strict_egress(&mut self, _enabled: bool) -> Result<(), String>;
    }

    fn native_keymap_binding(&self, action: KeymapAction) -> Option<String> {
        self.native_keymap_settings()
            .map(|settings| settings.binding(action))
    }

    fn can_reset_native_custom_shortcuts(&self) -> bool {
        false
    }

    fn read_native_editor_soft_wrap(&self) -> Result<Option<bool>, String> {
        Ok(None)
    }

    desktop_fallback! {
        Err("Grid appearance is not implemented by this desktop adapter".into());
        fn read_native_grid_alternating_rows(&self) -> Result<bool, String>;
        fn write_native_grid_alternating_rows(&mut self, _enabled: bool) -> Result<(), String>;
    }

    fn read_native_new_profile_pool_default(&self) -> Result<Option<u32>, String> {
        Ok(None)
    }
}
