//! Project server diagnostics before they cross the driver boundary.
//! Never return the raw INFO response or slow command arguments.
use super::{
    database_index,
    requests::{self, call},
};
use crate::ops::observe::MemorySampleResult;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverError};
use std::{collections::BTreeMap, fmt::Write, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub used_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
}

pub struct Overview {
    pub summary: String,
    pub memory: Memory,
}

fn info_acl_reply(detail: &str) -> bool {
    detail
        .split(|c: char| c.is_ascii_whitespace() || c == ':')
        .next()
        == Some("NOPERM")
}

/// A restricted server may answer INFO with an ACL rejection on a live handle.
pub async fn responsive(driver: &dyn DatabaseDriver, handle: &ConnectionHandle) -> bool {
    match driver.get_server_info(handle).await {
        Ok(_) => true,
        Err(DriverError::QueryFailed(detail)) => info_acl_reply(&detail),
        Err(_) => false,
    }
}

pub fn memory_sample(wire: serde_json::Value, limit: usize) -> Option<MemorySampleResult> {
    let mut reply: MemorySampleResult = serde_json::from_value(wire).ok()?;
    if reply.samples.len() > limit {
        return None;
    }
    for sample in &mut reply.samples {
        if sample.key.is_empty()
            || sample.key.len() > 4096
            || sample.key.chars().any(char::is_control)
        {
            return None;
        }
        sample.key_type = sample
            .key_type
            .take()
            .filter(|kind| kind.len() <= 32 && !kind.chars().any(char::is_control));
        sample.ttl_ms = sample.ttl_ms.filter(|ttl| *ttl >= -2);
    }
    Some(reply)
}

/// Inspect the server response before the generic command adapter redacts it.
pub fn sample_permission_denied(error: &DriverError) -> bool {
    matches!(error, DriverError::QueryFailed(message) if sample_denied(message))
}

fn sample_denied(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "noperm",
        "no permissions",
        "not authorized",
        "permission denied",
        "forbidden",
    ]
    .iter()
    .any(|pattern| error.contains(pattern))
}

/// The query envelope starts with the server code, followed by a colon.
pub fn denied(error: &DriverError) -> bool {
    matches!(error, DriverError::QueryFailed(message) if message.starts_with("NOPERM: "))
}

pub fn search_denied(error: &DriverError) -> bool {
    match error {
        DriverError::AuthenticationFailed(_) => true,
        DriverError::QueryFailed(message) => {
            message
                .split(|c: char| !c.is_ascii_alphabetic())
                .any(|word| {
                    matches!(
                        word,
                        "NOPERM" | "NOAUTH" | "NoPermission" | "AuthenticationRequired"
                    )
                })
        }
        _ => false,
    }
}

const METRICS: &[(&str, &[(&str, &str)])] = &[
    (
        "Server",
        &[
            ("Redis version", "redis_version"),
            ("Mode", "redis_mode"),
            ("Architecture", "arch_bits"),
            ("Uptime", "uptime_in_days"),
            ("Connected clients", "connected_clients"),
            ("Blocked clients", "blocked_clients"),
        ],
    ),
    (
        "Performance",
        &[
            ("Ops / sec", "instantaneous_ops_per_sec"),
            ("Commands processed", "total_commands_processed"),
            ("used_memory", "used_memory_human"),
            ("maxmemory", "maxmemory_human"),
            ("Fragmentation ratio", "mem_fragmentation_ratio"),
            ("Eviction policy", "maxmemory_policy"),
            ("Evicted keys", "evicted_keys"),
            ("Expired keys", "expired_keys"),
        ],
    ),
];

fn info_fields(info: &str) -> BTreeMap<&str, &str> {
    info.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(':'))
        .collect()
}

fn memory(fields: &BTreeMap<&str, &str>) -> Memory {
    let bytes = |key| {
        fields
            .get(key)
            .and_then(|value| value.trim().parse::<u64>().ok())
    };
    Memory {
        used_bytes: bytes("used_memory"),
        max_bytes: bytes("maxmemory"),
    }
}

