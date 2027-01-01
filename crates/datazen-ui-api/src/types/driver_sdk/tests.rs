use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn tunnel_source_keeps_the_react_literals() {
    let table = [
        (TunnelSource::None, "none"),
        (TunnelSource::Saved, "saved"),
        (TunnelSource::Inline, "inline"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: TunnelSource = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn saved_tunnel_summaries_stay_secret_free_and_narrow_to_real_strategies() {
    let summary = SavedTunnelSummary {
        id: "t1".into(),
        name: "Prod Bastion".into(),
        kind: SavedTunnelKind::WebSocket,
    };
    // Exactly three keys — no credential leg exists to leak.
    assert_eq!(
        encode(&summary),
        serde_json::json!({ "id": "t1", "name": "Prod Bastion", "kind": "websocket" })
    );
    let back: SavedTunnelSummary = decode(encode(&summary));
    assert_eq!(back, summary);
}

#[test]
fn tunnel_usage_keeps_two_parallel_lists() {
    let usage = TunnelUsage {
        connection_ids: vec!["c1".into(), "c2".into()],
        connection_names: vec!["Analytics".into(), "Billing".into()],
    };
    let wire = encode(&usage);
    assert_eq!(wire["connectionIds"], serde_json::json!(["c1", "c2"]));
    assert_eq!(
        wire["connectionNames"],
        serde_json::json!(["Analytics", "Billing"])
    );
    let back: TunnelUsage = decode(wire);
    assert_eq!(back, usage);
}

#[test]
fn table_options_snapshot_mirrors_the_driver_api_skip_wire() {
    // Absent stays absent (the twin's own emission)…
    let bare = TableOptionsSnapshot {
        comment: None,
        engine: None,
        charset: None,
    };
    assert_eq!(encode(&bare), serde_json::json!({}));
    // …while each leg can carry a value…
    let full = TableOptionsSnapshot {
        comment: Some("facts since 2019".into()),
        engine: Some("InnoDB".into()),
        charset: Some("utf8mb4".into()),
    };
    assert_eq!(
        encode(&full),
        serde_json::json!({
            "comment": "facts since 2019",
            "engine": "InnoDB",
            "charset": "utf8mb4",
        })
    );
    // …and explicit `null` payloads decode too (the `?: string | null`
    // union's other leg).
    let from_nulls: TableOptionsSnapshot =
        decode(serde_json::json!({ "comment": null, "engine": null, "charset": null }));
    assert_eq!(from_nulls, bare);
}
