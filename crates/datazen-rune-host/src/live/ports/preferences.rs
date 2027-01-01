use super::*;
use datazen_ui_api::{
    ports::{EditorPreferences, ShellAppearance},
    types::ThemePreferenceMode,
    BuiltinLanguage, Setting,
};

fn shell_appearance_fields(
    ui: &serde_json::Map<String, serde_json::Value>,
) -> (Option<&str>, Option<bool>, Option<BuiltinLanguage>) {
    (
        ui.get("themeMode").and_then(serde_json::Value::as_str),
        ui.get("themeDark").and_then(serde_json::Value::as_bool),
        ui.get("language")
            .and_then(serde_json::Value::as_str)
            .and_then(BuiltinLanguage::from_code),
    )
}

/// The same typed entries feed the legacy complete list and the narrow
/// read. Accepted entries carry no owned strings or heap allocations.
fn editor_setting_entries(document: &serde_json::Value) -> [Option<Setting>; 5] {
    [
        document
            .get("editorFontSize")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .map(|points| Setting::EditorFontSize { points })
            .filter(|setting| setting.validate().is_ok()),
        document
            .get("editorFontFamily")
            .and_then(serde_json::Value::as_str)
            .and_then(datazen_ui_api::EditorFontFamily::from_css_family)
            .map(|family| Setting::EditorFontFamily { family }),
        document
            .get("editorCompletionQuotePolicy")
            .and_then(serde_json::Value::as_str)
            .and_then(datazen_ui_api::NativeEditorCompletionQuotePolicy::from_wire)
            .map(|policy| Setting::EditorCompletionQuotePolicy { policy }),
        document
            .get("editorCompletionIncludeTablePrefix")
            .and_then(serde_json::Value::as_bool)
            .map(|enabled| Setting::EditorCompletionIncludeTablePrefix { enabled }),
        document
            .get("sqlSyntaxTheme")
            .and_then(serde_json::Value::as_str)
            .and_then(datazen_ui_api::SqlSyntaxTheme::from_id)
            .map(|theme| Setting::SqlSyntaxTheme { theme }),
    ]
}

/// The original full list is authoritative without an explicit ui object
/// if at least one root application preference was present.
fn has_root_preferences(document: &serde_json::Value, editor: &[Option<Setting>; 5]) -> bool {
    document
        .get("contextDir")
        .and_then(serde_json::Value::as_str)
        .is_some()
        || editor.iter().any(Option::is_some)
}

