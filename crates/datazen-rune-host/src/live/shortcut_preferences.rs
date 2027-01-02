//! Authorized scoped shortcut settings transaction.
use super::*;

impl LiveAdapter {
    pub(super) fn save_scoped_shortcut(
        &mut self,
        action: &'static str,
        binding: Option<&str>,
    ) -> Result<(), String> {
        use datazen::settings::domain::SettingsRepositoryError;

        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        #[cfg(feature = "native-sql-formatter")]
        let formatter_available = self.native_sql_formatter.is_some();
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| "the settings lock")?;
        // Validate and save both against one strict, locked document. Keep
        // user-facing collisions separate from the repository error wrapper.
        let mut rejection = None;
        let stored = repository
            .update_strict(|object| {
                let outcome = (|| -> Result<(), &'static str> {
                    #[cfg(feature = "native-sql-formatter")]
                    if formatter_available {
                        use datazen_ui_api::NativeNewQueryShortcut as Binding;
                        if action == "newQuery" {
                            let choice = binding
                                .and_then(Binding::from_wire)
                                .ok_or("Invalid New Query shortcut")?;
                            if native_new_query_conflicts_with_format(
                                choice,
                                live_sql_format::effective_shortcut(&serde_json::Value::Object(
                                    object.clone(),
                                ))
                                .as_deref(),
                            ) {
                                return Err("Shortcut already assigned to Format SQL");
                            }
                        } else if action == "formatSql" {
                            // Check the current on-disk choice before saving, not a stale
                            // process snapshot. Resetting Format can also restore a chord.
                            let mut proposed = serde_json::Value::Object(object.clone());
                            let custom = proposed
                                .as_object_mut()
                                .ok_or("the settings document is not an object")?
                                .entry("customKeymap")
                                .or_insert_with(|| serde_json::json!({}))
                                .as_object_mut()
                                .ok_or("customKeymap is not an object")?;
                            let choice = custom
                                .get("newQuery")
                                .and_then(serde_json::Value::as_str)
                                .and_then(Binding::from_wire)
                                .unwrap_or_default();
                            if let Some(binding) = binding {
                                custom.insert("formatSql".into(), serde_json::json!(binding));
                            } else {
                                custom.remove("formatSql");
                            }
                            if native_new_query_conflicts_with_format(
                                choice,
                                live_sql_format::effective_shortcut(&proposed).as_deref(),
                            ) {
                                return Err("Shortcut already assigned to New Query");
                            }
                        }
                    }
                    let custom = object
                        .entry("customKeymap")
                        .or_insert_with(|| serde_json::json!({}))
                        .as_object_mut()
                        .ok_or("customKeymap is not an object")?;
                    if let Some(binding) = binding {
                        custom.insert(action.into(), serde_json::json!(binding));
                    } else {
                        custom.remove(action);
                    }
                    Ok(())
                })();
                rejection = outcome.err();
                outcome
            })
            .map_err(|error| {
                if let Some(message) = rejection {
                    return message.to_owned();
                }
                match &error {
                    SettingsRepositoryError::BackendUnavailable(message)
                        if message == "The settings file is not an object" =>
                    {
                        "the settings document is not an object".to_owned()
                    }
                    _ => error.to_string(),
                }
            })?;
        *cache = stored;
        Ok(())
    }
}
