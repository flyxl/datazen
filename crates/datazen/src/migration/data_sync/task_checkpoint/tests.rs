use super::*;
use chrono::TimeZone;

fn task() -> StoredSyncTask {
    StoredSyncTask {
        id: "task-1".into(),
        source_db_session_id: String::new(),
        target_db_session_id: String::new(),
        source_connection_id: "source".into(),
        target_connection_id: "target".into(),
        source_database: Some("app".into()),
        target_database: Some("app".into()),
        source_schema: None,
        target_schema: None,
        tables: vec!["users".into()],
        completed_tables: vec![],
        current_table: None,
        current_table_offset: 0,
        source_row_counts: HashMap::from([("users".to_string(), 10)]),
        strategy: "full".into(),
        status: "completed".into(),
        error_message: None,
        created_at: Utc.timestamp_opt(0, 0).single().expect("epoch"),
        updated_at: Utc.timestamp_opt(0, 0).single().expect("epoch"),
        resume_state: "unknown".into(),
    }
}

#[test]
fn wire_shape_is_camel_case_with_host_defaults() {
    let value = serde_json::to_value(task()).expect("serialize");
    // The wire the host IPC has always sent (camelCase, no session ids).
    assert_eq!(value["sourceConnectionId"], "source");
    assert_eq!(value["sourceRowCounts"]["users"], 10);
    assert_eq!(value["resumeState"], "unknown");
    assert!(value.get("sourceDbSessionId").is_none());
    assert!(value.get("targetDbSessionId").is_none());
    let back: StoredSyncTask = serde_json::from_value(value.clone()).expect("deserialize");
    assert_eq!(back, task());
}

#[test]
fn legacy_json_without_optionals_decodes_with_defaults() {
    let legacy = serde_json::json!({
        "id": "legacy",
        "sourceConnectionId": "s",
        "targetConnectionId": "t",
        "tables": ["a"],
        "completedTables": [],
        "createdAt": "1970-01-01T00:00:00Z",
        "updatedAt": "1970-01-01T00:00:00Z"
    });
    let task: StoredSyncTask = serde_json::from_value(legacy).expect("legacy decodes");
    assert_eq!(task.strategy, "unknown");
    assert_eq!(task.status, "interrupted");
    assert_eq!(task.resume_state, "unknown");
    assert_eq!(task.current_table_offset, 0);
    assert!(task.source_row_counts.is_empty());
}

#[test]
fn normalization_clears_runtime_sessions_and_unsafe_checkpoints() {
    let mut task = task();
    task.source_db_session_id = "session-9".into();
    task.target_db_session_id = "session-8".into();
    task.current_table_offset = 42;
    task.strategy = "continue".into();
    task.status = "running".into();
    assert!(task.normalize_legacy_state());
    assert!(task.source_db_session_id.is_empty());
    assert!(task.target_db_session_id.is_empty());
    assert_eq!(task.current_table_offset, 0);
    assert_eq!(task.strategy, "unknown");
    assert_eq!(task.status, "interrupted");
    assert!(task
        .error_message
        .as_deref()
        .unwrap_or_default()
        .contains("cannot be resumed safely"));
    // Idempotent: a second pass changes nothing.
    assert!(!task.normalize_legacy_state());
}
