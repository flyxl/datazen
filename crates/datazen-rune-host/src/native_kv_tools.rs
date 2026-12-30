//! Typed key-value tool jobs and session-owned stream lifetimes.

use super::ENGINE;
use datazen_driver_bundle::key_value::{archive, console, inspection, replies, requests as kv};
use std::{
    collections::VecDeque,
    fs::File,
    io::Write,
    sync::{Arc, Mutex, OnceLock},
};

use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverEvent, DriverEventSink};
use datazen_ui_api::native_kv::{
    KvConsoleResult, KvOverview, KvOverviewMemory, KvPubSubMessage, KvPubSubSnapshot, KvTool,
};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

use super::{call, KvSessionState, LiveSession};

#[path = "native_kv_overview_big_keys.rs"]
mod overview_big_keys;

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

#[cfg(test)]
impl Capture {
    fn snapshot(&self, connection: &str, subscription: &str) -> KvPubSubSnapshot {
        let rows = self
            .events
            .iter()
            .filter(|event| event.connection == connection && event.subscription == subscription)
            .map(|event| event.message.clone())
            .collect();
        KvPubSubSnapshot {
            rows,
            high_water: self.high_water,
        }
    }
}

#[derive(Default)]
struct Messages(Mutex<Capture>);

impl DriverEventSink for Messages {
    fn emit(&self, event: &DriverEvent) {
        let Some(incoming) = replies::message(event) else {
            return;
        };
        if let Ok(mut capture) = self.0.try_lock() {
            let Some(id) = capture.high_water.checked_add(1) else {
                return;
            };
            let limit = |text: &str| text.chars().take(1024).collect::<String>();
            if capture.events.len() == MAX_EVENTS {
                capture.events.pop_front();
            }
            capture.high_water = id;
            capture.events.push_back(Captured {
                connection: incoming.connection.into(),
                subscription: incoming.subscription.into(),
                message: KvPubSubMessage {
                    id,
                    timestamp_ms: incoming.timestamp_ms,
                    channel: limit(incoming.channel),
                    payload: limit(incoming.payload),
                },
            });
        }
    }
}

pub(super) fn pubsub_snapshot_groups(
    connection: &str,
    subscriptions: &[String],
) -> Result<KvPubSubSnapshot, String> {
    let capture = messages()
        .0
        .lock()
        .map_err(|_| format!("{ENGINE} messages are unavailable."))?;
    let rows = capture
        .events
        .iter()
        .filter(|event| {
            event.connection == connection && subscriptions.contains(&event.subscription)
        })
        .map(|event| event.message.clone())
        .collect();
    Ok(KvPubSubSnapshot {
        rows,
        high_water: capture.high_water,
    })
}

fn messages() -> &'static Arc<Messages> {
    static SINK: OnceLock<Arc<Messages>> = OnceLock::new();
    SINK.get_or_init(|| {
        let sink = Arc::new(Messages::default());
        replies::install_messages(sink.clone());
        sink
    })
}

fn target(
    live: &Arc<Mutex<LiveSession>>,
) -> Result<std::sync::MutexGuard<'_, LiveSession>, String> {
    live.lock()
        .map_err(|_| format!("The {ENGINE} session is unavailable."))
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

const CONSOLE_RESULT_BYTES: usize = 2048;

fn console_results(data: &Value, expected: usize) -> Result<Vec<KvConsoleResult>, String> {
    Ok(console::results(data, expected)?
        .into_iter()
        .map(|row| {
            let Some(value) = row else {
                return KvConsoleResult::ReadFailed;
            };
            let mut text = String::with_capacity(value.len().min(CONSOLE_RESULT_BYTES));
            for ch in value.chars() {
                let ch = if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') {
                    char::REPLACEMENT_CHARACTER
                } else {
                    ch
                };
                if text.len() + ch.len_utf8() > CONSOLE_RESULT_BYTES {
                    return KvConsoleResult::Success {
                        text,
                        truncated: true,
                    };
                }
                text.push(ch);
            }
            KvConsoleResult::Success {
                text,
                truncated: false,
            }
        })
        .collect())
}

pub(super) async fn run_console(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    op: &KvTool,
) -> Result<Vec<KvConsoleResult>, String> {
    let commands = match op {
        KvTool::Console(text) => std::slice::from_ref(text),
        KvTool::ConsoleBatch(commands) => commands.as_slice(),
        _ => return Err("Invalid Console request.".into()),
    };
    let Some(request) = console::request(db, commands) else {
        return Ok(vec![KvConsoleResult::Rejected]);
    };
    let data = call(driver, handle, request).await?;
    console_results(&data, commands.len())
}

pub(super) async fn stop_owned(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    mut state: KvSessionState,
) {
    if let Some(task) = state.search.map(|s| s.into_task()) {
        let _ = call(driver, handle, kv::abort_scan(&task)).await;
    }
    let _ = state.pubsub_groups.stop_all(driver, handle).await;
    if let Some(id) = state.monitor {
        let _ = call(driver, handle, kv::monitor_stop(&id)).await;
    }
}

pub(super) async fn run_overview(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    cluster: bool,
) -> Result<KvOverview, String> {
    let inspection::Overview {
        mut summary,
        memory,
    } = inspection::overview(driver, handle, cluster).await?;
    let (_, big_keys) = tokio::join!(
        inspection::append_recent(&mut summary, driver, handle, cluster),
        overview_big_keys::read(driver, handle, db)
    );
    Ok(KvOverview {
        summary,
        memory: KvOverviewMemory {
            used_bytes: memory.used_bytes,
            max_bytes: memory.max_bytes,
        },
        big_keys,
    })
}

