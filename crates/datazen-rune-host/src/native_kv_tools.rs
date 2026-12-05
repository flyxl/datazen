//! Typed Redis tool jobs and session-owned stream lifetimes.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverEvent, DriverEventSink};
use datazen_ui_api::native_kv::{KvConsoleResult, KvOverview, KvPubSubMessage, KvPubSubSnapshot, KvTool};
use serde_json::{json, Value};

use super::{call, KvSessionState, LiveSession};

#[path = "native_kv_archive.rs"]
mod archive;
#[path = "native_kv_overview.rs"]
mod overview;

const MAX_EVENTS: usize = 100;

struct Captured {
    connection: String,
    subscription: String,
    message: KvPubSubMessage,
}

#[derive(Default)]
struct Capture {
    high_water: u64,
    events: VecDeque<Captured>,
}

impl Capture {
    fn snapshot(&self, connection: &str, subscription: &str) -> KvPubSubSnapshot {
        let rows = self
            .events
            .iter()
            .filter(|event| event.connection == connection && event.subscription == subscription)
            .map(|event| event.message.clone())
            .collect();
        KvPubSubSnapshot { rows, high_water: self.high_water }
    }
}

#[derive(Default)]
struct Messages(Mutex<Capture>);

impl DriverEventSink for Messages {
    fn emit(&self, event: &DriverEvent) {
        if event.name != "redis-pubsub-message" {
            return;
        }
        let p = &event.payload;
        let (Some(connection), Some(subscription), Some(timestamp_ms)) = (
            p["connectionId"].as_str(),
            p["subscriptionId"].as_str(),
            p["ts"].as_u64(),
        ) else { return };
        if let Ok(mut capture) = self.0.try_lock() {
            let Some(id) = capture.high_water.checked_add(1) else { return };
            let limit = |key: &str| {
                p[key].as_str().unwrap_or("").chars().take(1024).collect::<String>()
            };
            if capture.events.len() == MAX_EVENTS {
                capture.events.pop_front();
            }
            capture.high_water = id;
            capture.events.push_back(Captured {
                connection: connection.into(),
                subscription: subscription.into(),
                message: KvPubSubMessage { id, timestamp_ms, channel: limit("channel"), payload: limit("payload") },
            });
        }
    }
}

pub(super) fn pubsub_snapshot(
    connection: &str,
    subscription: &str,
) -> Result<KvPubSubSnapshot, String> {
    let capture = messages().0.lock().map_err(|_| "Redis messages are unavailable.")?;
    Ok(capture.snapshot(connection, subscription))
}

fn messages() -> &'static Arc<Messages> {
    static SINK: OnceLock<Arc<Messages>> = OnceLock::new();
    SINK.get_or_init(|| {
        let sink = Arc::new(Messages::default());
        for outlet in datazen_driver_api::iter_event_outlets() {
            if outlet.outlet_id() == "redis-pubsub" {
                outlet.install(sink.clone());
            }
        }
        sink
    })
}

fn target(
    live: &Arc<Mutex<LiveSession>>,
) -> Result<std::sync::MutexGuard<'_, LiveSession>, String> {
    live.lock()
        .map_err(|_| "The Redis session is unavailable.".into())
}

pub(super) fn json_output(value: &Value) -> String {
    let all = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    let mut chars = all.chars();
    let mut preview: String = chars.by_ref().take(8192).collect();
    if chars.next().is_some() {
        preview.push_str("\n… [output truncated]");
    }
    preview
}

fn read_console(command: &str) -> Result<&str, String> {
    let command = command.trim();
    if command.len() > 4096 || command.chars().any(char::is_control) {
        return Err("Enter one Redis command, at most 4096 bytes.".into());
    }
    let verb = command
        .split_ascii_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    // Unknown commands are denied, not assumed safe by a display classifier.
    if !datazen_ui_api::native_kv::REDIS_CONSOLE_READ_COMMANDS.contains(&verb.as_str()) {
        return Err(
            "This console accepts read-only commands such as PING, GET, TYPE, TTL and HGET.".into(),
        );
    }
    Ok(command)
}

