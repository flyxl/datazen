use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn a_favorite_round_trips_its_front_matter_fields() {
    let favorite = FavoriteQuery {
        id: "01JD8ZQ5X7MW3R8Q2V8S4T6U9A".into(),
        connection_id: "c1".into(),
        title: "Daily active users".into(),
        sql: "SELECT count(*) FROM events WHERE …".into(),
        created_at: "2026-11-20T03:14:15Z".into(),
        updated_at: Some("2026-11-20T04:00:00Z".into()),
        database: Some("analytics".into()),
        keyword: None,
        folder: Some("reports/weekly".into()),
    };
    let wire = encode(&favorite);
    assert_eq!(wire["id"], "01JD8ZQ5X7MW3R8Q2V8S4T6U9A");
    assert_eq!(wire["folder"], "reports/weekly");
    // `keyword` is `?: string | null` — the key stays present with
    // `null` for a known-absent value.
    assert_eq!(wire["keyword"], serde_json::Value::Null);
    let back: FavoriteQuery = decode(wire);
    assert_eq!(back, favorite);
}

#[test]
fn the_minimal_front_matter_still_decodes() {
    // The file-first switch's older front-matter carried only the five
    // required fields — everything else reads as its absence.
    let minimal: FavoriteQuery = decode(serde_json::json!({
        "id": "01JD8ZQ5X7MW3R8Q2V8S4T6U9A",
        "connectionId": "c1",
        "title": "Untitled",
        "sql": "SELECT 1",
        "createdAt": "2026-11-20T03:14:15Z"
    }));
    assert!(minimal.updated_at.is_none());
    assert!(minimal.database.is_none());
    assert!(minimal.keyword.is_none());
    assert!(minimal.folder.is_none());
    // And a root-level favorite (no folder) round-trips the null wire.
    let wire = encode(&minimal);
    assert_eq!(wire["folder"], serde_json::Value::Null);
}
