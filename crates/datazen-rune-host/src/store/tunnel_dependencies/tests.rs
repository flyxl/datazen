use super::*;
use serde_json::{json, Value};

fn profile(id: &str, tunnel: Value) -> Value {
    json!({"id": id, "name": "synthetic", "databaseType": "sqlite",
           "tunnelId": tunnel, "password": "not-a-real-secret",
           "passwordFormat": "invalid-encrypted-fixture"})
}

#[test]
fn duplicate_reference_fields_never_collapse_into_a_false_unused_snapshot() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("connections.json");
    let repo = FileConnectionRepository::open(&path).unwrap();
    let _lock = std::fs::File::create(path.with_added_extension("lock")).unwrap();
    for raw in [
        r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":"ticket"}],"connections":[]}"#,
        r#"{"connections":[],"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":"ticket"}]}"#,
        r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":"ticket","tunnelId":null}]}"#,
        r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":null,"tunnelId":"ticket"}]}"#,
        r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","id":"other"}]}"#,
        r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","options":{"tunnelId":"ticket","tunnelId":null}}]}"#,
        r#"{"connections":[],"connections":[]}"#,
    ] {
        std::fs::write(&path, raw).unwrap();
        assert_eq!(
            repo.native_tunnel_dependencies("ticket"),
            TunnelDependencies::Unverified
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
    }
}

#[test]
fn private_inspection_parser_keeps_json_values_and_refuses_over_budget() {
    let raw = br#"{"fixtures":[null,true,0,-8,1.25,"string",{"unique":"yes"}]}"#;
    assert_eq!(
        read_unique_inspection_json(&raw[..]),
        serde_json::from_slice::<Value>(raw).ok()
    );
    assert!(read_unique_inspection_json(&vec![b' '; 4 * 1024 * 1024 + 1][..]).is_none());
}

#[test]
fn reads_latest_exact_reference_without_unlocking_or_rewriting_connection_store() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("connections.json");
    let write = |value| {
        let data = serde_json::to_vec_pretty(&value).unwrap();
        std::fs::write(&path, &data).unwrap();
        data
    };
    let repo = FileConnectionRepository::open(&path).unwrap();
    assert_eq!(
        repo.native_tunnel_dependencies("fixture-tunnel"),
        TunnelDependencies::Unverified
    );

    let bytes =
        write(json!({"connections": [profile("row", json!("other-id"))], "preserve": true}));
    let sidecar = path.with_added_extension("lock");
    assert_eq!(
        repo.native_tunnel_dependencies("fixture-tunnel"),
        TunnelDependencies::Unverified
    );
    assert!(!sidecar.exists());
    let writer = std::fs::File::create(&sidecar).unwrap();
    writer.lock().unwrap();
    assert_eq!(
        repo.native_tunnel_dependencies("fixture-tunnel"),
        TunnelDependencies::Unverified
    );
    writer.unlock().unwrap();

    assert_eq!(
        repo.native_tunnel_dependencies("fixture-tunnel"),
        TunnelDependencies::NoReferencesInNativeStore
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);

    let bytes = write(json!({"connections": [profile("row", json!("fixture-tunnel"))]}));
    assert_eq!(
        repo.native_tunnel_dependencies("fixture-tunnel"),
        TunnelDependencies::Referenced
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);

    for data in [
        json!({"connections": [profile("row", Value::Null), profile("row", Value::Null)]}),
        json!({"connections": [profile("row", json!(" fixture-tunnel "))]}),
        json!({"connections": [profile("row", json!(5))]}),
        json!({"unexpectedStore": []}),
        json!({"connections":[{"id":"row","name":"Synthetic","databaseType":"sqlite","tunnel_id":"fixture-tunnel"}]}),
    ] {
        let bytes = write(data);
        assert_eq!(
            repo.native_tunnel_dependencies("fixture-tunnel"),
            TunnelDependencies::Unverified
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    assert_eq!(
        repo.native_tunnel_dependencies(""),
        TunnelDependencies::Unverified
    );
}
