//! The Editor switch and the ER reader share the same adapter-owned revision.
use super::LiveAdapter;
use crate::settings::{settings_path, FileSettingsRepository};
use datazen_ui_api::NativeFkPrediction;
use serde_json::{Map, Value};

const KEY: &str = "enableFkPrediction";
const UNAVAILABLE: &str = "Could not save the foreign key prediction preference.";
const CHANGED: &str = "The foreign key prediction preference changed. Review the current setting.";

fn enabled(root: &Map<String, Value>) -> Option<bool> {
    match root.get(KEY) {
        Some(value) => value.as_bool(),
        None => Some(false),
    }
}

pub(super) fn snapshot(document: &Value) -> Option<NativeFkPrediction> {
    Some(NativeFkPrediction {
        enabled: enabled(document.as_object()?)?,
        revision: uuid::Uuid::new_v4().as_u128(),
    })
}

impl LiveAdapter {
    pub(super) fn commit_fk_prediction(
        &mut self,
        expected: NativeFkPrediction,
        value: bool,
    ) -> Result<(), String> {
        if self.fk_prediction != Some(expected) {
            return Err(CHANGED.into());
        }
        let repository = FileSettingsRepository::open(&settings_path(&self.data_dir));
        let mut cache = self.settings_document.lock().map_err(|_| UNAVAILABLE)?;
        let mut stale = false;
        let saved = repository
            .update_strict_if_changed(|root| {
                if enabled(root) != Some(expected.enabled) {
                    stale = true;
                    return Ok(false);
                }
                if value == expected.enabled {
                    return Ok(false);
                }
                root.insert(KEY.into(), Value::Bool(value));
                Ok(true)
            })
            .map_err(|_| UNAVAILABLE)?;
        if stale || value != expected.enabled {
            self.fk_prediction = snapshot(&saved);
        }
        *cache = saved;
        if stale {
            Err(CHANGED.into())
        } else {
            Ok(())
        }
    }
}
