//! Scalar settings read from the live cache and written through the strict
//! repository. Each preference owns one wire key, default and failure label.
use super::LiveAdapter;
use crate::settings::{settings_path, FileSettingsRepository};
use serde_json::Value;

impl LiveAdapter {
    pub(super) fn save_preference(
        &mut self,
        key: &'static str,
        value: Value,
        failure: &'static str,
    ) -> Result<(), String> {
        let repository = FileSettingsRepository::open(&settings_path(&self.data_dir));
        let mut cache = self.settings_document.lock().map_err(|_| failure)?;
        *cache = repository
            .update_strict(|document| {
                document.insert(key.into(), value);
                Ok(())
            })
            .map_err(|_| failure)?;
        Ok(())
    }
}

// Adapter method names remain explicit so they stay searchable. Structured
// settings, validation and generation checks belong to their own ports.
macro_rules! scalar_preferences {
    ($($read:ident, $write:ident: $ty:ty, $getter:ident, $key:literal, $default:expr, $name:literal;)+) => {
        $(
            fn $read(&self) -> Result<$ty, String> {
                let cache = self.settings_document.lock()
                    .map_err(|_| concat!("Could not read ", $name, "."))?;
                Ok(cache.get($key).and_then(serde_json::Value::$getter).unwrap_or($default))
            }

            fn $write(&mut self, value: $ty) -> Result<(), String> {
                self.save_preference($key, value.into(), concat!("Could not save ", $name, "."))
            }
        )+
    };
}
pub(super) use scalar_preferences;