impl datazen_ui_api::ports::PreferencesPort for LiveAdapter {
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn read_native_time_display_settings(&self) -> Option<time_display_dto::SettingsView> {
        let authority = self.time_display.authority()?;
        Some(match authority.cached_settings() {
            Ok(enabled) => time_display_dto::SettingsView::Writable { enabled },
            Err(_) => time_display_dto::SettingsView::Refused,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn refresh_native_time_display_settings(&mut self) -> Option<time_display_dto::SettingsView> {
        self.time_display.observe();
        self.read_native_time_display_settings()
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn begin_native_time_display_settings_review(
        &mut self,
    ) -> Result<time_display_dto::SettingsReview, time_display_dto::SettingsWriteError> {
        let authority = self
            .time_display
            .authority()
            .ok_or(time_display_dto::SettingsWriteError::Unsupported)?;
        let review = authority
            .begin_review()
            .map_err(retained_time_display::settings_error)?;
        Ok(time_display_dto::SettingsReview {
            revision: time_display_dto::SettingsRevision::new(review.revision),
            enabled: review.enabled,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn write_native_time_display_settings(
        &mut self,
        expected: time_display_dto::SettingsRevision,
        enabled: bool,
    ) -> Result<time_display_dto::SettingsSave, time_display_dto::SettingsWriteError> {
        use crate::settings::time_display::authority::SaveOutcome;
        let authority = self
            .time_display
            .authority()
            .ok_or(time_display_dto::SettingsWriteError::Unsupported)?;
        match authority
            .save(expected.get(), enabled)
            .map_err(retained_time_display::settings_error)?
        {
            SaveOutcome::Saved { enabled } => Ok(time_display_dto::SettingsSave::Saved { enabled }),
            SaveOutcome::Unchanged { enabled } => {
                Ok(time_display_dto::SettingsSave::Unchanged { enabled })
            }
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn retire_native_time_display_settings_review(
        &mut self,
        expected: time_display_dto::SettingsRevision,
    ) {
        if let Some(authority) = self.time_display.authority() {
            authority.retire_review(expected.get());
        }
    }

    fn native_driver_settings_contributions(
        &self,
    ) -> Vec<datazen_ui_api::NativeDriverSettingsContribution> {
        self.drivers.settings.clone()
    }

    fn read_native_driver_setting(
        &self,
        driver_id: &str,
        setting_key: &str,
    ) -> Result<Option<serde_json::Value>, String> {
        native_driver_settings::read(
            &self.drivers.settings,
            &self.settings_document,
            driver_id,
            setting_key,
        )
    }

    fn write_native_driver_setting(
        &mut self,
        driver_id: &str,
        setting_key: &str,
        value: serde_json::Value,
    ) -> Result<(), String> {
        native_driver_settings::write(
            &self.drivers.settings,
            &self.data_dir,
            &self.settings_document,
            driver_id,
            setting_key,
            value,
        )
    }

    fn read_ui_shell_appearance(&self) -> Option<ShellAppearance> {
        let document = self.settings_document.lock().ok()?;
        // A missing or malformed `ui` object keeps the existing legacy read
        // and language fallback. A present (even empty) object is authoritative.
        let (mode, dark, language) = shell_appearance_fields(document.get("ui")?.as_object()?);
        Some(ShellAppearance {
            language: language.unwrap_or_default(),
            theme: mode
                .and_then(ThemePreferenceMode::from_wire)
                .unwrap_or(match dark {
                    Some(true) => ThemePreferenceMode::Dark,
                    Some(false) => ThemePreferenceMode::Light,
                    None => ThemePreferenceMode::System,
                }),
        })
    }

    fn read_ui_editor_preferences(&self) -> Option<EditorPreferences> {
        let document = self.settings_document.lock().ok()?;
        let entries = editor_setting_entries(&document);
        // Match the complete list's distinction between an authoritative
        // empty UI object and no UI settings yet (legacy fallback).
        if document
            .get("ui")
            .and_then(serde_json::Value::as_object)
            .is_none()
            && !has_root_preferences(&document, &entries)
        {
            return None;
        }
        Some(EditorPreferences::from_settings(entries.iter().flatten()))
    }

    fn read_ui_layout_size(&self, key: &str) -> Option<Option<u32>> {
        let document = self.settings_document.lock().ok()?;
        if let Some(ui) = document.get("ui").and_then(serde_json::Value::as_object) {
            // Keep the exact legacy read semantics: an integer is narrowed
            // to points, including old out-of-range values, and callers own
            // their normal layout defaults/clamps.
            return Some(
                ui.get("layout")
                    .and_then(serde_json::Value::as_object)
                    .and_then(|layout| layout.get(key))
                    .and_then(serde_json::Value::as_u64)
                    .map(|points| points as u32),
            );
        }
        has_root_preferences(&document, &editor_setting_entries(&document)).then_some(None)
    }

    fn read_ui_settings(&self) -> Result<Vec<datazen_ui_api::Setting>, String> {
        // The cached document answers. Absent keys are simply absent settings.
        let document = self
            .settings_document
            .lock()
            .map_err(|_| "The settings cache is unavailable.")?;
        let mut settings = Vec::new();
        if let Some(path) = document
            .get("contextDir")
            .and_then(serde_json::Value::as_str)
        {
            settings.push(datazen_ui_api::Setting::ContextDir {
                path: path.to_owned(),
            });
        }
        settings.extend(editor_setting_entries(&document).into_iter().flatten());
        let Some(ui) = document.get("ui").and_then(|ui| ui.as_object()) else {
            return if settings.is_empty() {
                Err("no ui settings yet".into())
            } else {
                Ok(settings)
            };
        };
        let (mode, dark, language) = shell_appearance_fields(ui);
        if let Some(mode) = mode {
            settings.push(datazen_ui_api::Setting::ThemeMode {
                mode: mode.to_owned(),
            });
        }
        if let Some(dark) = dark {
            settings.push(datazen_ui_api::Setting::Theme { dark });
        }
        if let Some(pack_id) = ui.get("themePackId") {
            settings.push(datazen_ui_api::Setting::ThemePack {
                pack_id: pack_id.as_str().map(str::to_owned),
            });
        }
        if let Some(locale) = language {
            settings.push(datazen_ui_api::Setting::BuiltinLanguage { locale });
        }
        if let Some(rows) = ui.get("tablePageSize").and_then(|value| value.as_u64()) {
            settings.push(datazen_ui_api::Setting::TablePageSize { rows: rows as u32 });
        }
        if let Some(rows) = ui.get("queryMaxRows").and_then(|value| value.as_u64()) {
            settings.push(datazen_ui_api::Setting::QueryMaxRows { rows: rows as u32 });
        }
        // Layout sizes (L1) live in their own sub-object; each entry is one
        // region's persisted size in points.
        if let Some(layout) = ui.get("layout").and_then(|layout| layout.as_object()) {
            for (key, value) in layout {
                if let Some(points) = value.as_u64() {
                    settings.push(datazen_ui_api::Setting::Layout {
                        key: key.clone(),
                        value: points as u32,
                    });
                }
            }
        }
        if settings.is_empty() {
            // An empty answer would replace the memory port's list with
            // "nothing set"; the honest fresh install reports nothing and
            // lets the UI fall back only on error. An empty ui object is a
            // real answer: nothing configured.
            return Ok(Vec::new());
        }
        Ok(settings)
    }

    fn write_ui_setting(&mut self, setting: datazen_ui_api::Setting) -> Result<(), String> {
        // The same validation both ports run: the rules are the product's,
        // not the store's (L1 shares them through the port).
        setting.validate()?;
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| "The settings cache is unavailable.")?;
        let stored = repository
            .update_strict(|object| {
                if let datazen_ui_api::Setting::BuiltinLanguage { locale } = &setting {
                    // One explicit choice replaces the active locale, not just
                    // its fallback.
                    let ui = object
                        .entry("ui")
                        .or_insert_with(|| serde_json::json!({}))
                        .as_object_mut()
                        .ok_or("The UI settings are invalid.")?;
                    ui.insert("language".into(), serde_json::json!(locale.code()));
                    ui.remove("nativeCustomLanguage");
                    return Ok(());
                }
                match ui_write(&setting) {
                    UiWrite::AppPreference(key, value) => {
                        object.insert(key.into(), value);
                    }
                    UiWrite::Scalar(key, value) => {
                        let ui = object
                            .entry("ui")
                            .or_insert_with(|| serde_json::json!({}))
                            .as_object_mut()
                            .ok_or("The UI settings are invalid.")?;
                        ui.insert(key.into(), value);
                    }
                    UiWrite::Layout(key, points) => {
                        let layout = object
                            .entry("ui")
                            .or_insert_with(|| serde_json::json!({}))
                            .as_object_mut()
                            .ok_or("The UI settings are invalid.")?
                            .entry("layout")
                            .or_insert_with(|| serde_json::json!({}))
                            .as_object_mut()
                            .ok_or("The UI layout settings are invalid.")?;
                        layout.insert(key, serde_json::json!(points));
                    }
                }
                Ok(())
            })
            .map_err(|_| "The preference could not be saved.")?;
        *cache = stored;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if matches!(setting, datazen_ui_api::Setting::BuiltinLanguage { .. }) {
            self.active_custom_language = None;
        }
        Ok(())
    }

    #[cfg(feature = "native-sql-formatter")]
    fn native_format_shortcut(&self) -> Option<String> {
        self.native_sql_formatter.as_ref()?;
        let settings = self.settings_document.lock().ok()?;
        Some(live_sql_format::effective_shortcut(&settings).unwrap_or_default())
    }

    #[cfg(feature = "native-sql-formatter")]
    fn write_native_format_shortcut(&mut self, binding: Option<&str>) -> Result<(), String> {
        if self.native_sql_formatter.is_none() {
            return Err("Local SQL formatter unavailable".into());
        }
        if binding.is_some_and(|s| s.is_empty() || s.len() > 64 || s.chars().any(char::is_control))
        {
            return Err("Invalid Format SQL shortcut".into());
        }
        self.save_scoped_shortcut("formatSql", binding)
    }

    fn native_new_query_shortcut(&self) -> Option<datazen_ui_api::NativeNewQueryShortcut> {
        let binding = self
            .native_keymap_settings()?
            .binding(KeymapAction::NewQuery);
        Some(datazen_ui_api::NativeNewQueryShortcut::from_wire(&binding).unwrap_or_default())
    }

    fn write_native_new_query_shortcut(
        &mut self,
        binding: datazen_ui_api::NativeNewQueryShortcut,
    ) -> Result<(), String> {
        self.save_scoped_shortcut("newQuery", Some(binding.wire()))
    }

    fn native_keymap_settings(&self) -> Option<NativeKeymapSettings> {
        let settings = self.settings_document.lock().ok()?;
        let object = settings.as_object()?;
        let preset = object
            .get("keymapPreset")
            .and_then(serde_json::Value::as_str)
            .and_then(KeymapPreset::parse)
            .unwrap_or_default();
        let custom = object
            .get("customKeymap")
            .and_then(serde_json::Value::as_object)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|(action, value)| {
                        value
                            .as_str()
                            .map(|binding| (action.clone(), binding.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(NativeKeymapSettings { preset, custom })
    }

    fn write_native_keymap_preset(&mut self, preset: KeymapPreset) -> Result<(), String> {
        self.save_preference(
            "keymapPreset",
            serde_json::Value::String(preset.as_str().to_owned()),
            "Could not save the editor keymap preset.",
        )
    }

    fn write_native_keymap_override(
        &mut self,
        action: KeymapAction,
        binding: Option<&str>,
    ) -> Result<(), String> {
        const FAILURE: &str = "Could not save the editor shortcut.";
        if binding.is_some_and(|value| {
            value.trim().is_empty() || value.len() > 64 || value.chars().any(char::is_control)
        }) {
            return Err("Invalid editor shortcut".to_owned());
        }
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| FAILURE.to_owned())?;
        let stored = repository
            .update_strict(|object| {
                let custom = object
                    .entry("customKeymap")
                    .or_insert_with(|| serde_json::json!({}))
                    .as_object_mut()
                    .ok_or(FAILURE)?;
                if let Some(value) = binding {
                    custom.insert(action.as_str().to_owned(), serde_json::json!(value));
                } else {
                    custom.remove(action.as_str());
                }
                Ok(())
            })
            .map_err(|_| FAILURE.to_owned())?;
        *cache = stored;
        Ok(())
    }

    fn native_execute_shortcut(&self) -> Option<datazen_ui_api::NativeExecuteShortcut> {
        let binding = self
            .native_keymap_settings()?
            .binding(KeymapAction::Execute);
        Some(datazen_ui_api::NativeExecuteShortcut::from_wire(&binding).unwrap_or_default())
    }

    fn write_native_execute_shortcut(
        &mut self,
        binding: datazen_ui_api::NativeExecuteShortcut,
    ) -> Result<(), String> {
        self.save_scoped_shortcut("execute", Some(binding.wire()))
    }

    fn can_reset_native_custom_shortcuts(&self) -> bool {
        self.can_reset_owned_shortcuts()
    }

    fn reset_native_custom_shortcuts(&mut self) -> Result<(), String> {
        self.reset_owned_shortcuts()
    }

    fn read_native_table_data_preferences(
        &self,
    ) -> Option<Result<datazen_ui_api::types::TableDataPreferences, String>> {
        Some(
            self.settings_document
                .lock()
                .map(|cache| crate::live::preferences::table_data_snapshot(&cache))
                .map_err(|_| "Could not read the row count mode.".to_owned()),
        )
    }

    fn read_native_default_table_sort(&self) -> Result<datazen_ui_api::DefaultTableSort, String> {
        let settings = self
            .settings_document
            .lock()
            .map_err(|_| "Could not read the default table sort.".to_owned())?;
        Ok(effective_native_default_table_sort(&settings))
    }

    fn write_native_default_table_sort(
        &mut self,
        order: datazen_ui_api::DefaultTableSort,
    ) -> Result<(), String> {
        self.save_preference(
            "defaultTableSort",
            serde_json::json!(order.as_str()),
            "Could not save the default table sort.",
        )
    }

    fn read_native_select_limit(&self) -> Result<datazen_ui_api::NativeSelectLimit, String> {
        let cache = self
            .settings_document
            .lock()
            .map_err(|_| "Could not read the SELECT result limit.".to_owned())?;
        Ok(effective_native_select_limit(&cache))
    }

    fn write_native_select_limit(&mut self, enabled: bool) -> Result<(), String> {
        self.save_preference(
            "limitSelectResults",
            serde_json::Value::Bool(enabled),
            "Could not save the SELECT result limit.",
        )
    }

    fn read_native_safe_mode(&self) -> Result<bool, String> {
        self.settings_document
            .lock()
            .map(|settings| native_safe_mode(&settings))
            .map_err(|_| "Could not read the Safe Mode setting.".into())
    }

    fn write_native_safe_mode(&mut self, enabled: bool) -> Result<(), String> {
        self.save_preference(
            "safeMode",
            serde_json::Value::Bool(enabled),
            "Could not save the Safe Mode setting.",
        )
    }

    crate::live::preferences::scalar_preferences! {
        read_native_confirm_row_delete, write_native_confirm_row_delete: bool, as_bool,
            "confirmOnDelete", true, "the row delete confirmation setting";
        read_native_auto_commit, write_native_auto_commit: bool, as_bool,
            "autoCommit", true, "the autocommit setting";
        read_native_confirm_dangerous_execution, write_native_confirm_dangerous_execution: bool, as_bool,
            "confirmDangerousExecution", true, "the dangerous SQL confirmation setting";
        read_native_ai_strict_egress, write_native_ai_strict_egress: bool, as_bool,
            "aiStrictEgress", true, "the strict AI egress setting";
        read_native_auto_chart_on_query, write_native_auto_chart_on_query: bool, as_bool,
            "autoChartOnQuery", false, "the automatic chart setting";
        read_native_grid_alternating_rows, write_native_grid_alternating_rows: bool, as_bool,
            crate::live::preferences::GRID_ALTERNATING_ROWS, datazen_ui_api::types::DEFAULT_GRID_ALTERNATING_ROWS, "alternating row backgrounds";
        read_native_grid_row_numbers, write_native_grid_row_numbers: bool, as_bool,
            crate::live::preferences::GRID_ROW_NUMBERS, datazen_ui_api::types::DEFAULT_GRID_ROW_NUMBERS, "the grid row numbers setting";
        read_native_grid_auto_hide_scrollbar, write_native_grid_auto_hide_scrollbar: bool, as_bool,
            crate::live::preferences::GRID_AUTO_HIDE_SCROLLBAR, datazen_ui_api::types::DEFAULT_GRID_AUTO_HIDE_SCROLLBAR, "the grid scrollbar setting";
        read_native_row_count_estimate_threshold, write_native_row_count_estimate_threshold: u64, as_u64,
            crate::live::preferences::ROW_COUNT_ESTIMATE_THRESHOLD, datazen_ui_api::types::DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD, "the row count estimate threshold";
    }

    fn native_fk_prediction(&self) -> Option<datazen_ui_api::NativeFkPrediction> {
        self.current_fk_prediction()
    }

    fn save_native_fk_prediction(
        &mut self,
        expected: datazen_ui_api::NativeFkPrediction,
        enabled: bool,
    ) -> Result<(), String> {
        self.commit_fk_prediction(expected, enabled)
    }

    fn read_native_editor_soft_wrap(&self) -> Result<Option<bool>, String> {
        let cache = self
            .settings_document
            .lock()
            .map_err(|_| "Could not read the editor soft-wrap preference.")?;
        Ok(Some(
            cache
                .get("editorSoftWrap")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        ))
    }

    fn write_native_editor_soft_wrap(&mut self, enabled: bool) -> Result<(), String> {
        self.save_preference(
            "editorSoftWrap",
            enabled.into(),
            "Could not save the editor soft-wrap preference.",
        )
    }

    fn read_native_grid_density(&self) -> Result<datazen_ui_api::types::GridDensity, String> {
        let cache = self
            .settings_document
            .lock()
            .map_err(|_| "Could not read the grid density setting.".to_owned())?;
        Ok(crate::live::preferences::effective_grid_density(&cache))
    }

    fn write_native_grid_density(
        &mut self,
        density: datazen_ui_api::types::GridDensity,
    ) -> Result<(), String> {
        self.save_preference(
            crate::live::preferences::GRID_DENSITY,
            serde_json::json!(density.as_str()),
            "Could not save the grid density setting.",
        )
    }

    fn read_native_new_profile_pool_default(&self) -> Result<Option<u32>, String> {
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let document = repository
            .strict_document()
            .map_err(|_| "Could not read the connection pool default.".to_owned())?;
        Ok(Some(stored_pool_default(&document)?.unwrap_or(10)))
    }

    fn write_native_new_profile_pool_default(
        &mut self,
        expected: u32,
        size: u32,
    ) -> Result<(), String> {
        const FAILURE: &str = "Could not save the connection pool default.";
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| FAILURE.to_owned())?;
        let mut reason = FAILURE;
        let stored = repository
            .update_strict(|document| {
                update_pool_default(document, expected, size).map_err(|error| {
                    reason = error;
                    error
                })
            })
            .map_err(|_| reason.to_owned())?;
        *cache = stored;
        Ok(())
    }

    fn read_native_row_count_mode(&self) -> Result<datazen_ui_api::types::RowCountMode, String> {
        let settings = self
            .settings_document
            .lock()
            .map_err(|_| "Could not read the row count mode.".to_owned())?;
        Ok(effective_native_row_count_mode(&settings))
    }

    fn write_native_row_count_mode(
        &mut self,
        mode: datazen_ui_api::types::RowCountMode,
    ) -> Result<(), String> {
        self.save_preference(
            "rowCountMode",
            serde_json::json!(mode.as_str()),
            "Could not save the row count mode.",
        )
    }

    fn read_native_value_presentation_settings(&self) -> Result<serde_json::Value, String> {
        let settings = self
            .settings_document
            .lock()
            .map_err(|_| "Could not read value-presentation settings.".to_owned())?;
        match settings.get("valuePresentation") {
            Some(value) if value.is_object() => Ok(value.clone()),
            Some(_) => Err("Value-presentation settings are invalid.".to_owned()),
            None => Ok(serde_json::json!({ "version": 1, "renderers": {} })),
        }
    }

    fn update_native_value_presentation_settings(
        &mut self,
        update: datazen_ui_api::NativeValuePresentationUpdate,
    ) -> Result<serde_json::Value, String> {
        const FAILURE: &str = "Could not save value-presentation settings.";
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| FAILURE.to_owned())?;
        if update.timestamp_renderer.is_none()
            && update.rules.is_none()
            && update.column_override.is_none()
        {
            return match cache.get("valuePresentation") {
                Some(value) if value.is_object() => Ok(value.clone()),
                Some(_) => Err("Value-presentation settings are invalid.".to_owned()),
                None => Ok(serde_json::json!({ "version": 1, "renderers": {} })),
            };
        }
        use datazen::settings::value_presentation::{
            self, ColumnOverrideEdit, TimestampRendererEdit, ValuePresentationEdit,
        };
        let edit = ValuePresentationEdit {
            timestamp_renderer: update.timestamp_renderer.as_ref().map(|renderer| {
                TimestampRendererEdit {
                    enabled: renderer.enabled,
                    options: &renderer.options,
                }
            }),
            rules: update.rules.as_deref(),
            column_override: update
                .column_override
                .as_ref()
                .map(|column| ColumnOverrideEdit {
                    connection_id: &column.connection_id,
                    database: column.database.as_deref(),
                    namespace: column.namespace.as_deref(),
                    table: &column.table,
                    column: &column.column,
                    override_value: column.override_value.as_ref(),
                }),
        };
        let saved = repository
            .update_strict_if_changed(|document| value_presentation::apply_update(document, &edit))
            .map_err(|_| FAILURE.to_owned())?;
        let stored = saved
            .get("valuePresentation")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or_else(|| FAILURE.to_owned())?;
        *cache = saved;
        Ok(stored)
    }

    fn read_workflow_step_result_order(
        &self,
    ) -> Result<datazen_ui_api::types::WorkflowStepResultOrder, String> {
        let document = self.settings_document.lock().expect("the settings lock");
        Ok(document
            .get("workflowStepResultOrder")
            .and_then(|value| value.as_str())
            .and_then(datazen_ui_api::types::WorkflowStepResultOrder::from_wire)
            .unwrap_or_default())
    }

    fn write_workflow_step_result_order(
        &mut self,
        order: datazen_ui_api::types::WorkflowStepResultOrder,
    ) -> Result<(), String> {
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| "the settings lock")?;
        let stored = repository
            .update_strict(|settings| {
                settings.insert(
                    "workflowStepResultOrder".into(),
                    serde_json::json!(order.as_str()),
                );
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        *cache = stored;
        Ok(())
    }
}
