//! Scalar settings read from the live cache and written through the strict
//! repository. Each preference owns one wire key, default and failure label.
use super::LiveAdapter;
use crate::settings::{settings_path, FileSettingsRepository};
use datazen_ui_api::types::{
    GridDensity, TableDataPreferences, DEFAULT_GRID_ALTERNATING_ROWS,
    DEFAULT_GRID_AUTO_HIDE_SCROLLBAR, DEFAULT_GRID_DENSITY, DEFAULT_GRID_ROW_NUMBERS,
    DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD,
};
use serde_json::Value;

pub(super) const GRID_ALTERNATING_ROWS: &str = "gridAlternatingRows";
pub(super) const GRID_ROW_NUMBERS: &str = "gridRowNumbers";
pub(super) const GRID_AUTO_HIDE_SCROLLBAR: &str = "gridAutoHideScrollbar";
pub(super) const ROW_COUNT_ESTIMATE_THRESHOLD: &str = "rowCountEstimateThreshold";
pub(super) const GRID_DENSITY: &str = "gridDensity";

pub(super) fn effective_scalar<T>(
    document: &Value,
    key: &str,
    getter: impl FnOnce(&Value) -> Option<T>,
    default: T,
) -> T {
    document.get(key).and_then(getter).unwrap_or(default)
}

pub(super) fn effective_grid_density(document: &Value) -> GridDensity {
    effective_scalar(
        document,
        GRID_DENSITY,
        |value| value.as_str().and_then(GridDensity::from_wire),
        DEFAULT_GRID_DENSITY,
    )
}

pub(super) fn table_data_snapshot(document: &Value) -> TableDataPreferences {
    TableDataPreferences {
        row_count_mode: super::effective_native_row_count_mode(document),
        default_table_sort: super::effective_native_default_table_sort(document),
        grid_density: effective_grid_density(document),
        row_count_estimate_threshold: effective_scalar(
            document,
            ROW_COUNT_ESTIMATE_THRESHOLD,
            Value::as_u64,
            DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD,
        ),
        grid_alternating_rows: effective_scalar(
            document,
            GRID_ALTERNATING_ROWS,
            Value::as_bool,
            DEFAULT_GRID_ALTERNATING_ROWS,
        ),
        grid_row_numbers: effective_scalar(
            document,
            GRID_ROW_NUMBERS,
            Value::as_bool,
            DEFAULT_GRID_ROW_NUMBERS,
        ),
        grid_auto_hide_scrollbar: effective_scalar(
            document,
            GRID_AUTO_HIDE_SCROLLBAR,
            Value::as_bool,
            DEFAULT_GRID_AUTO_HIDE_SCROLLBAR,
        ),
    }
}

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
    ($($read:ident, $write:ident: $ty:ty, $getter:ident, $key:expr, $default:expr, $name:literal;)+) => {
        $(
            fn $read(&self) -> Result<$ty, String> {
                let cache = self.settings_document.lock()
                    .map_err(|_| concat!("Could not read ", $name, "."))?;
                Ok(crate::live::preferences::effective_scalar(&cache, $key, serde_json::Value::$getter, $default))
            }

            fn $write(&mut self, value: $ty) -> Result<(), String> {
                self.save_preference($key, value.into(), concat!("Could not save ", $name, "."))
            }
        )+
    };
}
pub(super) use scalar_preferences;
