use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

#[test]
fn memory_scope_kinds_keep_the_react_literals() {
    let table = [
        (AiMemoryScopeKind::Org, "org"),
        (AiMemoryScopeKind::Organization, "organization"),
        (AiMemoryScopeKind::User, "user"),
        (AiMemoryScopeKind::Connection, "connection"),
        (AiMemoryScopeKind::Database, "database"),
        (AiMemoryScopeKind::Schema, "schema"),
        (AiMemoryScopeKind::Table, "table"),
        (AiMemoryScopeKind::Column, "column"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemoryScopeKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn memory_kinds_keep_the_react_literals() {
    let table = [
        (AiMemoryKind::Preference, "preference"),
        (AiMemoryKind::Glossary, "glossary"),
        (AiMemoryKind::Relationship, "relationship"),
        (AiMemoryKind::Pattern, "pattern"),
        (AiMemoryKind::Correction, "correction"),
        (AiMemoryKind::Environment, "environment"),
        (AiMemoryKind::Negative, "negative"),
        (AiMemoryKind::SchemaNote, "schema_note"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemoryKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn memory_statuses_keep_the_react_literals() {
    let table = [
        (AiMemoryStatus::Candidate, "candidate"),
        (AiMemoryStatus::Active, "active"),
        (AiMemoryStatus::Rejected, "rejected"),
        (AiMemoryStatus::Archived, "archived"),
        (AiMemoryStatus::Stale, "stale"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemoryStatus = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn memory_sensitivities_and_sources_keep_the_react_literals() {
    let sensitivities = [
        (AiMemorySensitivity::Normal, "normal"),
        (AiMemorySensitivity::Internal, "internal"),
        (AiMemorySensitivity::Secret, "secret"),
    ];
    for (value, literal) in sensitivities {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemorySensitivity = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
    let sources = [
        (AiMemorySource::Explicit, "explicit"),
        (AiMemorySource::Correction, "correction"),
        (AiMemorySource::Usage, "usage"),
        (AiMemorySource::Feedback, "feedback"),
        (AiMemorySource::SchemaNote, "schema_note"),
        (AiMemorySource::Import, "import"),
        (AiMemorySource::Org, "org"),
    ];
    for (value, literal) in sources {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemorySource = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
}

#[test]
fn cloud_policies_keep_the_react_literals_and_default() {
    let table = [
        (AiMemoryCloudPolicy::NormalOnly, "normal_only"),
        (AiMemoryCloudPolicy::AllowInternal, "allow_internal"),
        (AiMemoryCloudPolicy::DisableCloud, "disable_cloud"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemoryCloudPolicy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
    // defaultAiMemorySettings pins cloudPolicy: 'normal_only'.
    assert_eq!(
        AiMemoryCloudPolicy::default(),
        AiMemoryCloudPolicy::NormalOnly
    );
    assert_eq!(DEFAULT_AI_MEMORY_SETTINGS.enabled, false);
    assert_eq!(DEFAULT_AI_MEMORY_SETTINGS.auto_learn, false);
    assert_eq!(DEFAULT_AI_MEMORY_SETTINGS.privacy_acknowledged, false);
    assert_eq!(
        serde_json::to_value(DEFAULT_AI_MEMORY_SETTINGS.clone()).ok(),
        Some(serde_json::json!({
            "enabled": false,
            "autoLearn": false,
            "cloudPolicy": "normal_only",
            "privacyAcknowledged": false
        }))
    );
    assert_eq!(AiMemorySettings::default(), DEFAULT_AI_MEMORY_SETTINGS);
}

/// The entry round-trips with required-but-nullable keys kept present
/// (explicit `null` in, explicit `null` out) and the one optional key
/// (`conflict`) omitted.
#[test]
fn a_memory_entry_round_trips_its_null_shape_exactly() {
    let wire = serde_json::json!({
        "id": "mem-1",
        "scopeType": "user",
        "scopeId": "u-1",
        "connectionId": null,
        "databaseName": "shop",
        "schemaName": null,
        "tableName": "orders",
        "columnName": null,
        "kind": "preference",
        "subject": "prefer lowercase identifiers",
        "content": "Always writes lowercase.",
        "structuredJson": null,
        "source": "explicit",
        "sourceRef": "note-7",
        "confidence": 0.9,
        "sensitivity": "normal",
        "status": "active",
        "pinned": true,
        "useCount": 3,
        "lastUsedAt": null,
        "expiresAt": "2027-01-01T00:00:00Z",
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-02T00:00:00Z"
    });
    let entry: AiMemoryEntry = decode(wire.clone());
    assert_eq!(entry.scope_type, AiMemoryScopeKind::User);
    assert_eq!(entry.kind, AiMemoryKind::Preference);
    assert_eq!(entry.source, AiMemorySource::Explicit);
    assert_eq!(entry.status, AiMemoryStatus::Active);
    assert_eq!(entry.sensitivity, AiMemorySensitivity::Normal);
    assert_eq!(entry.connection_id, None);
    assert_eq!(entry.database_name.as_deref(), Some("shop"));
    assert_eq!(entry.structured_json, None);
    assert_eq!(entry.conflict, None);
    assert_eq!(entry.use_count, 3);
    assert_eq!(serde_json::to_value(&entry).ok(), Some(wire));

    // Read-side tolerance: serde's implicit Option default also accepts
    // an entry that omits a required-but-nullable key (reads as `None`);
    // the write side is what keeps the keys present as nulls.
    let incomplete = serde_json::json!({
        "id": "mem-1",
        "scopeType": "user",
        "scopeId": "u-1",
        "kind": "preference",
        "subject": "s",
        "content": "c",
        "source": "explicit",
        "confidence": 0.5,
        "sensitivity": "normal",
        "status": "active",
        "pinned": false,
        "useCount": 0,
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:00Z"
    });
    let entry: AiMemoryEntry = decode(incomplete);
    assert_eq!(entry.connection_id, None);
    let back = serde_json::to_value(&entry).ok();
    assert_eq!(
        back.as_ref()
            .and_then(|wire| wire.get("connectionId").cloned()),
        Some(serde_json::Value::Null)
    );
}

#[test]
fn a_page_and_stats_round_trip() {
    let wire = serde_json::json!({
        "entries": [],
        "total": 12,
        "limit": 20,
        "offset": 0
    });
    let page: AiMemoryPage = decode(wire.clone());
    assert_eq!(page.total, 12);
    assert_eq!(serde_json::to_value(&page).ok(), Some(wire));

    let wire = serde_json::json!({
        "total": 5,
        "byStatus": { "active": 3, "candidate": 2 },
        "byKind": { "preference": 5 },
        "byScope": { "user": 5 }
    });
    let stats: AiMemoryStats = decode(wire.clone());
    assert_eq!(stats.total, 5);
    assert_eq!(stats.by_status.get("active"), Some(&3));
    assert_eq!(stats.by_kind.get("preference"), Some(&5));
    assert_eq!(stats.by_scope.get("user"), Some(&5));
    assert_eq!(serde_json::to_value(&stats).ok(), Some(wire));
}

/// The create/update/list inputs omit absent keys rather than writing
/// nulls — React's `?:` optionality.
#[test]
fn memory_inputs_round_trip_their_optionality() {
    let wire = serde_json::json!({
        "scopeType": "table",
        "kind": "schema_note",
        "subject": "orders",
        "content": "partitioned by month"
    });
    let create: AiMemoryCreateInput = decode(wire.clone());
    assert_eq!(create.scope_type, AiMemoryScopeKind::Table);
    assert_eq!(create.kind, AiMemoryKind::SchemaNote);
    assert_eq!(create.status, None);
    assert_eq!(create.confidence, None);
    assert_eq!(serde_json::to_value(&create).ok(), Some(wire));

    let update: AiMemoryUpdateInput = decode(serde_json::json!({
        "status": "archived",
        "pinned": false
    }));
    assert_eq!(update.status, Some(AiMemoryStatus::Archived));
    assert_eq!(update.subject, None);
    let update_wire = serde_json::to_value(&update).ok();
    assert_eq!(
        update_wire.and_then(|wire| wire.get("subject").cloned()),
        None
    );

    let params: AiMemoryListParams = decode(serde_json::json!({
        "status": "active",
        "limit": 50
    }));
    assert_eq!(params.status, Some(AiMemoryStatus::Active));
    assert_eq!(params.limit, Some(50));
    assert_eq!(params.offset, None);

    let stale: AiMemoryStaleInput =
        decode(serde_json::json!({ "connectionId": "c1", "database": "shop" }));
    assert_eq!(stale.connection_id.as_deref(), Some("c1"));
    assert_eq!(stale.schema, None);

    let extraction: AiMemoryExtractionInput = decode(serde_json::json!({
        "sql": "select 1",
        "history": [{ "sql": "select 1", "observedAt": "2026-01-01T00:00:00Z" }],
        "windowDays": 30,
        "minOccurrences": 2
    }));
    assert_eq!(extraction.history.as_ref().map(Vec::len), Some(1));
    assert_eq!(extraction.window_days, Some(30));

    let correction: AiMemoryCorrectionInput =
        decode(serde_json::json!({ "originalSql": "a", "newSql": "b" }));
    assert_eq!(correction.database, None);
    assert_eq!(correction.original_sql, "a");
}

/// The chat-facing citation reference round-trips (its `kind`/`scope`
/// stay strings, like the React interface).
#[test]
fn a_memory_reference_round_trips_as_strings() {
    let wire = serde_json::json!({
        "reference": "M1",
        "id": "mem-1",
        "subject": "prefer lowercase",
        "kind": "preference",
        "scope": "user",
        "score": 0.42
    });
    let reference: AiMemoryReference = decode(wire.clone());
    assert_eq!(reference.reference, "M1");
    assert_eq!(reference.kind, "preference");
    assert_eq!(reference.score, 0.42);
    assert_eq!(serde_json::to_value(&reference).ok(), Some(wire));
}