fn console_batch(commands: &[String]) -> Result<String, String> {
    if commands.is_empty() || commands.len() > CONSOLE_MAX_BATCH {
        return Err("Queue one to eight read-only commands.".into());
    }
    let commands: Vec<_> = commands
        .iter()
        .map(|cmd| read_console(cmd))
        .collect::<Result<_, _>>()?;
    let batch = commands.join("\n");
    if batch.len() > 8192 {
        return Err("The queued commands exceed 8 KiB.".into());
    }
    Ok(batch)
}

const CONSOLE_RESULT_BYTES: usize = 2048;
const CONSOLE_MAX_BATCH: usize = 8;
const CONSOLE_INVALID_REPLY: &str = "Redis returned an invalid Console response.";

fn console_results(data: &Value, expected: usize) -> Result<Vec<KvConsoleResult>, String> {
    let rows = data["results"]
        .as_array()
        .filter(|rows| (1..=CONSOLE_MAX_BATCH).contains(&expected) && rows.len() == expected)
        .ok_or(CONSOLE_INVALID_REPLY)?;
    rows.iter()
        .map(|row| match row["ok"].as_bool() {
            Some(false) => Ok(KvConsoleResult::ReadFailed),
            Some(true) => {
                let value = row["value"].as_str().ok_or(CONSOLE_INVALID_REPLY)?;
                let mut text = String::with_capacity(value.len().min(CONSOLE_RESULT_BYTES));
                let mut truncated = false;
                for ch in value.chars() {
                    let ch = if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') {
                        '\u{fffd}'
                    } else { ch };
                    if text.len() + ch.len_utf8() > CONSOLE_RESULT_BYTES {
                        truncated = true;
                        break;
                    }
                    text.push(ch);
                }
                Ok(KvConsoleResult::Success { text, truncated })
            }
            None => Err(CONSOLE_INVALID_REPLY.into()),
        })
        .collect()
}

pub(super) async fn run_console(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    op: &KvTool,
) -> Result<Vec<KvConsoleResult>, String> {
    let (commands, count) = match op {
        KvTool::Console(text) => (read_console(text)?.to_owned(), 1),
        KvTool::ConsoleBatch(commands) => (console_batch(commands)?, commands.len()),
        _ => return Err("Invalid Console request.".into()),
    };
    let data = call(driver, handle, "exec", json!({"dbIndex": db, "commands": commands})).await?;
    console_results(&data, count)
}

pub(super) async fn stop_owned(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    state: KvSessionState,
) {
    if let Some(task) = state.search.map(|s| s.into_task()) {
        let _ = call(driver, handle, "scan_abort", json!({"taskId":task})).await;
    }
    if let Some(id) = state.subscription {
        let _ = call(
            driver,
            handle,
            "pubsub_unsubscribe",
            json!({"subscriptionId": id}),
        )
        .await;
    }
    if let Some(id) = state.monitor {
        let _ = call(driver, handle, "monitor_stop", json!({"monitorId": id})).await;
    }
}

pub(super) async fn run_overview(
    driver: &dyn DatabaseDriver, handle: &ConnectionHandle, cluster: bool,
) -> Result<KvOverview, String> {
    overview::overview(driver, handle, cluster).await
}