pub(super) async fn run(
    live: &Arc<Mutex<LiveSession>>,
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    writable: bool,
    cluster: bool,
    op: &KvTool,
) -> Result<String, String> {
    let request = match op {
        KvTool::Console(_) | KvTool::ConsoleBatch(_) => {
            return Err(format!("{ENGINE} Console requires the typed result route."));
        }
        KvTool::Overview => {
            return run_overview(driver, handle, db, cluster)
                .await
                .map(|report| report.summary);
        }
        KvTool::MemorySample => kv::memory_sample(db, 32),
        KvTool::Info => kv::info(),
        KvTool::SlowLog => kv::slow_log(16),
        KvTool::ClusterNodes => kv::cluster_nodes(),
        KvTool::KeyProperties(key) => kv::key_properties(db, key),
        KvTool::DecodeString { key, codec } => {
            let frame = call(driver, handle, kv::key_detail(db, key)).await?;
            kv::decode(codec.token(), replies::decode_input(&frame)?)
        }
        KvTool::StreamGroups(key) => kv::stream_groups(db, key),
        KvTool::StreamConsumers { key, group } => {
            require_stream_group(key, group)?;
            kv::stream_consumers(db, key, group)
        }
        KvTool::StreamPending { key, group } => {
            require_stream_group(key, group)?;
            kv::stream_pending(db, key, group)
        }
        KvTool::StreamCreateGroup { key, group } => {
            require_writable(writable, key)?;
            require_stream_group(key, group)?;
            let result = call(driver, handle, kv::create_stream_group(db, key, group)).await?;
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
            let result = call(driver, handle, kv::ack_stream_entry(db, key, group, entry)).await?;
            return if result.as_u64() == Some(1) {
                Ok("Acknowledged one pending Stream entry.".into())
            } else {
                Err(format!(
                    "{ENGINE} did not acknowledge a pending entry for that ID."
                ))
            };
        }
        KvTool::SearchStart { .. } | KvTool::SearchNext | KvTool::SearchStop => {
            return Err(format!(
                "{ENGINE} value search needs the owned search route."
            ));
        }

        KvTool::MonitorStart => {
            if target(live)?.kv_state.monitor.is_some() {
                return Err("Monitor is already running.".into());
            }
            let response = call(driver, handle, kv::monitor_start(MAX_EVENTS)).await?;
            let id = replies::monitor_id(&response)?;
            target(live)?.kv_state.monitor = Some(id.into());
            return Ok("Monitor started. Use Read monitor to refresh.".into());
        }
        KvTool::MonitorRead => {
            let id = target(live)?
                .kv_state
                .monitor
                .clone()
                .ok_or("Start monitoring first.")?;
            kv::monitor_buffer(&id)
        }
        KvTool::MonitorStop => {
            let id = target(live)?
                .kv_state
                .monitor
                .clone()
                .ok_or("No monitor is running.")?;
            call(driver, handle, kv::monitor_stop(&id)).await?;
            target(live)?.kv_state.monitor = None;
            return Ok("Monitor stopped.".into());
        }
        KvTool::Export { keys, path } => {
            let bytes = archive::dump(driver, handle, db, keys).await?;
            let mut file = File::create_new(path)
                .map_err(|_| "Cannot create the archive. Choose a new writable file name.")?;
            file.write_all(&bytes).map_err(|_| archive::WRITE_ERROR)?;
            return Ok(format!("Exported {} keys to ZIP.", keys.len()));
        }
        KvTool::Import { path } => {
            if !writable {
                return Err(super::read_only());
            }
            let file = File::open(path).map_err(|_| archive::OPEN_ERROR)?;
            return archive::restore(driver, handle, db, file).await;
        }
        KvTool::CreateTypedKey { .. } => {
            return Err(format!(
                "Typed key creation requires the active {ENGINE} database route."
            ));
        }
        KvTool::CreateString { key, value } => {
            require_writable(writable, key)?;
            if value.len() > 4096 {
                return Err("String value is too large.".into());
            }
            let data = call(driver, handle, kv::create_string(db, key, value)).await?;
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
            let data = call(driver, handle, kv::rename_key(db, key, new_key)).await?;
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
                match call(driver, handle, kv::delete_key(db, key)).await {
                    Ok(data) if data.as_u64() == Some(1) => removed += 1,
                    Ok(data) if data.as_u64() == Some(0) => (),
                    _ => retained += 1,
                }
            }
            return Ok(format!(
                "Deleted {removed} of {count} marked keys; {retained} requests did not confirm deletion."
            ));
        }
        KvTool::DeleteKey { key, confirmation } => {
            require_writable(writable, key)?;
            if key != confirmation {
                return Err("Type the exact selected key name to delete it.".into());
            }
            let data = call(driver, handle, kv::delete_key(db, key)).await?;
            return if data.as_u64() == Some(1) {
                Ok("Key deleted.".into())
            } else {
                Err(format!("{ENGINE} did not delete the selected key."))
            };
        }
        KvTool::Publish { channel, message } => {
            if !writable {
                return Err(super::read_only());
            }
            let channel = channel.trim();
            if channel.is_empty() || channel.len() > 256 || message.len() > 4096 {
                return Err("Enter a channel and a message no larger than 4096 bytes.".into());
            }
            kv::publish(channel, message)
        }
    };
    let data = call(driver, handle, request).await?;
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
        return Err(super::read_only());
    }
    if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_control) {
        return Err(
            "Enter a key name between 1 and 1024 bytes, without control characters.".into(),
        );
    }
    Ok(())
}

fn applied(data: &Value, success: &str, conflict: &str) -> Result<String, String> {
    match replies::applied(data) {
        Some(true) => Ok(success.into()),
        Some(false) => Err(conflict.into()),
        None => Err(format!("{ENGINE} did not confirm the operation.")),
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
}
