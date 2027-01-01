use super::*;

/// The scalar preferences used while rendering the application shell. Theme
/// packs, editor settings and persisted layout entries stay on their own paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShellAppearance {
    pub language: BuiltinLanguage,
    pub theme: crate::types::ThemePreferenceMode,
}

/// Effective preferences shared by the SQL editor and the Editor settings page.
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
    /// First valid setting of each kind wins, just as the original scalar
    /// readers did. The same defaults serve legacy and authoritative adapters.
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

/// State of an adapter-owned asynchronous language preference. Only the
/// previously confirmed built-in value is exposed while loading/saving.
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

pub trait PreferencesPort {
    /// None keeps the existing synchronous or explicit demo settings path.
    /// A supported asynchronous owner never falls back to memory writes.
    fn read_async_language_preference(&self) -> Option<LanguagePreferenceStatus> {
        None
    }

    fn refresh_async_language_preference(&mut self) {}

    /// Admission only. An asynchronous preference is committed only after
    /// the verified owner receipt, never on successful queueing.
    fn begin_async_language_preference(&mut self, _locale: BuiltinLanguage) -> bool {
        false
    }

    /// Project the current authoritative settings without I/O, allocating a
    /// complete setting list or caching a second copy. Adapters unable to
    /// answer preserve the legacy `read_ui_settings` path by returning `None`.
    fn read_ui_shell_appearance(&self) -> Option<ShellAppearance> {
        None
    }

    /// Read the five effective editor preferences from the existing authority.
    /// None retains the original legacy settings read and fallback.
    fn read_ui_editor_preferences(&self) -> Option<EditorPreferences> {
        None
    }

    /// Read a single persisted layout key without materializing any other
    /// setting. Outer None preserves the legacy path; Some(None) is an
    /// authoritative absent key and must not revive a local fallback.
    fn read_ui_layout_size(&self, _key: &str) -> Option<Option<u32>> {
        None
    }

    /// Read all seven table-data preferences from one authoritative snapshot.
    /// `None` keeps the existing individual port capabilities; an error must
    /// not be interpreted as a successful settings read.
    fn read_native_table_data_preferences(
        &self,
    ) -> Option<Result<types::TableDataPreferences, String>> {
        None
    }

    desktop_fallback! {
        None;
        /// Advertise only when the qualified read and paint path is implemented.
        /// Cached protected-settings state; no I/O, persistence or review token.
        fn read_native_time_display_settings(&self) -> Option<native_table_time_display::SettingsView>;
        /// Current Format SQL shortcut, independent of an open connection. Empty
        /// means there is no usable binding; None means no local formatter.
        fn native_format_shortcut(&self) -> Option<String>;
        /// The actual focused-editor Execute Statement binding. None means this
        /// adapter does not expose the setting, not that it pinned a default.
        fn native_execute_shortcut(&self) -> Option<NativeExecuteShortcut>;
        fn native_new_query_shortcut(&self) -> Option<NativeNewQueryShortcut>;
        /// Complete persisted keymap used by the Native Editor settings page.
        /// `None` means this adapter does not expose editable Native keymaps.
        fn native_keymap_settings(&self) -> Option<NativeKeymapSettings>;
        /// Native settings-owner revision for the ER foreign-key prediction preference.
        fn native_fk_prediction(&self) -> Option<NativeFkPrediction>;
    }

    /// Read-only verification on entering Data Browsing. Must not issue a
    /// review, materialize a missing setting, or write defaults.
    fn refresh_native_time_display_settings(
        &mut self,
    ) -> Option<native_table_time_display::SettingsView> {
        self.read_native_time_display_settings()
    }

    desktop_fallback! {
        Err(native_table_time_display::SettingsWriteError::Unsupported);
        /// Reverify and reserve one exact review only on an explicit UI action.
        fn begin_native_time_display_settings_review(
            &mut self,
        ) -> Result<
            native_table_time_display::SettingsReview,
            native_table_time_display::SettingsWriteError,
        >;
        /// Consume the protected one-use revision and update only the canonical
        /// renderer leaf. Cache new committed state only upon verified outcomes.
        fn write_native_time_display_settings(
            &mut self,
            _expected: native_table_time_display::SettingsRevision,
            _enabled: bool,
        ) -> Result<
            native_table_time_display::SettingsSave,
            native_table_time_display::SettingsWriteError,
        >;
    }

    /// Releases the identified review. It must never write a preference.
    fn retire_native_time_display_settings_review(
        &mut self,
        _expected: native_table_time_display::SettingsRevision,
    ) {
    }