pub(super) async fn run(
    live: &Arc<Mutex<LiveSession>>,
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    writable: bool,
    cluster: bool,
    connection: &str,
    op: &KvTool,
) -> Result<String, String> {
    let (command, args) = match op {
        KvTool::Console(_) | KvTool::ConsoleBatch(_) => {
            return Err("Redis Console requires the typed result route.".into())
        }
        KvTool::Overview => return run_overview(driver, handle, cluster).await.map(|report| report.summary),
        KvTool::MemorySample => ("memory_sample", json!({"dbIndex":db,"limit":32})),
        KvTool::Info => ("info", json!({})),
        KvTool::SlowLog => ("slowlog_get", json!({"count": 16})),
        KvTool::ClusterNodes => ("cluster_nodes", json!({})),
        KvTool::KeyProperties(key) => ("key_object_info", json!({"dbIndex":db,"key":key})),
        KvTool::DecodeString { key, codec } => {
            let frame = call(
                driver,
                handle,
                "get_key_raw",
                json!({"dbIndex":db,"key":key}),
            )
            .await?;
            if frame["keyType"] != "string" || frame["truncated"] == true {
                return Err("Decode requires a complete Redis String.".into());
            }
            let raw = frame["rawB64"]
                .as_str()
                .filter(|raw| raw.len() <= 5464)
                .ok_or("Native decoding accepts raw values up to 4 KiB.")?;
            ("decode_value", json!({"codec":codec.token(),"data":raw}))
        }
        KvTool::StreamGroups(key) => ("xinfo_groups", json!({"dbIndex":db,"key":key})),
        KvTool::StreamConsumers { key, group } => {
            require_stream_group(key, group)?;
            (
                "xinfo_consumers",
                json!({"dbIndex":db,"key":key,"group":group}),
            )
        }
        KvTool::StreamPending { key, group } => {
            require_stream_group(key, group)?;
            (
                "xpending",
                json!({"dbIndex":db,"key":key,"group":group,"count":32}),
            )
        }
        KvTool::StreamCreateGroup { key, group } => {
            require_writable(writable, key)?;
            require_stream_group(key, group)?;
            let result = call(
                driver,
                handle,
                "xgroup_create",
                json!({"dbIndex":db,"key":key,"group":group,"existingStreamOnly":true}),
            )
            .await?;
            return applied(
                &result,
                "Consumer group created from the first entry.",
                "The group exists or the Stream changed.",
            );
        }
        KvTool::StreamAck { key, group, entry } => {
            require_writable(writable, key)?;
            require_stream_group(key, group)?;
            let (ms, sequence) = entry
                .split_once('-')
                .ok_or("Enter the exact pending ID (milliseconds-sequence).")?;
            if ![ms, sequence].iter().all(|part| {
                !part.is_empty()
                    && part.bytes().all(|b| b.is_ascii_digit())
                    && part.parse::<u64>().is_ok()
            }) {
                return Err("Enter the exact pending ID (milliseconds-sequence).".into());
            }
            let result = call(
                driver,
                handle,
                "xack",
                json!({"dbIndex":db,"key":key,"group":group,"ids":[entry]}),
            )
            .await?;
            return if result.as_u64() == Some(1) {
                Ok("Acknowledged one pending Stream entry.".into())
            } else {
                Err("Redis did not acknowledge a pending entry for that ID.".into())
            };
        }
        KvTool::SearchStart { .. } | KvTool::SearchNext | KvTool::SearchStop =>
            return Err("Redis value search needs the owned search route.".into()),

        KvTool::MonitorStart => {
            if target(live)?.kv_state.monitor.is_some() {
                return Err("Monitor is already running.".into());
            }
            let response = call(
                driver,
                handle,
                "monitor_start",
                json!({"bufferSize": MAX_EVENTS}),
            )
            .await?;
            let id = response["monitorId"]
                .as_str()
                .ok_or("Redis did not confirm monitor start.")?;
            target(live)?.kv_state.monitor = Some(id.into());
            return Ok("Monitor started. Use Read monitor to refresh.".into());
        }
        KvTool::MonitorRead => {
            let id = target(live)?
                .kv_state
                .monitor
                .clone()
                .ok_or("Start monitoring first.")?;
            ("monitor_get_buffer", json!({"monitorId": id}))
        }
        KvTool::MonitorStop => {
            let id = target(live)?
                .kv_state
                .monitor
                .clone()
                .ok_or("No monitor is running.")?;
            call(driver, handle, "monitor_stop", json!({"monitorId": id})).await?;
            target(live)?.kv_state.monitor = None;
            return Ok("Monitor stopped.".into());
        }
        KvTool::Subscribe { channels, patterns } => {
            let names = |text: &str| -> Vec<String> {
                text.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            let channels = names(&channels);
            let patterns = names(&patterns);
            let count = channels.len() + patterns.len();
            if count == 0 || count > 8 || channels.iter().chain(&patterns).any(|s| s.len() > 256) {
                return Err(
                    "Enter one to eight comma-separated channels or patterns, each at most 256 bytes."
                        .into(),
                );
            }
            if target(live)?.kv_state.subscription.is_some() {
                return Err("Unsubscribe before changing channels.".into());
            }
            let _ = messages();
            let data = call(
                driver,
                handle,
                "pubsub_subscribe",
                json!({"channels": channels, "patterns": patterns}),
            )
            .await?;
            let id = data
                .as_str()
                .ok_or("Redis did not confirm the subscription.")?;
            target(live)?.kv_state.subscription = Some(id.into());
            return Ok("Subscribed.".into());
        }
        KvTool::Messages => {
            let id = target(live)?
                .kv_state
                .subscription
                .clone()
                .ok_or("Subscribe first.")?;
            let rows: Vec<Value> = pubsub_snapshot(connection, &id)?
                .rows.into_iter()
                .map(|row| json!({
                    "connectionId": connection,
                    "subscriptionId": id,
                    "channel": row.channel,
                    "payload": row.payload,
                }))
                .collect();
            return Ok(json_output(&json!(rows)));
        }
        KvTool::Unsubscribe => {
            let id = target(live)?
                .kv_state
                .subscription
                .clone()
                .ok_or("No subscription is active.")?;
            call(
                driver,
                handle,
                "pubsub_unsubscribe",
                json!({"subscriptionId": id}),
            )
            .await?;
            target(live)?.kv_state.subscription = None;
            return Ok("Unsubscribed.".into());
        }
        KvTool::Export { keys, path } => {
            return archive::export(driver, handle, db, keys, path).await
        }
        KvTool::Import { path } => {
            if !writable {
                return Err("This Redis connection is read only.".into());
            }
            return archive::import(driver, handle, db, path).await;
        }
        KvTool::CreateTypedKey { .. } => {
            return Err("Typed key creation requires the active Redis database route.".into());
        }
        KvTool::CreateString { key, value } => {
            require_writable(writable, key)?;
            if value.len() > 4096 {
                return Err("String value is too large.".into());
            }
            let data = call(
                driver,
                handle,
                "set_string",
                json!({"dbIndex":db,"key":key,"value":value,"createOnly":true}),
            )
            .await?;
            return applied(
                &data,
                "Key created.",
                "A key with that name already exists.",
            );
        }
        KvTool::RenameKey {
            key,
            target: new_key,
        } => {
            require_writable(writable, key)?;
            require_writable(writable, new_key)?;
            if key == new_key {
                return Err("Choose a different key name.".into());
            }
            let data = call(
                driver,
                handle,
                "rename",
                json!({"dbIndex":db,"key":key,"newKey":new_key,"noOverwrite":true}),
            )
            .await?;
            return applied(&data, "Key renamed.", "The target key already exists.");
        }
        KvTool::DeleteMarked { keys, confirmation } => {
            let count = keys.len();
            if !(2..=128).contains(&count) || confirmation != &format!("DELETE {count}") {
                return Err(
                    "Type the displayed DELETE followed by the exact number of marked keys.".into(),
                );
            }
            let mut unique = std::collections::HashSet::new();
            for key in keys {
                require_writable(writable, key)?;
                if !unique.insert(key) {
                    return Err("Review the marked list before deleting: duplicate key.".into());
                }
            }
            let (mut removed, mut retained) = (0, 0);
            for key in keys {
                // One exact key per operation also works across Cluster slots.
                match call(
                    driver,
                    handle,
                    "delete_keys",
                    json!({"dbIndex":db,"keys":[key]}),
                )
                .await
                {
                    Ok(data) if data.as_u64() == Some(1) => removed += 1,
                    Ok(data) if data.as_u64() == Some(0) => (),
                    _ => retained += 1,
                }
            }
            return Ok(format!("Deleted {removed} of {count} marked keys; {retained} requests did not confirm deletion."));
        }
        KvTool::DeleteKey { key, confirmation } => {
            require_writable(writable, key)?;
            if key != confirmation {
                return Err("Type the exact selected key name to delete it.".into());
            }
            let data = call(
                driver,
                handle,
                "delete_keys",
                json!({"dbIndex":db,"keys":[key]}),
            )
            .await?;
            return if data.as_u64() == Some(1) {
                Ok("Key deleted.".into())
            } else {
                Err("Redis did not delete the selected key.".into())
            };
        }
        KvTool::Publish { channel, message } => {
            if !writable {
                return Err("This Redis connection is read only.".into());
            }
            let channel = channel.trim();
            if channel.is_empty() || channel.len() > 256 || message.len() > 4096 {
                return Err("Enter a channel and a message no larger than 4096 bytes.".into());
            }
            (
                "pubsub_publish",
                json!({"channel": channel, "message": message}),
            )
        }
    };
    let data = call(driver, handle, command, args).await?;
    Ok(json_output(&data))
}

fn require_stream_group(key: &str, group: &str) -> Result<(), String> {
    if key.is_empty()
        || key.trim() != key
        || group.is_empty()
        || group.trim() != group
        || group.len() > 256
        || group.chars().any(char::is_control)
    {
        return Err("Enter the exact Stream and group without surrounding whitespace (group at most 256 bytes).".into());
    }
    Ok(())
}

fn require_writable(writable: bool, key: &str) -> Result<(), String> {
    if !writable {
        return Err("This Redis connection is read only.".into());
    }
    if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_control) {
        return Err(
            "Enter a key name between 1 and 1024 bytes, without control characters.".into(),
        );
    }
    Ok(())
}

