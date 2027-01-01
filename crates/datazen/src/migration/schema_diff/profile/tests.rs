use super::*;
use crate::shared::clock::{Clock, FixedClock};

/// fixture 的时刻由固定时钟给定：测试不再随真实时间漂移，
/// 而时刻本身仍经平台时钟端口取（不新增第二处直接读系统时间）。
fn fixed_now() -> DateTime<Utc> {
    let stamped = FixedClock::at("2026-01-01T00:00:00Z").now();
    DateTime::parse_from_rfc3339(stamped.as_str())
        .expect("fixed clock emits RFC3339")
        .with_timezone(&Utc)
}

fn profile() -> SchemaDiffProfile {
    let now = fixed_now();
    SchemaDiffProfile {
        version: SchemaDiffProfile::CURRENT_VERSION,
        id: "profile-1".into(),
        name: "Production schema".into(),
        source_connection_id: "source".into(),
        target_connection_id: "target".into(),
        source_database: "app".into(),
        target_database: "app".into(),
        source_schema: Some("public".into()),
        target_schema: Some("public".into()),
        target_only_tables: vec![],
        tables: vec!["public.users".into()],
        source_objects: vec![],
        target_objects: vec![],
        allow_destructive: false,
        include_indexes: true,
        require_rollback: false,
        type_overrides: vec![],
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn rejects_unknown_fields_and_runtime_artifacts() {
    let mut value = serde_json::to_value(profile()).expect("profile serializes");
    value["dbSessionId"] = serde_json::json!("runtime-session");
    value["plan"] = serde_json::json!({"statements": []});
    assert!(serde_json::from_value::<SchemaDiffProfile>(value).is_err());

    let encoded = serde_json::to_string(&profile()).expect("profile serializes");
    assert!(!encoded.contains("dbSessionId"));
    assert!(!encoded.contains("plan"));
    assert!(!encoded.contains("ddl"));
    assert!(!encoded.contains("password"));
}

#[test]
fn validates_version_scope_and_table_selection() {
    let mut value = profile();
    value.version = 2;
    assert!(value.validate().is_err());
    value = profile();
    value.tables.clear();
    assert!(value.validate().is_err());
    value = profile();
    value.source_database.clear();
    assert!(value.validate().is_err());
    assert!(profile().validate().is_ok());
}

#[test]
fn accepts_target_only_tables_without_source_tables() {
    let mut value = profile();
    value.tables.clear();
    value.target_only_tables = vec!["public.archive".into()];
    assert!(value.validate().is_ok());
}

fn object(
    kind: &str,
    schema: Option<&str>,
    name: &str,
    signature: Option<&str>,
    target_schema: Option<&str>,
    target_name: Option<&str>,
) -> DatabaseObject {
    DatabaseObject {
        kind: kind.into(),
        schema: schema.map(str::to_owned),
        name: name.into(),
        signature: signature.map(str::to_owned),
        target_schema: target_schema.map(str::to_owned),
        target_name: target_name.map(str::to_owned),
    }
}

#[test]
fn accepts_object_only_profiles_and_rejects_duplicate_or_invalid_identities() {
    let mut value = profile();
    value.tables.clear();
    value.source_objects = vec![object(
        "function",
        Some("public"),
        "calculate_total",
        Some("integer, numeric"),
        None,
        None,
    )];
    assert!(value.validate().is_ok());

    value.source_objects.push(value.source_objects[0].clone());
    assert!(value.validate().is_err());

    value.source_objects = vec![object("table", Some("public"), "users", None, None, None)];
    assert!(value.validate().is_err());
    value.source_objects = vec![object("view", Some("public"), "  ", None, None, None)];
    assert!(value.validate().is_err());

    value.source_objects = vec![object("function", Some("public"), "f", None, None, None)];
    assert!(value.validate().is_err());
    value.source_objects = vec![object(
        "function",
        Some("public"),
        "f",
        Some("   "),
        None,
        None,
    )];
    assert!(value.validate().is_err());
    value.source_objects = vec![object("trigger", Some("public"), "trg", None, None, None)];
    assert!(value.validate().is_err());
}

#[test]
fn defaults_object_selections_for_older_profiles() {
    let mut value = serde_json::to_value(profile()).expect("profile serializes");
    value
        .as_object_mut()
        .expect("profile is an object")
        .remove("sourceObjects");
    value
        .as_object_mut()
        .expect("profile is an object")
        .remove("targetObjects");

    let decoded = serde_json::from_value::<SchemaDiffProfile>(value)
        .expect("legacy profile without object selections loads");
    assert!(decoded.source_objects.is_empty());
    assert!(decoded.target_objects.is_empty());
    assert!(decoded.validate().is_ok());
}

#[test]
fn round_trips_routine_signatures_and_trigger_targets() {
    let mut value = profile();
    value.source_objects = vec![object(
        "function",
        Some("public"),
        "calculate_total",
        Some("integer, numeric"),
        None,
        None,
    )];
    value.target_objects = vec![object(
        "trigger",
        Some("public"),
        "audit_orders",
        None,
        Some("public"),
        Some("orders"),
    )];

    let decoded = serde_json::from_str::<SchemaDiffProfile>(
        &serde_json::to_string(&value).expect("profile serializes"),
    )
    .expect("profile deserializes");
    assert_eq!(decoded, value);
    assert!(decoded.validate().is_ok());
}
