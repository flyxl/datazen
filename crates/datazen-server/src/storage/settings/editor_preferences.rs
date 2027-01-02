use super::{
    backend, default_shared_settings, stored_preferences, write_preference_leaf,
    ServerSettingsStore,
};
use datazen::settings::{
    editor_preferences::{
        apply_editor_preference, EditorPreferenceChange, EditorPreferenceError,
        EditorPreferenceValues,
    },
    SettingsRepositoryError,
};
use rusqlite::TransactionBehavior;

fn decode(raw: &str) -> Result<EditorPreferenceValues, SettingsRepositoryError> {
    if !raw.trim_start().starts_with('{') {
        return Err(backend("Stored preferences are not an object."));
    }
    serde_json::from_str(raw).map_err(|_| backend("Stored editor preferences are invalid."))
}

fn leaf(
    change: &EditorPreferenceChange,
) -> Result<(&'static str, String), SettingsRepositoryError> {
    let (path, value) = match change {
        EditorPreferenceChange::FontSize { requested, .. } => {
            ("$.editorFontSize", serde_json::to_string(requested))
        }
        EditorPreferenceChange::FontFamily { requested, .. } => (
            "$.editorFontFamily",
            serde_json::to_string(requested.css_family()),
        ),
        EditorPreferenceChange::SyntaxTheme { requested, .. } => {
            ("$.sqlSyntaxTheme", serde_json::to_string(requested.id()))
        }
        EditorPreferenceChange::QuotePolicy { requested, .. } => (
            "$.editorCompletionQuotePolicy",
            serde_json::to_string(requested.as_wire()),
        ),
        EditorPreferenceChange::IncludeTablePrefix { requested, .. } => (
            "$.editorCompletionIncludeTablePrefix",
            serde_json::to_string(requested),
        ),
    };
    Ok((
        path,
        value.map_err(|_| backend("Editor preference could not be encoded."))?,
    ))
}

pub(crate) enum EditorPreferenceWrite {
    Confirmed {
        values: EditorPreferenceValues,
        changed: bool,
    },
    Rejected(EditorPreferenceError),
}

impl ServerSettingsStore {
    pub(crate) async fn read_editor_preferences(
        &self,
    ) -> Result<EditorPreferenceValues, SettingsRepositoryError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let conn = this.store.lock_for_adapter().map_err(backend)?;
            Ok(stored_preferences(&conn, &this.organization_id)?
                .as_deref()
                .map(decode)
                .transpose()?
                .unwrap_or_else(|| default_shared_settings().preferences.into()))
        })
        .await
        .map_err(backend)?
    }

    pub(crate) async fn mutate_editor_preference(
        &self,
        change: EditorPreferenceChange,
    ) -> Result<EditorPreferenceWrite, SettingsRepositoryError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = this.store.lock_for_adapter().map_err(backend)?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(backend)?;
            let (mut values, existing) = match stored_preferences(&tx, &this.organization_id)? {
                Some(raw) => (decode(&raw)?, true),
                None => (default_shared_settings().preferences.into(), false),
            };
            match apply_editor_preference(&mut values, &change) {
                Err(error) => return Ok(EditorPreferenceWrite::Rejected(error)),
                Ok(false) => {
                    return Ok(EditorPreferenceWrite::Confirmed {
                        values,
                        changed: false,
                    })
                }
                Ok(true) => {}
            }
            let (path, json) = leaf(&change)?;
            write_preference_leaf(&tx, &this.organization_id, path, &json, existing)?;
            let confirmed = stored_preferences(&tx, &this.organization_id)?
                .as_deref()
                .map(decode)
                .transpose()?
                .filter(|observed| *observed == values)
                .ok_or_else(|| backend("Editor preference was not confirmed."))?;
            tx.commit().map_err(backend)?;
            Ok(EditorPreferenceWrite::Confirmed {
                values: confirmed,
                changed: true,
            })
        })
        .await
        .map_err(backend)?
    }
}
