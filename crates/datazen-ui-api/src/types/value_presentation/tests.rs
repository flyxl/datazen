use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn the_stored_shape_round_trips_opaquely() {
    let stored = StoredValuePresentationSettings {
        version: 1,
        renderers: {
            let mut map = BTreeMap::new();
            map.insert(
                "datazen.timestamp".into(),
                StoredRendererSettings {
                    enabled: true,
                    options: serde_json::json!({
                        "interpretation": { "kind": "unix", "unit": "milliseconds" },
                        "format": "iso",
                        "displayTimeZone": { "kind": "utc" },
                    }),
                },
            );
            map
        },
        rules: None,
        column_overrides: None,
    };
    let wire = encode(&stored);
    assert_eq!(wire["version"], 1);
    assert_eq!(wire["renderers"]["datazen.timestamp"]["enabled"], true);
    // The renderer options stay the opaque JSON they arrived as.
    assert_eq!(
        wire["renderers"]["datazen.timestamp"]["options"]["format"],
        "iso"
    );
    // The additive optional fields stay absent (the v1 default).
    assert!(wire.get("rules").is_none());
    assert!(wire.get("columnOverrides").is_none());
    let back: StoredValuePresentationSettings = decode(wire);
    assert_eq!(back, stored);
}

#[test]
fn additive_fields_and_unknown_versions_read_back() {
    // A T08/T10 payload: rules and columnOverrides present.
    let full: StoredValuePresentationSettings = decode(serde_json::json!({
        "version": 1,
        "renderers": {},
        "rules": [{ "name": "epoch columns", "enabled": true }],
        "columnOverrides": { "c1|db|ns|t|col": { "mode": "raw" } }
    }));
    assert_eq!(full.rules.as_ref().map(Vec::len), Some(1));
    assert_eq!(full.column_overrides.as_ref().map(BTreeMap::len), Some(1));
    // An old payload (pre-T08) reads as their absence…
    let old: StoredValuePresentationSettings =
        decode(serde_json::json!({ "version": 1, "renderers": {} }));
    assert!(old.rules.is_none());
    assert!(old.column_overrides.is_none());
    // …and an unknown top-level version is preserved verbatim — the
    // opaque legs keep whatever they carried, `version` is not rewritten.
    let unknown: StoredValuePresentationSettings =
        decode(serde_json::json!({ "version": 99, "renderers": {} }));
    assert_eq!(unknown.version, 99);
}
