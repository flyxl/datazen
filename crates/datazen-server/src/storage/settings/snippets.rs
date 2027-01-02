//! Read and atomically update only the persisted organization's snippet
//! leaf, without round-tripping unrelated preferences through a stale DTO.
use super::{backend, default_shared_settings, now_string, ServerSettingsStore};
use datazen::settings::{
    snippets::{
        apply_snippet_mutation, validate_inventory, SnippetMutation, SnippetMutationError,
        MAX_SNIPPET_COLLECTION_BYTES,
    },
    SettingsRepositoryError, SqlSnippet,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSnippets {
    sql_snippets: Vec<SqlSnippet>,
}

fn stored_preferences(
    conn: &Connection,
    organization: &str,
) -> Result<Option<String>, SettingsRepositoryError> {
    conn.query_row(
        "SELECT settings_json FROM server_settings
         WHERE organization_id = ?1 AND section = 'preferences'",
        [organization],
        |row| row.get(0),
    )
    .optional()
    .map_err(backend)
}

fn decode(raw: &str) -> Result<Vec<SqlSnippet>, SettingsRepositoryError> {
    // Missing, repeated, wrong-type or malformed leaf is not a fresh default.
    if raw.len() > MAX_SNIPPET_COLLECTION_BYTES {
        return Err(backend("Stored preferences exceed the snippet read bound."));
    }
    if !raw.trim_start().starts_with('{') {
        return Err(backend("Stored preferences are not an object."));
    }
    serde_json::from_str::<StoredSnippets>(raw)
        .map(|stored| stored.sql_snippets)
        .map_err(|_| backend("Stored SQL snippets are invalid."))
}

pub(crate) enum SnippetWrite {
    Applied(Vec<SqlSnippet>),
    Unchanged(Vec<SqlSnippet>),
    Rejected(SnippetMutationError),
}

impl ServerSettingsStore {
    pub(crate) async fn read_sql_snippets(
        &self,
    ) -> Result<Vec<SqlSnippet>, SettingsRepositoryError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let conn = this.store.lock_for_adapter().map_err(backend)?;
            let rows = stored_preferences(&conn, &this.organization_id)?
                .as_deref()
                .map(decode)
                .transpose()?
                .unwrap_or_else(|| default_shared_settings().preferences.sql_snippets);
            validate_inventory(&rows)
                .map_err(|_| backend("Stored SQL snippet identities are invalid."))?;
            Ok(rows)
        })
        .await
        .map_err(backend)?
    }

    pub(crate) async fn mutate_sql_snippets(
        &self,
        mutation: SnippetMutation,
    ) -> Result<SnippetWrite, SettingsRepositoryError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = this.store.lock_for_adapter().map_err(backend)?;
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(backend)?;
            let (mut rows, existing) = match stored_preferences(&tx, &this.organization_id)? {
                Some(raw) => (decode(&raw)?, true),
                None => (default_shared_settings().preferences.sql_snippets, false),
            };
            // Invalid existing ids indicate a damaged inventory, not a failed
            // user edit. Never write a cleaned or silently deduplicated copy.
            match apply_snippet_mutation(&mut rows, mutation) {
                Ok(false) => return Ok(SnippetWrite::Unchanged(rows)),
                Err(SnippetMutationError::InvalidInventory) =>
                    return Err(backend("Stored SQL snippet identities are invalid.")),
                Err(error) => return Ok(SnippetWrite::Rejected(error)),
                Ok(true) => {}
            }
            // Serialize the actual shared leaf once at its persistent boundary.
            let json = serde_json::to_string(&rows).map_err(|_| backend("SQL snippets could not be encoded."))?;
            if json.len() > MAX_SNIPPET_COLLECTION_BYTES {
                return Ok(SnippetWrite::Rejected(SnippetMutationError::TooLarge));
            }
            let now = now_string();
            let affected = if existing {
                tx.execute(
                    "UPDATE server_settings
                     SET settings_json = json_set(settings_json, '$.sqlSnippets', json(?2)),
                         updated_at = ?3
                     WHERE organization_id = ?1 AND section = 'preferences'",
                    params![this.organization_id, json, now],
                )
            } else {
                let defaults = serde_json::to_string(&default_shared_settings().preferences)
                    .map_err(|_| backend("Default preferences could not be encoded."))?;
                tx.execute(
                    "INSERT INTO server_settings(organization_id, section, settings_json, created_at, updated_at)
                     VALUES (?1, 'preferences', json_set(?2, '$.sqlSnippets', json(?3)), ?4, ?4)",
                    params![this.organization_id, defaults, json, now],
                )
            }.map_err(backend)?;
            if affected != 1 {
                return Err(backend("SQL snippet write was not confirmed."));
            }
            // The same transaction observes the exact authoritative value.
            // Excess size or malformed receipt rolls back; no partial write.
            let confirmed = stored_preferences(&tx, &this.organization_id)?
                .ok_or_else(|| backend("SQL snippet write was not confirmed."))?;
            if confirmed.len() > MAX_SNIPPET_COLLECTION_BYTES {
                return Ok(SnippetWrite::Rejected(SnippetMutationError::TooLarge));
            }
            let confirmed = decode(&confirmed)?;
            if confirmed != rows {
                return Err(backend("SQL snippet write was not confirmed."));
            }
            tx.commit().map_err(backend)?;
            Ok(SnippetWrite::Applied(confirmed))
        })
        .await
        .map_err(backend)?
    }
}
