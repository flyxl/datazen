//! Scalar Native settings interpretation and admitted default values.
use super::*;

/// Take the persisted app setting as part of this job's snapshot. Unknown or
/// absent settings retain the existing driver policy; reading never writes.
pub(super) fn native_table_default_order(document: &serde_json::Value) -> NativeTableDefaultOrder {
    use datazen_ui_api::DefaultTableSort;
    match effective_native_default_table_sort(document) {
        DefaultTableSort::PrimaryKeyAsc => NativeTableDefaultOrder::Driver,
        DefaultTableSort::PrimaryKeyDesc => NativeTableDefaultOrder::SinglePrimaryKeyDescending,
        DefaultTableSort::None => NativeTableDefaultOrder::Unordered,
    }
}

pub(super) fn effective_native_default_table_sort(
    document: &serde_json::Value,
) -> datazen_ui_api::DefaultTableSort {
    use datazen_ui_api::DefaultTableSort;
    document
        .get("defaultTableSort")
        .and_then(serde_json::Value::as_str)
        .and_then(DefaultTableSort::from_wire)
        .unwrap_or(DefaultTableSort::PrimaryKeyAsc)
}

pub(super) fn effective_native_row_count_mode(
    document: &serde_json::Value,
) -> datazen_ui_api::types::RowCountMode {
    use datazen_ui_api::types::RowCountMode;
    document
        .get("rowCountMode")
        .and_then(serde_json::Value::as_str)
        .and_then(RowCountMode::from_wire)
        .unwrap_or(RowCountMode::Auto)
}

pub(super) fn native_requested_row_count(
    mode: datazen_ui_api::types::RowCountMode,
) -> Option<datazen_driver_api::CountStrategy> {
    use datazen_driver_api::CountStrategy;
    use datazen_ui_api::types::RowCountMode;
    match mode {
        // The native catalog has no qualified table-size observation yet.
        // Automatic uses the driver's declared/fallback strategy, not a
        // guessed size or an extra count to decide whether to count.
        RowCountMode::Auto => None,
        RowCountMode::Exact => Some(CountStrategy::Exact),
        RowCountMode::Estimated => Some(CountStrategy::Estimated),
        RowCountMode::None => Some(CountStrategy::Unsupported),
    }
}

// What one setting write does to the document's ui object (L1): the
// scalar settings set one flat key verbatim; a layout size sets a key
// inside the layout sub-object.
pub(super) enum UiWrite {
    Scalar(&'static str, serde_json::Value),
    AppPreference(&'static str, serde_json::Value),
    Layout(String, u32),
}

pub(super) fn ui_write(setting: &datazen_ui_api::Setting) -> UiWrite {
    match setting {
        datazen_ui_api::Setting::Theme { dark } => {
            UiWrite::Scalar("themeDark", serde_json::json!(dark))
        }
        datazen_ui_api::Setting::ThemeMode { mode } => {
            UiWrite::Scalar("themeMode", serde_json::json!(mode))
        }
        datazen_ui_api::Setting::ThemePack { pack_id } => {
            UiWrite::Scalar("themePackId", serde_json::json!(pack_id))
        }
        datazen_ui_api::Setting::BuiltinLanguage { locale } => {
            UiWrite::Scalar("language", serde_json::json!(locale.code()))
        }
        datazen_ui_api::Setting::EditorFontSize { points } => {
            // React stores this exact name at app-settings level, not in Rune's UI bag.
            UiWrite::AppPreference("editorFontSize", serde_json::json!(points))
        }
        datazen_ui_api::Setting::EditorFontFamily { family } => {
            UiWrite::AppPreference("editorFontFamily", serde_json::json!(family.css_family()))
        }
        datazen_ui_api::Setting::EditorCompletionQuotePolicy { policy } => UiWrite::AppPreference(
            "editorCompletionQuotePolicy",
            serde_json::json!(policy.as_wire()),
        ),
        datazen_ui_api::Setting::EditorCompletionIncludeTablePrefix { enabled } => {
            UiWrite::AppPreference(
                "editorCompletionIncludeTablePrefix",
                serde_json::json!(enabled),
            )
        }
        datazen_ui_api::Setting::ContextDir { path } => {
            UiWrite::AppPreference("contextDir", serde_json::json!(path))
        }
        datazen_ui_api::Setting::SqlSyntaxTheme { theme } => {
            UiWrite::AppPreference("sqlSyntaxTheme", serde_json::json!(theme.id()))
        }
        datazen_ui_api::Setting::TablePageSize { rows } => {
            UiWrite::Scalar("tablePageSize", serde_json::json!(rows))
        }
        datazen_ui_api::Setting::QueryMaxRows { rows } => {
            UiWrite::Scalar("queryMaxRows", serde_json::json!(rows))
        }
        datazen_ui_api::Setting::Layout { key, value } => UiWrite::Layout(key.clone(), *value),
    }
}

#[cfg(feature = "native-sql-formatter")]
pub(super) fn native_new_query_conflicts_with_format(
    new_query: datazen_ui_api::NativeNewQueryShortcut,
    format: Option<&str>,
) -> bool {
    use datazen_ui_api::{to_shortcut_hook_format, NativeNewQueryShortcut};
    if new_query == NativeNewQueryShortcut::ModN {
        return false;
    }
    let new_query = rune::Chord::parse(&to_shortcut_hook_format(new_query.wire()));
    let format = format.and_then(|wire| rune::Chord::parse(&to_shortcut_hook_format(wire)).ok());
    matches!((new_query, format), (Ok(a), Some(b)) if a.same_keys(&b, rune::KeyPlatform::current()))
}

/// Default for the ordinary New Connection form, which has no explicit pool
/// size field. Do not call this for imported/edited configs or live resources.
pub(super) fn new_profile_pool_default(engine: &str, settings: &serde_json::Value) -> Option<u32> {
    // Only these two linked canonical drivers have audited direct-pool
    // consumers. Resource capabilities describe leased/fixed purposes, not
    // the direct connect config knob; do not infer this from a pooled budget.
    datazen_driver_api::driver_server_profile(engine)?;
    stored_pool_default(settings).ok().flatten()
}

pub(super) fn seed_new_profile_pool_default(
    config: &mut datazen_driver_api::ConnectionConfig,
    data_dir: &Path,
) {
    if datazen_driver_api::driver_server_profile(&config.database_type).is_none() {
        return;
    }
    let file =
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(data_dir));
    if let Ok(document) = file.strict_document() {
        if let Some(size) = new_profile_pool_default(&config.database_type, &document) {
            config.max_pool_size = size;
        }
    }
}

pub(super) fn stored_pool_default(
    settings: &serde_json::Value,
) -> Result<Option<u32>, &'static str> {
    let document = settings.as_object().ok_or("Invalid settings document.")?;
    stored_pool_default_from_map(document)
}