fn info_summary(fields: &BTreeMap<&str, &str>) -> String {
    let mut summary = String::new();
    let capped = fields
        .get("maxmemory")
        .and_then(|value| value.trim().parse::<i64>().ok())
        .is_some_and(|n| n > 0);
    for (section, metrics) in METRICS {
        let _ = writeln!(summary, "{section}");
        for &(label, key) in *metrics {
            if key == "maxmemory_human" && !capped {
                summary.push_str("maxmemory (no limit): unlimited\n");
                continue;
            }
            let field = match key {
                "mem_fragmentation_ratio" => fields
                    .get(key)
                    .or_else(|| fields.get("mem_fragmentation_ratio_old"))
                    .or_else(|| fields.get("mem_fragmentation_ratio_new")),
                _ => fields.get(key),
            };
            if let Some(value) = field {
                let unit = match key {
                    "arch_bits" => "-bit",
                    "uptime_in_days" => " days",
                    _ => "",
                };
                let _ = writeln!(summary, "{label}: {value}{unit}");
            }
        }
        summary.push('\n');
    }
    let _ = writeln!(summary, "Keyspace");
    let mut databases: Vec<_> = fields
        .iter()
        .filter_map(|(db, value)| Some((database_index(db)?, value)))
        .collect();
    databases.sort_unstable_by_key(|(db, _)| *db);
    if databases.is_empty() {
        let _ = writeln!(summary, "No populated databases reported.");
    } else {
        for (db, value) in databases.into_iter().take(32) {
            let _ = writeln!(summary, "DB {db}: {value}");
        }
    }
    summary
}

pub async fn overview(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    cluster: bool,
) -> Result<Overview, String> {
    let info = call(driver, handle, requests::info());
    let info = if cluster {
        tokio::time::timeout(Duration::from_secs(5), info)
            .await
            .map_err(|_| {
                "Redis Cluster overview timed out. Check cluster availability and retry."
            })??
    } else {
        info.await?
    };
    let raw = info
        .as_str()
        .ok_or("Redis returned an invalid INFO response.")?;
    let fields = info_fields(raw);

    Ok(Overview {
        summary: info_summary(&fields),
        memory: memory(&fields),
    })
}

