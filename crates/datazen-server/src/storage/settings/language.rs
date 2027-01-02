//! Narrow updates for the organization's shared language preference.
//!
//! Unlike the legacy whole-document PUT, a language choice compares and
//! changes one leaf within one SQLite transaction. Other preferences,
//! unrelated sections, and opaque future values stay untouched.

use rusqlite::{Connection, TransactionBehavior};
use serde::Deserialize;

use super::{
    backend, default_shared_settings, stored_preferences, write_preference_leaf_sql,
    ServerSettingsStore,
};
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
    stored_preferences(connection, organization)?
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
            let current = stored.as_deref().or(default
                .as_ref()
                .map(|preferences| preferences.language.as_str()));
            if current != Some(expected.as_str()) {
                return Ok(None);
            }
            if current == Some(requested.as_str()) {
                return Ok(Some(requested));
            }
            let defaults = default
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(backend)?;
            let json = serde_json::to_string(&requested).map_err(backend)?;
            write_preference_leaf_sql(
                &tx,
                &this.organization_id,
                "$.language",
                &json,
                defaults.as_deref(),
            )?;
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
