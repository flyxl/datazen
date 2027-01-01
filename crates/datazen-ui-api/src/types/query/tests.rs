use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn counter_reads_both_wire_encodings_and_reemits_the_kernel_string() {
    // A bare JSON number (the hand-written/mock payloads)…
    let from_number: Counter = decode(serde_json::json!(7));
    assert_eq!(from_number, Counter(7));
    // …and the decimal string `platform-api` actually emits.
    let from_string: Counter = decode(serde_json::json!("18446744073709551615"));
    assert_eq!(from_string, Counter(u64::MAX));
    // The re-emission is the CM-01-safe decimal string, never a number.
    assert_eq!(
        encode(&from_string),
        serde_json::json!("18446744073709551615")
    );
    // A negative or non-decimal string is a contract violation, not a zero.
    assert!(serde_json::from_value::<Counter>(serde_json::json!("-3")).is_err());
    assert!(serde_json::from_value::<Counter>(serde_json::json!("12x")).is_err());
}

#[test]
fn transaction_state_and_confidence_keep_their_literals() {
    let states = [
        (TransactionState::None, "none"),
        (TransactionState::Active, "active"),
        (TransactionState::Aborted, "aborted"),
        (TransactionState::Unknown, "unknown"),
        (TransactionState::Unsupported, "unsupported"),
    ];
    for (value, literal) in states {
        assert_eq!(value.as_str(), literal);
        let parsed: TransactionState = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
    let confidences = [
        (SessionContextConfidence::Confirmed, "confirmed"),
        (SessionContextConfidence::Partial, "partial"),
        (SessionContextConfidence::Unknown, "unknown"),
    ];
    for (value, literal) in confidences {
        assert_eq!(value.as_str(), literal);
        let parsed: SessionContextConfidence = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
    let mappings = [
        (WritableMapping::Verified, "verified"),
        (WritableMapping::ReadOnly, "readOnly"),
    ];
    for (value, literal) in mappings {
        assert_eq!(value.as_str(), literal);
        let parsed: WritableMapping = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
    let completeness = [
        (ResultCompleteness::Pending, "pending"),
        (ResultCompleteness::Complete, "complete"),
        (ResultCompleteness::Truncated, "truncated"),
    ];
    for (value, literal) in completeness {
        assert_eq!(value.as_str(), literal);
        let parsed: ResultCompleteness = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
    }
}

#[test]
fn a_statement_result_round_trips_its_provenance_legs() {
    let context = SessionContext {
        namespace: NamespaceTarget {
            database: Some("app".into()),
            catalog: None,
            schema: Some("public".into()),
            path: vec!["public".into()],
        },
        search_path: None,
        effective_identity: None,
        transaction_state: TransactionState::None,
        autocommit: None,
        confidence: SessionContextConfidence::Confirmed,
    };
    let statement = StatementResult {
        source: Some(StatementResultSource {
            execution_id: "exec-1".into(),
            statement_index: 0,
            context: context.clone(),
            relation: None,
            writable_mapping: WritableMapping::Verified,
        }),
        runtime_binding: None,
        provenance: Some(ResultProvenance {
            organization_id: "org".into(),
            principal_id: "user".into(),
            connection_id: "c1".into(),
            config_revision: Counter(4),
            context_before: context.clone(),
            context_after: context,
            requested_target: ExecutionTarget {
                connection_id: "c1".into(),
                namespace: NamespaceTarget {
                    database: Some("app".into()),
                    catalog: None,
                    schema: None,
                    path: Vec::new(),
                },
                object: Some(ObjectTarget {
                    kind: "table".into(),
                    name: "users".into(),
                    signature: None,
                }),
            },
            capability_snapshot: CapabilitySnapshot {
                driver_id: "postgres".into(),
                driver_version: "16.2".into(),
                protocol_version: 1,
                capability_revision: Counter(0),
                confirmed: BTreeMap::new(),
            },
            executed_at: 1_732_600_000_000,
        }),
        sql: "SELECT 1".into(),
        columns: vec![ColumnInfo {
            name: "?column?".into(),
            data_type: "integer".into(),
            nullable: false,
        }],
        rows: vec![vec![Some(serde_json::json!(1))]],
        rows_affected: None,
        execution_time_ms: 12,
        truncated: None,
        pinned: None,
    };
    let wire = encode(&statement);
    // `?: T | null` legs keep explicit nulls; plain `?:` legs stay absent.
    assert_eq!(wire["runtimeBinding"], serde_json::Value::Null);
    assert!(wire.get("rowsAffected").is_none());
    assert_eq!(wire["source"]["writableMapping"], "verified");
    // The counter leg re-emits as the decimal string the kernel emits.
    assert_eq!(wire["provenance"]["configRevision"], "4");
    assert_eq!(wire["provenance"]["executedAt"], 1_732_600_000_000i64);
    let back: StatementResult = decode(wire);
    assert_eq!(back, statement);
}

#[test]
fn multi_query_result_round_trips() {
    let multi = MultiQueryResult {
        results: vec![
            StatementResult {
                source: None,
                runtime_binding: None,
                provenance: None,
                sql: "SELECT 1".into(),
                columns: Vec::new(),
                rows: Vec::new(),
                rows_affected: None,
                execution_time_ms: 3,
                truncated: None,
                pinned: None,
            },
            StatementResult {
                source: None,
                runtime_binding: None,
                provenance: None,
                sql: "UPDATE t SET x = 1".into(),
                columns: Vec::new(),
                rows: Vec::new(),
                rows_affected: Some(5),
                execution_time_ms: 9,
                truncated: None,
                pinned: None,
            },
        ],
        total_time_ms: 12,
    };
    let wire = encode(&multi);
    assert_eq!(wire["results"][1]["rowsAffected"], 5);
    let back: MultiQueryResult = decode(wire);
    assert_eq!(back, multi);
}

#[test]
fn the_stream_events_tag_their_variants_on_the_wire() {
    let events = vec![
        encode(&QueryStreamEvent::ExecutionStarted {
            execution_id: "e1".into(),
        }),
        encode(&QueryStreamEvent::PublishedArtifacts {
            artifacts: QueryResultArtifacts {
                execution_id: "e1".into(),
                artifact_ids: vec!["a1".into()],
                result_completeness: ResultCompleteness::Complete,
            },
        }),
        encode(&QueryStreamEvent::StatementStart {
            index: 0,
            sql: "SELECT 1".into(),
            columns: Vec::new(),
        }),
        encode(&QueryStreamEvent::Rows {
            index: 0,
            rows: vec![vec![Some(serde_json::json!("v")), None]],
        }),
        encode(&QueryStreamEvent::StatementSnapshot {
            index: 0,
            result: StatementResult {
                source: None,
                runtime_binding: None,
                provenance: None,
                sql: "SELECT 1".into(),
                columns: Vec::new(),
                rows: Vec::new(),
                rows_affected: None,
                execution_time_ms: 1,
                truncated: None,
                pinned: None,
            },
        }),
        encode(&QueryStreamEvent::StatementEnd {
            index: 0,
            rows_affected: None,
            execution_time_ms: 1,
            truncated: false,
        }),
        encode(&QueryStreamEvent::Done { total_time_ms: 2 }),
    ];
    assert_eq!(events[0]["type"], "executionStarted");
    assert_eq!(events[1]["type"], "publishedArtifacts");
    assert_eq!(events[1]["artifacts"]["resultCompleteness"], "complete");
    assert_eq!(events[2]["type"], "statementStart");
    assert_eq!(events[3]["type"], "rows");
    assert_eq!(events[4]["type"], "statementSnapshot");
    assert_eq!(events[5]["type"], "statementEnd");
    // `rowsAffected?: number` inside the variant stays absent.
    assert!(events[5].get("rowsAffected").is_none());
    assert_eq!(events[6]["type"], "done");
    // Every event decodes back through the tagged union.
    for wire in events {
        let _: QueryStreamEvent = decode(wire);
    }
}