/// Optional enrichment. A failed slow log must not hide the server summary.
pub async fn append_recent(
    summary: &mut String,
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    cluster: bool,
) {
    summary.push_str("\nRecent slow commands\n");
    let request = call(driver, handle, requests::slow_log(3));
    let slowlog = if cluster {
        tokio::time::timeout(Duration::from_secs(2), request)
            .await
            .ok()
            .and_then(Result::ok)
    } else {
        request.await.ok()
    };
    match slowlog {
        Some(rows) if rows.as_array().is_some_and(Vec::is_empty) => {
            summary.push_str("No entries.\n")
        }
        Some(rows) => {
            for row in rows.as_array().into_iter().flatten().take(3) {
                // Display the verb only: arguments may contain application data.
                let verb = row["command"]
                    .get(0)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Unknown");
                let verb: String = verb.chars().filter(|c| !c.is_control()).take(32).collect();
                let latency = row["durationUs"].as_u64().unwrap_or(0);
                let _ = writeln!(summary, "{verb}: {latency} µs");
            }
        }
        None => summary.push_str("Unavailable with this connection's permissions.\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_actual_acl_response_proves_a_restricted_handle_is_alive() {
        assert!(info_acl_reply("NOPERM: this user has no permissions"));
        assert!(info_acl_reply("NOPERM this user has no permissions"));
        for rejected in [
            "NOAUTH Authentication required",
            "connection reset",
            "error: NOPERM",
            "NOPERMISSION",
        ] {
            assert!(!info_acl_reply(rejected));
        }
    }

    #[test]
    fn memory_sample_keeps_legacy_entries_and_sanitizes_optional_metadata() {
        let wire = serde_json::json!({
            "samples": [
                {"key":"a", "bytes":7, "type":"bad\nkind", "ttlMs":-3},
                {"key":"b", "bytes":0, "missing":true, "ttlMs":-2}
            ], "truncated":false
        });
        assert!(memory_sample(wire.clone(), 1).is_none());
        let reply = memory_sample(wire, 2).unwrap();
        assert!(!reply.samples[0].missing);
        assert_eq!(reply.samples[0].key_type, None);
        assert_eq!(reply.samples[0].ttl_ms, None);
        assert!(reply.samples[1].missing);
        assert_eq!(reply.samples[1].ttl_ms, Some(-2));
    }

    #[test]
    fn sample_permissions_distinguish_server_denials_from_transport_failures() {
        let unauthorized = sample_denied;
        assert!(unauthorized("NOPERM this user has no permissions"));
        assert!(!unauthorized("Connection reset"));
        let message = "NOPERM: no permissions";
        assert!(sample_permission_denied(&DriverError::QueryFailed(
            message.into()
        )));
        assert!(!sample_permission_denied(&DriverError::ConnectionFailed(
            message.into()
        )));
        assert!(!sample_permission_denied(&DriverError::QueryFailed(
            "unknown command".into()
        )));
    }

    #[test]
    fn permission_rules_keep_their_per_operation_boundaries() {
        for message in [
            "NOPERM",
            "NOAUTH denied",
            "NoPermission",
            "AuthenticationRequired!",
        ] {
            let error = DriverError::QueryFailed(message.into());
            assert!(search_denied(&error));
            assert!(!denied(&error));
        }
        assert!(search_denied(&DriverError::AuthenticationFailed(
            "denied".into()
        )));
        assert!(!search_denied(&DriverError::QueryFailed(
            "NOPERMISSION".into()
        )));
        assert!(!search_denied(&DriverError::ConnectionFailed(
            "NOPERM: ignored".into()
        )));
        assert!(sample_denied("permission denied"));
        assert!(!sample_denied("connection reset"));
    }

    #[test]
    fn info_summary_formats_sparse_keyspace_in_numeric_order() {
        let data = "# Server\r\nredis_version:8.0\r\nredis_mode:standalone\r\narch_bits:64\r\n# Keyspace\r\ndb10:keys=1\r\ndb2:keys=3\r\n";
        let summary = info_summary(&info_fields(data));
        assert!(summary.contains("Redis version: 8.0"));
        assert!(summary.contains("Mode: standalone"));
        assert!(summary.contains("Architecture: 64"));
        assert!(summary.find("DB 2:").unwrap() < summary.find("DB 10:").unwrap());
        assert!(!summary.contains("Connected clients:"));
    }

    #[test]
    fn summary_formats_unlimited_memory_and_redis_eight_fragmentation_for_react_parity() {
        let fields = info_fields(
            "redis_version:8.0\nmem_fragmentation_ratio_old:1.20\nmaxmemory:0\nmaxmemory_human:0B\nmaxmemory_policy:noeviction",
        );
        let summary = info_summary(&fields);
        assert!(summary.contains("Fragmentation ratio: 1.20"));
        assert!(summary.contains("Eviction policy: noeviction"));
        assert!(summary.contains("maxmemory (no limit): unlimited"));
        assert!(!summary.contains("Max memory: 0B"));
    }

    #[test]
    fn summary_uses_react_server_labels_and_day_units() {
        let fields = info_fields(
            "redis_version:8.4.0\nredis_mode:standalone\narch_bits:64\nuptime_in_days:2\ninstantaneous_ops_per_sec:7\ntotal_commands_processed:19\nused_memory_human:1.50M\nmaxmemory:0\nmaxmemory_policy:noeviction",
        );
        let summary = info_summary(&fields);
        for expected in [
            "Architecture: 64-bit",
            "Uptime: 2 days",
            "Ops / sec: 7",
            "Commands processed: 19",
            "used_memory: 1.50M",
            "maxmemory (no limit): unlimited",
        ] {
            assert!(
                summary.contains(expected),
                "missing {expected:?} from {summary:?}"
            );
        }
    }
    #[test]
    fn memory_uses_exact_fields_and_does_not_treat_missing_as_unlimited() {
        assert_eq!(
            memory(&info_fields(
                "used_memory:3080142\r\nmaxmemory:9999991\r\nused_memory_human:2.94M"
            )),
            Memory {
                used_bytes: Some(3080142),
                max_bytes: Some(9999991)
            }
        );
        assert_eq!(memory(&info_fields("maxmemory:0")).max_bytes, Some(0));
        assert_eq!(
            memory(&info_fields("used_memory_human:1M\nmaxmemory:-1")),
            Memory::default()
        );
        assert_eq!(
            memory(&info_fields("maxmemory:18446744073709551616")).max_bytes,
            None
        );
    }
}
