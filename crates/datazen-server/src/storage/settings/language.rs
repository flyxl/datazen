//! Narrow updates for the organization's shared language preference.
//!
//! Unlike the legacy whole-document PUT, a language choice compares and
//! changes one leaf within one SQLite transaction. Other preferences,
//! unrelated sections, and opaque future values stay untouched.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;

use super::{backend, default_shared_settings, now_string, ServerSettingsStore};
use datazen::settings::SettingsRepositoryError;

#[derive(Deserialize)]
struct StoredLanguage {
    language: String,
}

/// Deserializing only this field rejects an absent, wrong-type or duplicate
/// language rather than treating malformed data as the first-run default.
/// The other stored values are not round-tripped through a second DTO.
fn stored_language(
    connection: &Connection,
    organization: &str,
) -> Result<Option<String>, SettingsRepositoryError> {
    let preferences: Option<String> = connection
        .query_row(
            "SELECT settings_json FROM server_settings
             WHERE organization_id = ?1 AND section = 'preferences'",
            [organization],
            |row| row.get(0),
        )
        .optional()
        .map_err(backend)?;
    preferences
        .map(|raw| {
            if !raw.trim_start().starts_with('{') {
                return Err(backend("Stored preferences are not an object."));
            }
            serde_json::from_str::<StoredLanguage>(&raw)
                .map(|value| value.language)
                .map_err(|_| backend("Stored language preference is invalid."))
        })
        .transpose()
}

impl ServerSettingsStore {
    pub(crate) async fn read_language(&self) -> Result<String, SettingsRepositoryError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let conn = this.store.lock_for_adapter().map_err(backend)?;
            Ok(stored_language(&conn, &this.organization_id)?
                .unwrap_or_else(|| default_shared_settings().preferences.language))
        })
        .await
        .map_err(backend)?
    }

    /// Returns None when the exact previously observed raw language differs.
    /// No-op choices, even on a fresh organization, never materialize a row.
    pub(crate) async fn update_language(
        &self,
        expected: String,
        requested: String,
    ) -> Result<Option<String>, SettingsRepositoryError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = this.store.lock_for_adapter().map_err(backend)?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(backend)?;
            let stored = stored_language(&tx, &this.organization_id)?;
            let default = stored
                .is_none()
                .then(|| default_shared_settings().preferences);
            let current = stored
                .as_deref()
                .or_else(|| {
                    default
                        .as_ref()
                        .map(|preferences| preferences.language.as_str())
                })
                .expect("stored or canonical default language");
            if current != expected {
                return Ok(None);
            }
            if current == requested {
                return Ok(Some(requested));
            }
            let now = now_string();
            if let Some(mut preferences) = default {
                preferences.language.clone_from(&requested);
                let raw = serde_json::to_string(&preferences).map_err(backend)?;
                tx.execute(
                    "INSERT INTO server_settings
                        (organization_id, section, settings_json, created_at, updated_at)
                     VALUES (?1, 'preferences', ?2, ?3, ?3)",
                    params![this.organization_id, raw, now],
                )
                .map_err(backend)?;
            } else {
                // SQLite's text-valued JSON mutation keeps unknown members
                // and never touches another organization or section.
                tx.execute(
                    "UPDATE server_settings
                     SET settings_json = json_set(settings_json, '$.language', ?2),
                         updated_at = ?3
                     WHERE organization_id = ?1 AND section = 'preferences'",
                    params![this.organization_id, requested, now],
                )
                .map_err(backend)?;
            }
            let confirmed = stored_language(&tx, &this.organization_id)?
                .filter(|value| value == &requested)
                .ok_or_else(|| backend("Language update was not confirmed."))?;
            tx.commit().map_err(backend)?;
            Ok(Some(confirmed))
        })
        .await
        .map_err(backend)?
    }
}
