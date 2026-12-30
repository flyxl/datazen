//! Contracts for the summaries used by the saved tunnel dialog and reference list.

mod tests {
    use datazen_ui_api::{types::SavedTunnelSummary, TunnelUsage};
    use serde_json::json;

    #[test]
    fn the_summary_is_the_g9_secret_free_projection() {
        let summary = SavedTunnelSummary {
            id: "t-1".to_owned(),
            name: "Prod Bastion".to_owned(),
            kind: datazen_ui_api::SavedTunnelKind::HttpProxy,
        };
        let wire = serde_json::to_value(&summary).unwrap();
        assert_eq!(
            wire,
            json!({ "id": "t-1", "name": "Prod Bastion", "kind": "httpProxy" })
        );
        for key in [
            "password",
            "passphrase",
            "authToken",
            "privateKeyPath",
            "ssh",
            "httpProxy",
            "websocket",
        ] {
            assert!(
                wire.get(key).is_none(),
                "SavedTunnelSummary must not carry `{key}`: {wire}"
            );
        }
        // Round-trips.
        let back: SavedTunnelSummary = serde_json::from_value(wire).unwrap();
        assert_eq!(back, summary);
    }

    #[test]
    fn the_usage_round_trips_its_camel_case() {
        let usage = TunnelUsage {
            connection_ids: vec!["c1".to_owned(), "c2".to_owned()],
            connection_names: vec!["Alpha".to_owned(), "Beta".to_owned()],
        };
        let wire = serde_json::to_value(&usage).unwrap();
        assert_eq!(wire["connectionIds"], json!(["c1", "c2"]));
        assert_eq!(wire["connectionNames"], json!(["Alpha", "Beta"]));
        let back: TunnelUsage = serde_json::from_value(wire).unwrap();
        assert_eq!(back, usage);
    }
}