    /// Read-only build capabilities; adapters without a catalog return none.
    fn native_driver_settings_contributions(&self) -> Vec<NativeDriverSettingsContribution> {
        Vec::new()
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        /// Read a declared Native driver preference. The adapter must reject
        /// fields that are not present in its admitted contribution schema.
        fn read_native_driver_setting(
            &self,
            _driver_id: &str,
            _setting_key: &str,
        ) -> Result<Option<serde_json::Value>, String>;
        /// Validate and persist one declared Native driver preference.
        fn write_native_driver_setting(
            &mut self,
            _driver_id: &str,
            _setting_key: &str,
            _value: serde_json::Value,
        ) -> Result<(), String>;
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String>;
        /// Validate and persist one UI setting through the host's settings use
        /// case (N8). The default answers the fixed error; the UI falls back to
        /// the memory port.
        fn write_ui_setting(&mut self, _setting: Setting) -> Result<(), String>;
        /// Change only the Format SQL override. None inherits the current preset.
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
        /// Set or remove one known custom action. This preserves other action
        /// overrides and unknown keys from newer settings documents.
        fn write_native_keymap_override(
            &mut self,
            _action: KeymapAction,
            _binding: Option<&str>,
        ) -> Result<(), String>;
        /// Atomically reset only the reviewed live shortcut overrides.
        fn reset_native_custom_shortcuts(&mut self) -> Result<(), String>;
        /// Persisted default for interactive native table reads. Unlike the
        /// demo Settings API, unsupported adapters must not fabricate a value.
        fn read_native_default_table_sort(&self) -> Result<DefaultTableSort, String>;
        /// Persist only the global default, never a table's manual sort.
        fn write_native_default_table_sort(&mut self, _order: DefaultTableSort) -> Result<(), String>;
        /// The effective custom single-SELECT publication limit, if configured.
        fn read_native_select_limit(&self) -> Result<NativeSelectLimit, String>;
        fn write_native_select_limit(&mut self, _enabled: bool) -> Result<(), String>;
        /// Automatically show a suitable native query result in Chart view.
        fn read_native_safe_mode(&self) -> Result<bool, String>;
        fn read_native_confirm_row_delete(&self) -> Result<bool, String>;
        fn write_native_confirm_row_delete(&mut self, _enabled: bool) -> Result<(), String>;
        /// Whether the query workspace should start each statement in autocommit
        /// mode. This mirrors the persisted Behavior preference when the host owns
        /// that setting.
        fn read_native_auto_commit(&self) -> Result<bool, String>;
        fn write_native_auto_commit(&mut self, _enabled: bool) -> Result<(), String>;
        /// Whether high-risk SQL requires a review confirmation. Missing or
        /// unsupported values must keep the safe default enabled.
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
        /// Save an explicit worksheet preference; no default adapter writes it.
        fn write_native_editor_soft_wrap(&mut self, _enabled: bool) -> Result<(), String>;
        /// The display density of the actual Table and Query Result grids.
        fn read_native_grid_density(&self) -> Result<types::GridDensity, String>;
        fn write_native_grid_density(&mut self, _density: types::GridDensity) -> Result<(), String>;
        /// Save an explicit default if the value observed on editor open is current.
        fn write_native_new_profile_pool_default(
            &mut self,
            _expected: u32,
            _size: u32,
        ) -> Result<(), String>;
        /// The row-number gutter in the actual Table and Query Result grids.
        fn read_native_grid_row_numbers(&self) -> Result<bool, String>;
        fn write_native_grid_row_numbers(&mut self, _enabled: bool) -> Result<(), String>;
        /// Hide the Table and Query Result scrollbar thumbs while idle.
        fn read_native_grid_auto_hide_scrollbar(&self) -> Result<bool, String>;
        fn write_native_grid_auto_hide_scrollbar(&mut self, _enabled: bool) -> Result<(), String>;
        /// The effective global row count preference for interactive table reads.
        fn read_native_row_count_mode(&self) -> Result<types::RowCountMode, String>;
        /// Save only the row count mode, preserving other app settings.
        fn write_native_row_count_mode(&mut self, _mode: types::RowCountMode) -> Result<(), String>;
        /// The threshold used by automatic table row counting. Unsupported or
        /// malformed stored values fall back to the product default on read.
        fn read_native_row_count_estimate_threshold(&self) -> Result<u64, String>;
        fn write_native_row_count_estimate_threshold(&mut self, _rows: u64) -> Result<(), String>;
        /// Read the persisted React-compatible value-presentation object without
        /// normalizing unknown fields or versions.
        fn read_native_value_presentation_settings(&self) -> Result<serde_json::Value, String>;
        /// Apply only the supplied paths to a fresh persisted value-presentation
        /// object and return the verified result. `None` paths remain untouched.
        fn update_native_value_presentation_settings(
            &mut self,
            _update: NativeValuePresentationUpdate,
        ) -> Result<serde_json::Value, String>;
        /// The effective workflow report tab order. A supported persistence
        /// port returns Desc for an unset or unrecognized legacy preference.
        fn read_workflow_step_result_order(&self) -> Result<types::WorkflowStepResultOrder, String>;
        /// Persist only the report presentation preference, not workflow steps.
        fn write_workflow_step_result_order(
            &mut self,
            _order: types::WorkflowStepResultOrder,
        ) -> Result<(), String>;
        /// Read the global strict AI egress safeguard. Missing legacy values use the safe default.
        fn read_native_ai_strict_egress(&self) -> Result<bool, String>;
        /// Persist the global strict AI egress safeguard.
        fn write_native_ai_strict_egress(&mut self, _enabled: bool) -> Result<(), String>;
    }

    /// Resolve one of the six editor actions through the persisted preset and
    /// custom overrides. Adapters without the complete keymap retain the
    /// older action-specific ports above.
    fn native_keymap_binding(&self, action: KeymapAction) -> Option<String> {
        self.native_keymap_settings()
            .map(|settings| settings.binding(action))
    }

    /// Only show Reset for a nonempty, fully supported native default keymap.
    fn can_reset_native_custom_shortcuts(&self) -> bool {
        false
    }

    /// The actual Table and Query Result zebra paint preference.
    /// Persisted worksheet policy. None means this adapter provides no
    /// storage capability; the UI must also verify its real renderer.
    fn read_native_editor_soft_wrap(&self) -> Result<Option<bool>, String> {
        Ok(None)
    }

    desktop_fallback! {
        Err("Grid appearance is not implemented by this desktop adapter".into());
        fn read_native_grid_alternating_rows(&self) -> Result<bool, String>;
        fn write_native_grid_alternating_rows(&mut self, _enabled: bool) -> Result<(), String>;
    }

    /// Initial limit only for future Native PostgreSQL/MySQL profile creation.
    fn read_native_new_profile_pool_default(&self) -> Result<Option<u32>, String> {
        Ok(None)
    }
}
