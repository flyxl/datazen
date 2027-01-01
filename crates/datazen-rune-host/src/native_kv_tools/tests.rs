use super::*;

fn emit(sink: &Messages, connection: &str, subscription: &str, payload: &str) {
    sink.emit(&DriverEvent {
        name: "redis-pubsub-message",
        payload: json!({
            "connectionId": connection,
            "subscriptionId": subscription,
            "ts": 1_700_000_000_000_u64,
            "channel": "news",
            "payload": payload,
        }),
    });
}

#[test]
fn pubsub_snapshots_scope_both_owners_and_keep_duplicate_observations() {
    let sink = Messages::default();
    emit(&sink, "a", "first", "same");
    emit(&sink, "b", "first", "wrong connection");
    emit(&sink, "a", "second", "wrong subscription");
    emit(&sink, "a", "first", "same");
    let capture = sink.0.lock().unwrap();
    let snapshot = capture.snapshot("a", "first");
    assert_eq!(snapshot.high_water, 4);
    assert_eq!(
        snapshot.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec![1, 4]
    );
    assert!(snapshot.rows.iter().all(|row| {
        row.channel == "news" && row.payload == "same" && row.timestamp_ms == 1_700_000_000_000
    }));
    assert_eq!(snapshot, capture.snapshot("a", "first"));
    assert!(!format!("{snapshot:?}").contains("news"));
}

#[test]
fn pubsub_cursor_survives_eviction_and_bounds_new_payloads() {
    let sink = Messages::default();
    emit(&sink, "a", "first", "old");
    for _ in 0..MAX_EVENTS {
        emit(&sink, "b", "second", "other");
    }
    let old = sink.0.lock().unwrap().snapshot("a", "first");
    assert!(old.rows.is_empty());
    assert_eq!(old.high_water, MAX_EVENTS as u64 + 1);

    emit(&sink, "a", "first", &"界".repeat(1300));
    let capture = sink.0.lock().unwrap();
    let latest = capture.snapshot("a", "first");
    assert_eq!(capture.events.len(), MAX_EVENTS);
    assert_eq!(latest.rows.len(), 1);
    assert_eq!(latest.rows[0].id, old.high_water + 1);
    assert_eq!(latest.rows[0].payload.chars().count(), 1024);
}

#[test]
fn console_projection_preserves_order_without_echoing_commands_or_errors() {
    let raw = json!({"results": [
        {"ok": true, "command": "GET raw-key", "value": "first"},
        {"ok": false, "command": "GET private-key", "error": "private ACL diagnostic"},
        {"ok": true, "command": "PING", "value": "last"}
    ]});
    let results = console_results(&raw, 3).unwrap();
    assert_eq!(
        results,
        vec![
            KvConsoleResult::Success {
                text: "first".into(),
                truncated: false
            },
            KvConsoleResult::ReadFailed,
            KvConsoleResult::Success {
                text: "last".into(),
                truncated: false
            },
        ]
    );
    let debug = format!("{results:?}");
    assert!(!debug.contains("first") && !debug.contains("private"));
}

#[test]
fn console_projection_rejects_shape_and_bounds_utf8_display() {
    let multibyte = format!("{}界", "a".repeat(CONSOLE_RESULT_BYTES - 1));
    let raw = json!({"results": [{"ok": true, "value": multibyte}]});
    assert_eq!(
        console_results(&raw, 1).unwrap(),
        vec![KvConsoleResult::Success {
            text: "a".repeat(CONSOLE_RESULT_BYTES - 1),
            truncated: true
        },]
    );
    let raw = json!({"results": [{"ok": true, "value": "a\u{0}b\nc"}]});
    assert_eq!(
        console_results(&raw, 1).unwrap(),
        vec![KvConsoleResult::Success {
            text: "a\u{fffd}b\nc".into(),
            truncated: false
        },]
    );
    assert!(console_results(&raw, 2).is_err());
    assert!(console_results(&json!({"results": [{"ok": true}]}), 1).is_err());
    assert!(console_results(&json!({"results": [{"ok": "true", "value": "x"}]}), 1).is_err());
    assert!(console_results(&json!({"results": []}), 0).is_err());
}
