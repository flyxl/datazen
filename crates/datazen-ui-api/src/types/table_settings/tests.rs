use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}
#[test]
fn the_table_read_settings_keep_their_literals() {
    let modes = [
        (RowCountMode::Auto, "auto"),
        (RowCountMode::Exact, "exact"),
        (RowCountMode::Estimated, "estimated"),
        (RowCountMode::None, "none"),
    ];
    for (value, literal) in modes {
        assert_eq!(value.as_str(), literal);
        let parsed: RowCountMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let sorts = [
        (DefaultTableSort::PrimaryKeyAsc, "primaryKeyAsc"),
        (DefaultTableSort::PrimaryKeyDesc, "primaryKeyDesc"),
        (DefaultTableSort::None, "none"),
    ];
    for (value, literal) in sorts {
        assert_eq!(value.as_str(), literal);
        let parsed: DefaultTableSort = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let densities = [
        (GridDensity::Compact, "compact"),
        (GridDensity::Standard, "standard"),
        (GridDensity::Relaxed, "relaxed"),
    ];
    for (value, literal) in densities {
        assert_eq!(value.as_str(), literal);
        let parsed: GridDensity = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn the_settings_file_default_literals_stay_pinned() {
    // React types/settings.ts's constants (T255): the file's seven
    // defaults, pinned by literal. They are NOT on the aggregate's
    // export surface (types/index.ts re-exports the three types only,
    // and this module's constants mirror that reachability: the module
    // path, not the family root) — nobody forces a strategy, the default
    // order is the primary key ascending, the default density is the
    // delta of zero, and the chrome toggles keep their pre-setting
    // behaviour.
    assert_eq!(DEFAULT_ROW_COUNT_MODE, RowCountMode::Auto);
    assert_eq!(DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD, 200_000);
    assert_eq!(DEFAULT_TABLE_SORT, DefaultTableSort::PrimaryKeyAsc);
    assert_eq!(DEFAULT_GRID_DENSITY, GridDensity::Standard);
    assert!(DEFAULT_GRID_ALTERNATING_ROWS);
    assert!(DEFAULT_GRID_ROW_NUMBERS);
    assert!(!DEFAULT_GRID_AUTO_HIDE_SCROLLBAR);
}