fn applied(data: &Value, success: &str, conflict: &str) -> Result<String, String> {
    match data["applied"].as_bool() {
        Some(true) => Ok(success.into()),
        Some(false) => Err(conflict.into()),
        None => Err("Redis did not confirm the operation.".into()),
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(snapshot.rows.iter().map(|row| row.id).collect::<Vec<_>>(), vec![1, 4]);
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
        assert_eq!(results, vec![
            KvConsoleResult::Success { text: "first".into(), truncated: false },
            KvConsoleResult::ReadFailed,
            KvConsoleResult::Success { text: "last".into(), truncated: false },
        ]);
        let debug = format!("{results:?}");
        assert!(!debug.contains("first") && !debug.contains("private"));
    }

    #[test]
    fn console_projection_rejects_shape_and_bounds_utf8_display() {
        let multibyte = format!("{}界", "a".repeat(CONSOLE_RESULT_BYTES - 1));
        let raw = json!({"results": [{"ok": true, "value": multibyte}]});
        assert_eq!(console_results(&raw, 1).unwrap(), vec![
            KvConsoleResult::Success { text: "a".repeat(CONSOLE_RESULT_BYTES - 1), truncated: true },
        ]);
        let raw = json!({"results": [{"ok": true, "value": "a\u{0}b\nc"}]});
        assert_eq!(console_results(&raw, 1).unwrap(), vec![
            KvConsoleResult::Success { text: "a\u{fffd}b\nc".into(), truncated: false },
        ]);
        assert!(console_results(&raw, 2).is_err());
        assert!(console_results(&json!({"results": [{"ok": true}]}), 1).is_err());
        assert!(console_results(&json!({"results": [{"ok": "true", "value": "x"}]}), 1).is_err());
        assert!(console_results(&json!({"results": []}), 0).is_err());
    }

    #[test]
    fn console_batches_are_validated_before_dispatch() {
        assert_eq!(
            console_batch(&["PING".into(), "GET k".into()]).unwrap(),
            "PING\nGET k"
        );
        assert!(console_batch(&["PING".into(), "SET k value".into()]).is_err());
        assert!(console_batch(&[]).is_err());
        assert!(console_batch(&vec!["PING".into(); 9]).is_err());
    }

    #[test]
    fn console_fails_closed_for_unknown_commands_and_multiple_lines() {
        assert!(read_console("GET test").is_ok());
        for text in [
            "EVAL x",
            "UNLINK test",
            "FLUSHALL",
            "GET key\nSET key value",
            "",
        ] {
            assert!(read_console(text).is_err(), "{text}");
        }
    }
}
