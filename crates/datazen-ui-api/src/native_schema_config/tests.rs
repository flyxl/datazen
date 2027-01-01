use super::*;

#[test]
fn old_and_object_aware_react_v2_configs_share_the_same_wire_format() {
    let old = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":["orders"],"allowDestructive":false}"#;
    let parsed = Config::parse(old).unwrap();
    assert!(parsed.source_objects.is_empty());
    assert!(parsed.include_indexes);
    assert!(!parsed.require_rollback);
    let current = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":[],"targetOnlyTables":[],"sourceObjects":[{"kind":"function","schema":"public","name":"bump","signature":"integer","targetSchema":null,"targetName":null}],"targetObjects":[],"allowDestructive":true,"includeIndexes":false,"requireRollback":true}"#;
    let parsed = Config::parse(current).unwrap();
    assert_eq!(
        parsed.source_objects[0].signature.as_deref(),
        Some("integer")
    );
    assert_eq!(
        serde_json::to_value(parsed).unwrap(),
        serde_json::from_str::<serde_json::Value>(current).unwrap()
    );
}

#[test]
fn multi_table_configs_round_trip_and_reject_overlapping_names() {
    let config = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":["a","b"],"targetOnlyTables":["archive"]}"#;
    let parsed = Config::parse(config).unwrap();
    assert_eq!(parsed.tables, ["a", "b"]);
    assert_eq!(parsed.target_only_tables, ["archive"]);
    assert_eq!(Config::parse(&config.replace("archive", "a")), Err(INVALID));
    let invalid = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","sourceObjects":[{"kind":"trigger","name":"dangling"}]}"#;
    assert_eq!(Config::parse(invalid), Err(INVALID));
    assert!(Config::parse(&config.replace("\"version\":2", "\"version\":1")).is_err());
}