pub(super) fn stored_pool_default_from_map(
    document: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<u32>, &'static str> {
    let nested = match document.get("execution") {
        Some(execution) => execution
            .as_object()
            .ok_or("Invalid execution settings.")?
            .get("connectionPoolSize"),
        None => None,
    };
    Ok(nested
        .or_else(|| document.get("connectionPoolSize"))
        .and_then(serde_json::Value::as_u64)
        .filter(|size| (1..=100).contains(size))
        .map(|size| size as u32))
}

pub(super) fn update_pool_default(
    document: &mut serde_json::Map<String, serde_json::Value>,
    expected: u32,
    size: u32,
) -> Result<(), &'static str> {
    if !(1..=100).contains(&size) {
        return Err("Enter a whole number from 1 to 100.");
    }
    if stored_pool_default_from_map(document)?.unwrap_or(10) != expected {
        return Err("The connection pool default changed. Close this editor and reopen it.");
    }
    let target = if document.contains_key("execution") {
        document
            .get_mut("execution")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or("Invalid execution settings.")?
    } else {
        document
    };
    target.insert("connectionPoolSize".into(), serde_json::json!(size));
    Ok(())
}

pub(super) fn effective_native_select_limit(
    settings: &serde_json::Value,
) -> datazen_ui_api::NativeSelectLimit {
    // The current SQLite and PostgreSQL publication cap admits one extra
    // row for the truncation probe. Keep the existing 1..=10000 display
    // range, including for top-level values imported from React.
    fn valid(value: Option<&serde_json::Value>) -> Option<u32> {
        value
            .and_then(serde_json::Value::as_u64)
            .and_then(|rows| u32::try_from(rows).ok())
            .filter(|rows| {
                (datazen_ui_api::Setting::QueryMaxRows { rows: *rows })
                    .validate()
                    .is_ok()
            })
    }

    let explicit = settings
        .get("limitSelectResults")
        .and_then(serde_json::Value::as_bool);
    let native = valid(settings.get("ui").and_then(|ui| ui.get("queryMaxRows")));
    let effective_rows = match explicit {
        Some(false) => None,
        Some(true) => native
            .or_else(|| valid(settings.get("queryResultLimit")))
            .or(Some(datazen_ui_api::DEFAULT_QUERY_RESULT_LIMIT as u32)),
        None => native,
    };
    datazen_ui_api::NativeSelectLimit {
        explicit,
        effective_rows,
    }
}

pub(super) fn native_safe_mode(settings: &serde_json::Value) -> bool {
    settings
        .get("safeMode")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true)
}
